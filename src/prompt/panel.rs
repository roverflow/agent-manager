//! The right-hand overview panel: context budget, drift alerts, and agent list.

use am_core::agents::NoPrompt;
use am_core::prompts::{Status, estimate_tokens, render};
use am_core::{PromptAgent, PromptOverview};
use rune::{El, ScrollSpec, Tx, col, el, icon, row, spacer, text};

use crate::controls::{line, pressable, toggle_switch};
use crate::icons;
use crate::prompt::{
    AgentTab, TOKEN_BUDGET, budget_parts, compact_path, format_number, live_status, render_global,
};
use crate::state::State;
use crate::status::several;
use crate::theme::Look;

/// Docked right-hand panel on standard and wide windows.
pub(super) fn view(state: &State, overview: &PromptOverview, width: f32, look: &Look) -> El {
    col()
        .key("prompt-panel")
        .role("complementary")
        .label("Prompt budget and agents")
        .w(width)
        .h_full()
        .min_h(0.0)
        .shrink_by(0.0)
        .fill(look.card)
        .border_sides([0.0, 0.0, 0.0, 1.0], look.line)
        .child(
            col()
                .key("panel-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(
                    col()
                        .w_full()
                        .px(20.0)
                        .py(20.0)
                        .gap(look.px(22.0))
                        .child(budget(state, true, look))
                        .children(drift_alert(overview, look))
                        .child(agents_list(state, overview, true, look)),
                ),
        )
}

/// Inline version stacked below blocks on narrow windows.
pub(super) fn inline(state: &State, overview: &PromptOverview, look: &Look) -> El {
    col()
        .key("prompt-panel")
        .w_full()
        .gap(look.px(20.0))
        .child(budget(state, false, look))
        .children(drift_alert(overview, look))
        .child(agents_list(state, overview, false, look))
}

fn budget(state: &State, docked: bool, look: &Look) -> El {
    let rendered = render_global(&state.prompt.draft);
    let total = estimate_tokens(&rendered);
    let parts = budget_parts(&state.prompt.draft);
    let over = total > TOKEN_BUDGET;
    let part_sum: usize = parts.iter().map(|p| p.tokens).sum();
    let scale = TOKEN_BUDGET.max(part_sum).max(1);
    let surface = if docked { look.page } else { look.card };
    let shades = [1.0_f32, 0.65, 0.42, 0.25];
    let bar_base = if over { look.warning } else { look.accent };

    let segments = parts.iter().enumerate().map(|(at, part)| {
        let ratio = u32::try_from(part.tokens).unwrap_or(u32::MAX) as f32
            / u32::try_from(scale).unwrap_or(u32::MAX) as f32;
        el().h_full()
            .grow(ratio.max(0.005))
            .min_w(look.px(3.0))
            .fill(bar_base.alpha(shades[at % shades.len()]))
    });
    let remainder = scale.saturating_sub(part_sum);
    let empty_ratio = u32::try_from(remainder).unwrap_or(u32::MAX) as f32
        / u32::try_from(scale).unwrap_or(u32::MAX) as f32;

    let summary_text = if over {
        format!(
            "~{} / {} tokens (over recommended budget)",
            format_number(total),
            format_number(TOKEN_BUDGET)
        )
    } else {
        format!(
            "~{} / {} tokens",
            format_number(total),
            format_number(TOKEN_BUDGET)
        )
    };

    let breakdown =
        (!parts.is_empty()).then(|| {
            col().w_full().pt(look.px(6.0)).gap(look.px(6.0)).children(
                parts.iter().enumerate().map(|(at, part)| {
                    row()
                        .w_full()
                        .gap(8.0)
                        .items_center()
                        .child(
                            el().size(look.px(7.0), look.px(7.0))
                                .radius(look.px(3.5))
                                .shrink_by(0.0)
                                .fill(bar_base.alpha(shades[at % shades.len()])),
                        )
                        .child(
                            text(part.label.as_str())
                                .font(look.font(12.0, 450.0))
                                .color(look.muted)
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate(),
                        )
                        .child(
                            text(format!("~{}", format_number(part.tokens)))
                                .font(look.font(12.0, 500.0))
                                .font_features([(*b"tnum", 1)])
                                .color(look.ink)
                                .shrink_by(0.0),
                        )
                }),
            )
        });

    col()
        .key("prompt-budget")
        .w_full()
        .gap(look.px(8.0))
        .child(
            row()
                .w_full()
                .items_center()
                .child(
                    text("Context budget")
                        .font(look.font(12.5, 600.0))
                        .color(look.ink),
                )
                .child(spacer())
                .child(
                    text("Estimated")
                        .help("4 characters per token; CJK and emoji count as 1 each")
                        .font(look.font(11.5, 450.0))
                        .color(look.muted),
                ),
        )
        .child(
            col()
                .w_full()
                .px(14.0)
                .py(look.px(12.0))
                .gap(look.px(8.0))
                .radius(9.0)
                .fill(surface)
                .border(1.0, look.line)
                .child(
                    row()
                        .key("budget-bar")
                        .w_full()
                        .h(look.px(7.0))
                        .gap(1.5)
                        .radius(look.px(3.5))
                        .fill(look.selected)
                        .clip_x()
                        .clip_y()
                        .children(segments)
                        .children((remainder > 0).then(|| el().h_full().grow(empty_ratio))),
                )
                .child(
                    text(summary_text)
                        .key("budget-summary")
                        .font(look.font(12.0, 500.0))
                        .font_features([(*b"tnum", 1)])
                        .color(if over { look.warning } else { look.muted }),
                )
                .children(breakdown),
        )
}

fn drift_alert(overview: &PromptOverview, look: &Look) -> Option<El> {
    let drifted: Vec<_> = overview
        .agents
        .iter()
        .filter(|agent| {
            agent
                .file
                .as_ref()
                .is_ok_and(|file| file.status == Status::Drifted)
        })
        .collect();
    let first = drifted.first()?;
    let words = if drifted.len() == 1 {
        format!("{} was edited outside this app", first.name)
    } else {
        format!(
            "{} were edited outside this app",
            several(drifted.len(), "agent", "agents")
        )
    };
    let target = first.key.clone();
    let banner = row()
        .key("drift-alert")
        .label(format!("{words}, review changes"))
        .w_full()
        .px(12.0)
        .py(look.px(10.0))
        .gap(10.0)
        .items_center()
        .radius(9.0)
        .fill(look.warning.alpha(0.11))
        .hover_fill(look.warning.alpha(0.16))
        .press_fill(look.warning.alpha(0.20))
        .border(1.0, look.warning.alpha(0.45))
        .child(
            icon(&icons::ALERT, look.px(15.0))
                .key("icon")
                .color(look.warning)
                .shrink_by(0.0)
                .a11y_hidden(),
        )
        .child(
            text(words)
                .font(look.font(12.5, 550.0))
                .color(look.ink)
                .grow(1.0)
                .min_w(0.0)
                .wrap()
                .a11y_hidden(),
        )
        .child(
            text("Review")
                .key("status")
                .font(look.font(12.5, 600.0))
                .color(look.warning)
                .shrink_by(0.0)
                .a11y_hidden(),
        );
    Some(
        pressable(banner, look, 2.0).on_press(move |state: &mut State, _: &mut Tx| {
            state.inspect_prompt_agent(target.clone(), AgentTab::Changes);
        }),
    )
}

fn agents_list(state: &State, overview: &PromptOverview, docked: bool, look: &Look) -> El {
    let listed: Vec<_> = overview
        .agents
        .iter()
        .filter(|agent| agent.file.is_ok() && (agent.active || agent.enabled))
        .collect();
    let mut others: Vec<_> = overview
        .agents
        .iter()
        .filter(|agent| !listed.iter().any(|one| one.key == agent.key))
        .collect();
    others.sort_by_key(|agent| !agent.active);

    let syncing = listed.iter().filter(|a| a.enabled).count();
    let surface = if docked { look.page } else { look.card };

    let list_body = if listed.is_empty() {
        col()
            .key("no-prompt-agents")
            .w_full()
            .px(14.0)
            .py(look.px(18.0))
            .radius(9.0)
            .fill(surface)
            .border(1.0, look.line)
            .child(line(
                "No installed agents with a global instruction file were found on this computer.",
                look,
            ))
    } else {
        let rows = listed.iter().enumerate().map(|(at, agent)| {
            let item = agent_row(state, overview, agent, look);
            if at == 0 {
                item
            } else {
                item.border_sides([1.0, 0.0, 0.0, 0.0], look.line.alpha(0.65))
            }
        });
        col()
            .key("prompt-agents")
            .w_full()
            .radius(9.0)
            .fill(surface)
            .border(1.0, look.line)
            .clip_x()
            .children(rows)
    };

    let others_block = (!others.is_empty()).then(|| other_agents(state, &others, look));

    col()
        .w_full()
        .gap(look.px(8.0))
        .child(
            row()
                .w_full()
                .items_center()
                .child(text("Agents").font(look.font(12.5, 600.0)).color(look.ink))
                .child(spacer())
                .children((!listed.is_empty()).then(|| {
                    text(format!("{syncing} of {} on", listed.len()))
                        .font(look.font(12.0, 500.0))
                        .font_features([(*b"tnum", 1)])
                        .color(look.muted)
                })),
        )
        .child(list_body)
        .children(others_block)
}

fn agent_row(state: &State, overview: &PromptOverview, agent: &PromptAgent, look: &Look) -> El {
    let status = live_status(agent, &state.prompt.draft);
    let file = agent.file.as_ref().ok();
    let path = file
        .map(|f| compact_path(&f.path, &overview.home))
        .unwrap_or_default();
    let rendered = render(&state.prompt.draft, &agent.key);
    let tokens = estimate_tokens(&rendered);
    let has_custom = state.prompt.draft.additions.contains_key(&agent.key);
    let open_key = agent.key.clone();
    let toggle_key = agent.key.clone();
    let default_tab = match status {
        Status::Drifted | Status::External => AgentTab::Changes,
        Status::NotSynced if agent.enabled => AgentTab::Changes,
        _ => AgentTab::Preview,
    };

    let trigger = row()
        .key(format!("prompt-agent-{}", agent.key.0))
        .label(format!(
            "{}, {}",
            agent.name,
            status_words(status, agent.enabled)
        ))
        .grow(1.0)
        .min_w(0.0)
        .px(12.0)
        .py(look.px(10.0))
        .gap(10.0)
        .items_center()
        .hover_fill(look.hover)
        .press_fill(look.selected)
        .child(
            state
                .logos
                .view(
                    &agent.icon.0,
                    agent.badge.as_ref().map(|b| b.0.as_str()),
                    &agent.name,
                    look,
                )
                .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(look.px(3.0))
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .items_center()
                        .child(
                            text(agent.name.as_str())
                                .font(look.font(13.0, 550.0))
                                .color(look.ink)
                                .truncate()
                                .a11y_hidden(),
                        )
                        .children(has_custom.then(|| {
                            el().h(look.px(16.0))
                                .px(5.0)
                                .center()
                                .radius(4.0)
                                .fill(look.selected)
                                .child(
                                    text("Custom")
                                        .font(look.font(10.0, 600.0))
                                        .color(look.muted)
                                        .a11y_hidden(),
                                )
                        }))
                        .child(spacer())
                        .child(status_badge(status, agent.enabled, look)),
                )
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .items_center()
                        .child(
                            text(path)
                                .font(look.font(11.0, 400.0).mono())
                                .color(look.muted)
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate()
                                .a11y_hidden(),
                        )
                        .children((tokens > 0).then(|| {
                            text(format!("~{}t", format_number(tokens)))
                                .font(look.font(11.0, 450.0))
                                .font_features([(*b"tnum", 1)])
                                .color(look.muted)
                                .shrink_by(0.0)
                                .a11y_hidden()
                        })),
                ),
        );
    let trigger = pressable(trigger, look, -2.0).on_press(move |state: &mut State, _: &mut Tx| {
        state.inspect_prompt_agent(open_key.clone(), default_tab);
    });

    let switch = toggle_switch(
        &format!("prompt-toggle-{}", agent.key.0),
        &format!(
            "{} syncing for {}",
            if agent.enabled { "Stop" } else { "Start" },
            agent.name
        ),
        agent.enabled,
        !state.prompt.syncing,
        look,
    )
    .on_press(move |state: &mut State, _: &mut Tx| {
        state.toggle_prompt_agent(toggle_key.clone());
    });

    row()
        .w_full()
        .pr(12.0)
        .gap(6.0)
        .items_center()
        .child(trigger)
        .child(switch)
}

fn other_agents(state: &State, others: &[&PromptAgent], look: &Look) -> El {
    let open = state.prompt.show_others;
    let quarter = std::f32::consts::FRAC_PI_2;
    let label = format!(
        "{} other {}",
        others.len(),
        if others.len() == 1 { "agent" } else { "agents" }
    );
    let trigger = row()
        .key("toggle-other-agents")
        .label(label.as_str())
        .expanded(open)
        .h(look.px(28.0))
        .px(6.0)
        .ml(-6.0)
        .gap(6.0)
        .items_center()
        .radius(6.0)
        .hover_fill(look.hover)
        .press_fill(look.selected)
        .child(
            icon(&icons::CHEVRON, look.px(12.0))
                .key("chevron")
                .color(look.muted)
                .rotate(if open { 0.0 } else { -quarter })
                .a11y_hidden(),
        )
        .child(
            text(label)
                .key("label")
                .font(look.font(12.0, 500.0))
                .color(look.muted)
                .a11y_hidden(),
        );
    let trigger = pressable(trigger, look, 1.0).on_press(|state: &mut State, _: &mut Tx| {
        state.prompt.show_others = !state.prompt.show_others;
    });

    let rows = open.then(|| {
        col()
            .key("other-agents")
            .w_full()
            .pt(look.px(6.0))
            .gap(look.px(10.0))
            .children(others.iter().map(|agent| {
                let reason = match &agent.file {
                    Err(NoPrompt::InSettings) => "Keeps instructions in its own settings",
                    Err(NoPrompt::Persona) => "Manages its own persona file",
                    Err(NoPrompt::Undocumented) => "No documented global prompt file",
                    Err(NoPrompt::Custom) => "Custom agent (no global prompt path)",
                    Ok(_) => "Not installed on this computer",
                };
                row()
                    .w_full()
                    .gap(10.0)
                    .items_center()
                    .child(
                        state
                            .logos
                            .view(
                                &agent.icon.0,
                                agent.badge.as_ref().map(|b| b.0.as_str()),
                                &agent.name,
                                look,
                            )
                            .opacity(0.65)
                            .a11y_hidden(),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(look.px(1.0))
                            .child(
                                text(agent.name.as_str())
                                    .font(look.font(12.5, 500.0))
                                    .color(look.muted)
                                    .truncate(),
                            )
                            .child(
                                text(reason)
                                    .font(look.font(11.5, 400.0))
                                    .color(look.muted)
                                    .truncate(),
                            ),
                    )
            }))
    });

    col()
        .w_full()
        .pt(look.px(4.0))
        .child(trigger)
        .children(rows)
}

pub(super) fn status_words(status: Status, enabled: bool) -> &'static str {
    match status {
        Status::Synced => "Synced",
        Status::Drifted => "Edited outside",
        Status::External => "Existing file",
        Status::NotSynced if enabled => "Out of date",
        Status::NotSynced => "Off",
    }
}

pub(super) fn status_badge(status: Status, enabled: bool, look: &Look) -> El {
    let (dot, ink) = match status {
        Status::Synced => (el().fill(look.accent), look.accent),
        Status::Drifted => (el().fill(look.warning), look.warning),
        Status::External => (el().fill(look.muted), look.muted),
        Status::NotSynced if enabled => (el().fill(look.accent.alpha(0.55)), look.ink),
        Status::NotSynced => (el().border(1.2, look.muted), look.muted),
    };
    row()
        .gap(5.0)
        .items_center()
        .shrink_by(0.0)
        .child(
            dot.size(look.px(6.5), look.px(6.5))
                .radius(look.px(3.25))
                .a11y_hidden(),
        )
        .child(
            text(status_words(status, enabled))
                .font(look.font(
                    11.5,
                    if status == Status::Drifted {
                        600.0
                    } else {
                        500.0
                    },
                ))
                .color(ink)
                .a11y_hidden(),
        )
}
