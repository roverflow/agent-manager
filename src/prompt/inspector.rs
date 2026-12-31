//! Right-hand inspector for one agent's instruction file: Changes (resolutions + diff),
//! Preview, Custom additions, and Snapshot history.

use am_core::prompts::{Disk, FileState, Mode, Status, SyncRequest, Take, estimate_tokens, render};
use am_core::{PromptAgent, PromptOverview};
use rune::{
    Color, El, ScrollSpec, Tx, auto_grow, col, edit_access_opt, el, icon, row, spacer, text,
    text_input,
};

use crate::add::field_box;
use crate::controls::{icon_button, line, pressable, side_button, toggle_switch};
use crate::icons;
use crate::outcome::Outcome;
use crate::prompt::history::{diff_view, history_tab};
use crate::prompt::panel::status_badge;
use crate::prompt::view::{format_size, mono_editor_style, preview_box};
use crate::prompt::{
    AgentTab, compact_path, file_is_taken, format_number, is_up_to_date, live_status, part_label,
};
use crate::state::State;
use crate::theme::Look;

pub(super) fn view(
    state: &State,
    overview: &PromptOverview,
    agent: &PromptAgent,
    beside: bool,
    width: f32,
    look: &Look,
) -> El {
    let Ok(file) = &agent.file else {
        return el();
    };
    let rendered = render(&state.prompt.draft, &agent.key);
    let status = live_status(agent, &state.prompt.draft);
    let taken =
        file_is_taken(agent, overview, &state.prompt.draft) && !is_up_to_date(file, &rendered);
    let surface = if beside { look.page } else { look.card };
    let body_content = match state.prompt.agent_tab {
        AgentTab::Changes => changes_tab(state, agent, file, &rendered, status, surface, look),
        AgentTab::Preview => preview_tab(agent, file, &rendered, surface, look),
        AgentTab::Custom => custom_tab(state, agent, surface, look),
        AgentTab::History => history_tab(state, file, surface, look),
    };
    let body = col()
        .key("inspector-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .px(20.0)
                .py(18.0)
                .gap(look.px(16.0))
                .children(notices(overview, agent, file, &rendered, taken, look))
                .child(body_content),
        );

    let panel = col()
        .key("prompt-inspector")
        .role("complementary")
        .label(agent.name.as_str())
        .h_full()
        .min_h(0.0)
        .shrink_by(0.0)
        .child(header(state, overview, agent, file, status, beside, look))
        .child(tabs(state, agent, status, look))
        .child(body);

    if beside {
        panel
            .w(width)
            .fill(look.card)
            .border_sides([0.0, 0.0, 0.0, 1.0], look.line)
    } else {
        panel.w_full().grow(1.0).fill(look.page)
    }
}

fn header(
    state: &State,
    overview: &PromptOverview,
    agent: &PromptAgent,
    file: &FileState,
    status: Status,
    beside: bool,
    look: &Look,
) -> El {
    let back_label = if beside {
        "All agents"
    } else {
        "Global prompt"
    };
    let back = row()
        .key("inspector-back")
        .label(format!("Back to {back_label}"))
        .h(look.px(26.0))
        .px(7.0)
        .ml(-7.0)
        .gap(5.0)
        .items_center()
        .radius(6.0)
        .hover_fill(look.hover)
        .press_fill(look.selected)
        .child(
            icon(&icons::ARROW_LEFT, look.px(13.0))
                .key("icon")
                .color(look.muted)
                .a11y_hidden(),
        )
        .child(
            text(back_label)
                .key("label")
                .font(look.font(12.5, 500.0))
                .color(look.muted)
                .a11y_hidden(),
        );
    let back = pressable(back, look, 1.0).on_press(|state: &mut State, _: &mut Tx| {
        state.prompt.open_agent = None;
        state.prompt.open_snapshot = None;
    });

    let toggle_key = agent.key.clone();
    let switch = toggle_switch(
        "inspector-toggle",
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

    let path_str = compact_path(&file.path, &overview.home);
    let open_path = (!matches!(file.disk, Disk::Missing)).then(|| {
        let path = file.path.clone();
        icon_button(
            "open-prompt-file",
            "Open file",
            &icons::OPEN,
            24.0,
            12.5,
            false,
            look,
        )
        .on_press(move |state: &mut State, tx: &mut Tx| {
            if let Err(error) = tx.open_path(&path) {
                state.outcome = Some(Outcome::failed(&error));
            }
        })
    });

    col()
        .w_full()
        .shrink_by(0.0)
        .px(20.0)
        .pt(16.0)
        .pb(12.0)
        .gap(look.px(10.0))
        .child(
            row()
                .w_full()
                .items_center()
                .child(back)
                .child(spacer())
                .child(switch),
        )
        .child(
            row()
                .w_full()
                .gap(9.0)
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
                        .a11y_hidden(),
                )
                .child(
                    text(agent.name.as_str())
                        .key("inspector-title")
                        .role("heading")
                        .font(look.font(16.0, 640.0))
                        .color(look.ink)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(status_badge(status, agent.enabled, look)),
        )
        .child(
            row()
                .w_full()
                .gap(6.0)
                .items_center()
                .child(
                    text(path_str)
                        .help(file.path.display().to_string())
                        .font(look.font(11.5, 400.0).mono())
                        .color(look.muted)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate()
                        .selectable(true),
                )
                .children(open_path),
        )
}

fn tabs(state: &State, agent: &PromptAgent, status: Status, look: &Look) -> El {
    let needs_attention = matches!(status, Status::Drifted | Status::External)
        || (agent.enabled && status == Status::NotSynced);
    let has_custom = state.prompt.draft.additions.contains_key(&agent.key);
    let all = [
        (
            AgentTab::Changes,
            "tab-changes",
            "Changes",
            needs_attention,
            status == Status::Drifted,
        ),
        (AgentTab::Preview, "tab-preview", "Preview", false, false),
        (AgentTab::Custom, "tab-custom", "Custom", has_custom, false),
        (AgentTab::History, "tab-history", "History", false, false),
    ];
    row()
        .key("inspector-tabs")
        .role("tablist")
        .w_full()
        .shrink_by(0.0)
        .px(20.0)
        .gap(18.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
        .children(all.map(|(tab, key, name, dot, warn)| {
            let on = state.prompt.agent_tab == tab;
            let ink = if on { look.ink } else { look.muted };
            let dot_el = dot.then(|| {
                el().size(look.px(6.0), look.px(6.0))
                    .radius(look.px(3.0))
                    .fill(if warn { look.warning } else { look.accent })
                    .a11y_hidden()
            });
            let button = row()
                .key(key)
                .label(name)
                .h(look.px(34.0))
                .gap(6.0)
                .items_center()
                .hover_group()
                .checked(on)
                .border_sides(
                    [0.0, 0.0, 2.0, 0.0],
                    if on {
                        look.accent
                    } else {
                        look.card.alpha(0.0)
                    },
                )
                .child(
                    text(name)
                        .key("label")
                        .font(look.font(12.5, if on { 600.0 } else { 500.0 }))
                        .color(ink)
                        .group_color(look.ink)
                        .a11y_hidden(),
                )
                .children(dot_el);
            pressable(button, look, 2.0)
                .role("tab")
                .on_press(move |state: &mut State, _: &mut Tx| state.set_prompt_agent_tab(tab))
        }))
}

fn notices(
    overview: &PromptOverview,
    agent: &PromptAgent,
    file: &FileState,
    rendered: &str,
    taken: bool,
    look: &Look,
) -> Option<El> {
    let mut items: Vec<(bool, bool, String)> = Vec::new();
    match &file.disk {
        Disk::Unreadable(why) => items.push((
            true,
            true,
            format!("This file can't be read ({why}), so it won't be overwritten."),
        )),
        Disk::NotText { size, .. } => items.push((
            true,
            false,
            format!(
                "This file is not UTF-8 text ({} bytes). Replacing it keeps a byte-for-byte snapshot.",
                format_number(usize::try_from(*size).unwrap_or(usize::MAX))
            ),
        )),
        Disk::Missing | Disk::Text { .. } => {}
    }
    if let Some(other) = &file.overridden_by {
        items.push((
            true,
            false,
            format!(
                "{} reads {} instead while that file has text.",
                agent.name,
                compact_path(other, &overview.home)
            ),
        ));
    }
    let chars = rendered.chars().count();
    if let Some(limit) = file.char_limit
        && chars > limit
    {
        items.push((
            true,
            false,
            format!(
                "{} ignores text past {} characters (this prompt is {}).",
                agent.name,
                format_number(limit),
                format_number(chars)
            ),
        ));
    }
    if !file.also_reads.is_empty() {
        let names = format_agent_list(&file.also_reads, overview);
        items.push((
            true,
            false,
            format!("{} also reads instructions from {names}.", agent.name),
        ));
    }
    if !file.same_file_as.is_empty() {
        let names = format_agent_list(&file.same_file_as, overview);
        items.push((
            taken,
            false,
            if taken {
                format!("Shares this file with {names}, whose different text is in it now. Only one of the texts fits.")
            } else {
                format!("Shares this exact file with {names}.")
            },
        ));
    }
    if items.is_empty() {
        return None;
    }
    Some(
        col()
            .key("inspector-notices")
            .w_full()
            .gap(look.px(8.0))
            .children(items.into_iter().map(|(warning, danger, words)| {
                let (tone, glyph) = if danger {
                    (look.danger, &icons::ALERT)
                } else if warning {
                    (look.warning, &icons::ALERT)
                } else {
                    (look.muted, &icons::INFO)
                };
                row()
                    .w_full()
                    .px(11.0)
                    .py(look.px(9.0))
                    .gap(8.0)
                    .items_start()
                    .radius(8.0)
                    .fill(if warning || danger {
                        tone.alpha(0.10)
                    } else {
                        look.page
                    })
                    .border(
                        1.0,
                        if warning || danger {
                            tone.alpha(0.42)
                        } else {
                            look.line
                        },
                    )
                    .child(
                        icon(glyph, look.px(14.0))
                            .mt(look.px(2.0))
                            .color(tone)
                            .shrink_by(0.0)
                            .a11y_hidden(),
                    )
                    .child(line(&words, look).color(look.ink).grow(1.0).min_w(0.0))
            })),
    )
}

fn changes_tab(
    state: &State,
    agent: &PromptAgent,
    file: &FileState,
    rendered: &str,
    status: Status,
    surface: Color,
    look: &Look,
) -> El {
    if !matches!(file.disk, Disk::Missing) && is_up_to_date(file, rendered) {
        return col()
            .key("changes-clean")
            .w_full()
            .py(look.px(32.0))
            .px(16.0)
            .radius(9.0)
            .fill(surface)
            .border(1.0, look.line)
            .items_center()
            .gap(look.px(4.0))
            .child(
                text("Up to date")
                    .font(look.font(13.5, 600.0))
                    .color(look.ink),
            )
            .child(line(
                &format!("{}'s file matches what your prompt renders.", agent.name),
                look,
            ));
    }

    let resolutions = resolution_choices(state, agent, file, rendered, status, surface, look);
    let diff_section = file.disk.text().map(|disk_text| {
        diff_view(
            "changes-diff",
            disk_text,
            rendered,
            "On disk vs. prompt",
            surface,
            look,
        )
    });

    col()
        .key("changes-tab")
        .w_full()
        .gap(look.px(18.0))
        .child(resolutions)
        .children(diff_section)
}

fn resolution_choices(
    state: &State,
    agent: &PromptAgent,
    file: &FileState,
    rendered: &str,
    status: Status,
    surface: Color,
    look: &Look,
) -> El {
    let busy = state.prompt.syncing;
    let can_write = !rendered.is_empty() && !busy && !matches!(file.disk, Disk::Unreadable(_));
    let digest = file.disk.digest().cloned();

    let make_sync =
        |key: &str, button: &str, detail: String, replace: Option<am_core::prompts::Digest>| {
            let agent_key = agent.key.clone();
            choice_row(
                key,
                button,
                &detail,
                can_write,
                look,
                move |state: &mut State, _: &mut Tx| {
                    state.sync_prompt_requests(vec![SyncRequest {
                        agent: agent_key.clone(),
                        replace: replace.clone(),
                    }]);
                },
            )
        };

    if status == Status::NotSynced || matches!(file.disk, Disk::Missing) {
        let heading = if matches!(file.disk, Disk::Missing) {
            "File does not exist yet"
        } else {
            "Prompt changed since last sync"
        };
        let detail = if rendered.is_empty() {
            "Write a base prompt or turn on a block before syncing.".to_owned()
        } else {
            format!(
                "Write the rendered prompt to {} and keep it in sync.",
                agent.name
            )
        };
        return choices_box(
            heading,
            vec![make_sync("resolve-sync", "Sync now", detail, None)],
            surface,
            look,
        );
    }

    let mut rows: Vec<El> = Vec::new();
    let has_text = file.disk.text().is_some_and(|text| !text.trim().is_empty());

    if has_text && let Some(seen) = digest.clone() {
        if let Some(part) = &file.changed_part {
            let part_name = part_label(part, &state.prompt.draft, &agent.name);
            let agent_key = agent.key.clone();
            let seen_pull = seen.clone();
            rows.push(choice_row(
                "resolve-pull",
                "Pull changes",
                &format!("Bring these edits back into {part_name} and mark synced."),
                !busy,
                look,
                move |state: &mut State, _: &mut Tx| {
                    state.take_prompt_from(agent_key.clone(), Take::Changes, seen_pull.clone());
                },
            ));
        } else {
            let label = if state.prompt.draft.base.trim().is_empty() {
                "Use as global"
            } else {
                "Add to global"
            };
            let detail = if state.prompt.draft.base.trim().is_empty() {
                format!("Start your global prompt from {}'s file.", agent.name)
            } else {
                format!("Merge {}'s file into your base instructions.", agent.name)
            };
            let agent_key = agent.key.clone();
            let seen_global = seen.clone();
            rows.push(choice_row(
                "resolve-global",
                label,
                &detail,
                !busy,
                look,
                move |state: &mut State, _: &mut Tx| {
                    state.take_prompt_from(agent_key.clone(), Take::Global, seen_global.clone());
                },
            ));
        }
        let agent_key = agent.key.clone();
        rows.push(choice_row(
            "resolve-agent",
            "Keep for agent",
            &format!(
                "Save this file as {}'s custom replacement prompt instead of global.",
                agent.name
            ),
            !busy,
            look,
            move |state: &mut State, _: &mut Tx| {
                state.take_prompt_from(agent_key.clone(), Take::Agent, seen.clone());
            },
        ));
    }

    rows.push(make_sync(
        "resolve-overwrite",
        "Overwrite file",
        "Replace this file with your global prompt. A snapshot is saved first.".into(),
        digest,
    ));

    let heading = if status == Status::Drifted {
        "File was edited outside this app"
    } else {
        "Existing file found on disk"
    };
    choices_box(heading, rows, surface, look)
}

fn choices_box(title: &str, rows: Vec<El>, surface: Color, look: &Look) -> El {
    let separated = rows.into_iter().enumerate().map(|(at, item)| {
        if at == 0 {
            item
        } else {
            item.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
        }
    });
    col()
        .w_full()
        .gap(look.px(8.0))
        .child(text(title).font(look.font(12.5, 600.0)).color(look.ink))
        .child(
            col()
                .w_full()
                .radius(9.0)
                .fill(surface)
                .border(1.0, look.line)
                .clip_x()
                .children(separated),
        )
}

fn choice_row(
    key: &str,
    button: &str,
    detail: &str,
    enabled: bool,
    look: &Look,
    action: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let btn = side_button(key, button, enabled, look)
        .h(look.px(28.0))
        .px(10.0);
    let btn = if enabled { btn.on_press(action) } else { btn };
    row()
        .w_full()
        .px(12.0)
        .py(look.px(10.0))
        .gap(12.0)
        .items_center()
        .child(line(detail, look).grow(1.0).min_w(0.0))
        .child(btn)
}

fn preview_tab(
    agent: &PromptAgent,
    file: &FileState,
    rendered: &str,
    surface: Color,
    look: &Look,
) -> El {
    let tokens = estimate_tokens(rendered);
    let chars = rendered.chars().count();
    let count = match file.char_limit {
        Some(limit) => format!(
            "~{} tokens, {} / {} chars",
            format_number(tokens),
            format_number(chars),
            format_number(limit)
        ),
        None => format_size(rendered, tokens),
    };
    col()
        .key("preview-tab")
        .w_full()
        .gap(look.px(10.0))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    line(&format!("Exact text written for {}", agent.name), look)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    text(count)
                        .font(look.font(11.5, 500.0))
                        .font_features([(*b"tnum", 1)])
                        .color(if file.over_limit {
                            look.warning
                        } else {
                            look.muted
                        })
                        .shrink_by(0.0),
                ),
        )
        .child(preview_box("agent-preview", rendered, look).fill(surface))
}

fn custom_tab(state: &State, agent: &PromptAgent, surface: Color, look: &Look) -> El {
    let addition = state.prompt.addition_for(&agent.key);
    let mode = addition.mode;
    let tokens = estimate_tokens(&addition.text);
    let key_edit = agent.key.clone();
    let key_sync = agent.key.clone();
    let fallback = rune::TextEdit::default();
    let edit = state
        .prompt
        .addition_edits
        .get(&agent.key)
        .unwrap_or(&fallback);

    let mode_rail = row()
        .key("addition-mode")
        .role("radiogroup")
        .label("How custom instructions combine")
        .padding(2.0)
        .gap(2.0)
        .items_center()
        .radius(7.0)
        .fill(surface)
        .border(1.0, look.line)
        .child(addition_mode_pill(
            "addition-append",
            "Append",
            mode == Mode::Append,
            agent.key.clone(),
            Mode::Append,
            look,
        ))
        .child(addition_mode_pill(
            "addition-replace",
            "Replace",
            mode == Mode::Replace,
            agent.key.clone(),
            Mode::Replace,
            look,
        ));

    let hint = match mode {
        Mode::Append => format!(
            "Added after your base prompt and enabled blocks for {} only.",
            agent.name
        ),
        Mode::Replace => format!("Replaces the global prompt completely for {}.", agent.name),
    };

    let field = text_input(edit, mono_editor_style(look))
        .key("addition-editor")
        .label(format!("Custom instructions for {}", agent.name))
        .placeholder(
            format!("Extra instructions only {} should get…", agent.name),
            look.muted,
        )
        .color(look.ink)
        .caret_color(look.ink)
        .return_inserts_newline(true)
        .w_full()
        .min_h(look.px(180.0))
        .px(12.0)
        .py(look.px(10.0))
        .on_edit_opt(edit_access_opt(move |state: &mut State| {
            state.prompt.addition_edits.get_mut(&key_edit)
        }))
        .on_input_change(move |state: &mut State, _: &mut Tx| {
            state.prompt.sync_addition_from_edit(&key_sync);
        })
        .on_focus_lost(|state: &mut State, _: &mut Tx| {
            state.save_prompt();
        });

    col()
        .key("custom-tab")
        .w_full()
        .gap(look.px(10.0))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(mode_rail)
                .child(spacer())
                .child(
                    text(format!("~{} tokens", format_number(tokens)))
                        .font(look.font(11.5, 500.0))
                        .font_features([(*b"tnum", 1)])
                        .color(look.muted),
                ),
        )
        .child(line(&hint, look))
        .child(field_box(auto_grow(field, 8, 22), look).fill(surface))
}

fn addition_mode_pill(
    key: &str,
    words: &str,
    on: bool,
    agent: am_core::agents::AgentKey,
    target: Mode,
    look: &Look,
) -> El {
    let pill = row()
        .key(key)
        .label(words)
        .h(look.px(24.0))
        .px(10.0)
        .items_center()
        .radius(5.0)
        .checked(on)
        .child(
            text(words)
                .key("label")
                .font(look.font(12.0, if on { 600.0 } else { 500.0 }))
                .color(if on { look.ink } else { look.muted })
                .a11y_hidden(),
        );
    let pill = if on {
        pill.fill(look.selected)
    } else {
        pill.hover_fill(look.hover).press_fill(look.selected)
    };
    pressable(pill, look, 1.0)
        .role("radio")
        .on_press(move |state: &mut State, _: &mut Tx| {
            state.prompt.set_addition_mode(&agent, target);
            state.save_prompt();
        })
}

fn format_agent_list(keys: &[am_core::agents::AgentKey], overview: &PromptOverview) -> String {
    let names: Vec<&str> = keys
        .iter()
        .map(|key| {
            overview
                .agents
                .iter()
                .find(|agent| agent.key == *key)
                .map_or(key.0.as_str(), |agent| agent.name.as_str())
        })
        .collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [one, two] => format!("{one} and {two}"),
        [head @ .., last] => format!("{}, and {last}", head.join(", ")),
    }
}
