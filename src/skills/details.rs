//! One skill in full, docked on the right side of the Skills workspace.

use am_core::storage::Timestamp;
use am_core::{AgentOverview, SkillOverview};
use rune::{El, ScrollSpec, Tx, col, icon, row, spacer, text};

use crate::controls::{checkbox, icon_button, line, pressable, side_button};
use crate::icons;
use crate::outcome::Outcome;
use crate::skills::{Held, remove_button, row as skill_row};
use crate::state::State;
use crate::status::{ago, several};
use crate::theme::Look;

pub(super) const WIDTH: f32 = 356.0;

pub(super) fn view(state: &State, skill: &SkillOverview, beside: bool, look: &Look) -> El {
    let header = header(state, skill, beside, look);
    let agents = state
        .overview()
        .map_or(&[][..], |overview| &overview.agents);
    let agents_section = (!agents.is_empty()).then(|| agents_block(state, skill, agents, look));
    let body = col()
        .key("details-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .px(20.0)
                .py(18.0)
                .gap(look.px(20.0))
                .children(agents_section)
                .child(facts(skill, look)),
        );
    let panel = col()
        .key("details-panel")
        .role("complementary")
        .label(skill.name.as_str())
        .h_full()
        .min_h(0.0)
        .shrink_by(0.0)
        .child(header)
        .child(body)
        .child(footer(skill, look));
    if beside {
        panel
            .w(look.px(WIDTH))
            .fill(look.card)
            .border_sides([0.0, 0.0, 0.0, 1.0], look.line)
    } else {
        panel.w_full().grow(1.0).fill(look.page)
    }
}

fn header(state: &State, skill: &SkillOverview, beside: bool, look: &Look) -> El {
    let back = (!beside).then(|| {
        let button = row()
            .key("back-to-skills")
            .label("Back to skills")
            .h(look.px(28.0))
            .px(8.0)
            .ml(-8.0)
            .gap(6.0)
            .items_center()
            .radius(6.0)
            .hover_fill(look.hover)
            .press_fill(look.selected)
            .child(
                icon(&icons::ARROW_LEFT, look.px(14.0))
                    .key("icon")
                    .color(look.muted)
                    .a11y_hidden(),
            )
            .child(
                text("Skills")
                    .key("label")
                    .font(look.font(13.0, 500.0))
                    .color(look.ink)
                    .a11y_hidden(),
            );
        pressable(button, look, 1.0)
            .on_press(|state: &mut State, _: &mut Tx| state.skills.open = None)
    });
    let close = beside.then(|| {
        icon_button(
            "close-details",
            "Close",
            &icons::CLOSE,
            28.0,
            14.0,
            false,
            look,
        )
        .on_press(|state: &mut State, _: &mut Tx| state.skills.open = None)
    });
    let about = match (skill.files, skill.about.as_str()) {
        (None, _) => line(
            "Its files are gone from your library. Remove it, or put its folder back.",
            look,
        )
        .color(look.danger),
        (_, "") => line("No description.", look),
        (_, about) => line(about, look).selectable(true),
    };
    let tags = (!skill.tags.is_empty()).then(|| {
        let surface = if beside { look.page } else { look.card };
        row().w_full().flex_wrap().gap(6.0).children(
            skill
                .tags
                .iter()
                .map(|tag| skill_row::tag_pill(tag, look).fill(surface)),
        )
    });
    let update = update_callout(state, skill, look);
    let (pt, pb, gap) = if beside {
        (20.0, 16.0, 10.0)
    } else {
        (14.0, 12.0, 8.0)
    };
    col()
        .w_full()
        .shrink_by(0.0)
        .px(20.0)
        .pt(pt)
        .pb(pb)
        .gap(look.px(gap))
        .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
        .children(back)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_start()
                .child(
                    text(skill.name.as_str())
                        .key("details-title")
                        .role("heading")
                        .font(look.font(17.0, 640.0).tracking(look.px(-0.25)))
                        .color(look.ink)
                        .grow(1.0)
                        .min_w(0.0)
                        .pt(look.px(2.0))
                        .wrap(),
                )
                .children(close),
        )
        .child(about)
        .children(tags)
        .children(update)
}

fn update_callout(state: &State, skill: &SkillOverview, look: &Look) -> Option<El> {
    let action = skill_row::update(state, skill, look)?;
    let updating = state.skills.updating.contains(&skill.name);
    let label = if updating {
        "Updating skill…"
    } else {
        "Update available"
    };
    Some(
        row()
            .w_full()
            .mt(look.px(2.0))
            .px(12.0)
            .py(look.px(9.0))
            .gap(10.0)
            .items_center()
            .radius(8.0)
            .fill(look.page)
            .border(1.0, look.accent.alpha(0.4))
            .child(
                text(label)
                    .font(look.font(12.5, 550.0))
                    .color(look.ink)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(action),
    )
}

fn agents_block(state: &State, skill: &SkillOverview, agents: &[AgentOverview], look: &Look) -> El {
    let active = agents
        .iter()
        .filter(|agent| state.held(skill, &agent.key) != Held::No)
        .count();
    let rows = agents.iter().enumerate().map(|(at, agent)| {
        let row = agent_row(state, skill, agent, look);
        if at == 0 {
            row
        } else {
            row.border_sides([1.0, 0.0, 0.0, 0.0], look.line.alpha(0.55))
        }
    });
    col()
        .w_full()
        .gap(look.px(8.0))
        .child(
            row()
                .w_full()
                .items_center()
                .child(
                    text("Agents")
                        .font(look.font(12.0, 600.0))
                        .color(look.muted),
                )
                .child(spacer())
                .child(
                    text(format!("{active} of {}", agents.len()))
                        .font(look.font(12.0, 500.0))
                        .font_features([(*b"tnum", 1)])
                        .color(look.muted),
                ),
        )
        .child(
            col()
                .key("details-agents")
                .w_full()
                .radius(8.0)
                .fill(look.page)
                .border(1.0, look.line)
                .clip_x()
                .clip_y()
                .children(rows),
        )
}

fn agent_row(state: &State, skill: &SkillOverview, agent: &AgentOverview, look: &Look) -> El {
    let held = state.held(skill, &agent.key);
    let on = held != Held::No;
    let owners = match &held {
        Held::Through(owners) => Some(owners),
        Held::No | Held::Yes => None,
    };
    let via = owners.map(|owners| {
        let label = match skill_row::owner_name(owners, state.overview()) {
            Some(owner) => format!("via {owner}"),
            None => "Shared".to_owned(),
        };
        text(label)
            .font(look.font(11.0, 500.0))
            .color(look.muted)
            .shrink_by(0.0)
            .a11y_hidden()
    });
    let toggle = checkbox(
        &format!("has-{}", agent.key.0),
        &agent.name,
        on,
        owners.is_none(),
        look,
    )
    .w_full()
    .h(look.px(36.0))
    .px(10.0)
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
            .key("label")
            .font(look.font(13.0, if on { 500.0 } else { 400.0 }))
            .color(if on { look.ink } else { look.muted })
            .grow(1.0)
            .min_w(0.0)
            .truncate()
            .a11y_hidden(),
    )
    .children(via);
    if let Some(owners) = owners {
        return toggle.help(skill_row::through(&agent.name, owners, state.overview()));
    }
    let toggle = if agent.shares_with.is_empty() {
        toggle
    } else {
        let all = skill_row::with_sharers(agent, state.overview());
        toggle.help(format!(
            "{} {all}",
            if on { "Take from" } else { "Give to" }
        ))
    };
    let (skill, agent) = (skill.name.clone(), agent.key.clone());
    toggle.on_press(move |state: &mut State, _: &mut Tx| {
        state.share(std::slice::from_ref(&skill), &agent, !on, true);
    })
}

fn facts(skill: &SkillOverview, look: &Look) -> El {
    let now = Timestamp::now();
    let value = |words: String| {
        text(words)
            .font(look.font(12.5, 500.0))
            .font_features([(*b"tnum", 1)])
            .color(look.ink)
            .shrink()
            .truncate()
    };
    let from = match (&skill.from, &skill.page) {
        (Some(from), Some(page)) => source(from, page, look),
        (Some(from), None) => value(from.clone()),
        (None, _) => value("This computer".into()),
    };
    let mut rows = vec![("Source", from), ("Added", value(ago(skill.added_at, now)))];
    if skill.updated_at > skill.added_at {
        rows.push(("Updated", value(ago(skill.updated_at, now))));
    }
    if let Some(files) = skill.files {
        rows.push(("Files", value(several(files, "file", "files"))));
    }
    col()
        .key("facts")
        .w_full()
        .gap(look.px(8.0))
        .child(
            text("Details")
                .font(look.font(12.0, 600.0))
                .color(look.muted),
        )
        .child(
            col()
                .w_full()
                .gap(look.px(9.0))
                .children(rows.into_iter().map(|(name, value)| {
                    row()
                        .w_full()
                        .gap(12.0)
                        .items_center()
                        .child(
                            text(name)
                                .w(look.px(64.0))
                                .shrink_by(0.0)
                                .font(look.font(12.5, 400.0))
                                .color(look.muted),
                        )
                        .child(value)
                })),
        )
}

fn source(from: &str, page: &str, look: &Look) -> El {
    let url = page.to_owned();
    let link = row()
        .key("source")
        .label(format!("{from}, opens in your browser"))
        .help(from)
        .shrink()
        .gap(5.0)
        .items_center()
        .radius(4.0)
        .hover_group()
        .child(
            text(from)
                .key("label")
                .font(look.font(12.5, 500.0))
                .color(look.ink)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        .child(
            icon(&icons::OPEN, look.px(12.5))
                .key("icon")
                .shrink_by(0.0)
                .color(look.muted)
                .group_color(look.ink)
                .a11y_hidden(),
        );
    pressable(link, look, 2.0)
        .role("link")
        .on_press(move |state: &mut State, tx: &mut Tx| {
            if let Err(error) = tx.open_url(&url) {
                state.outcome = Some(Outcome::failed(&error));
            }
        })
}

fn footer(skill: &SkillOverview, look: &Look) -> El {
    let dir = skill.dir.clone();
    let folder = skill.files.is_some().then(|| {
        side_button("open-folder", "Open folder", true, look)
            .h(look.px(30.0))
            .px(11.0)
            .on_press(move |state: &mut State, tx: &mut Tx| {
                if let Err(error) = tx.open_path(&dir) {
                    state.outcome = Some(Outcome::failed(&error));
                }
            })
    });
    let name = skill.name.clone();
    let remove = remove_button(
        "remove",
        "Moves it to the trash, and takes it from every agent",
        look,
    )
    .on_press(move |state: &mut State, _: &mut Tx| state.remove_skills(vec![name.clone()]));
    row()
        .w_full()
        .shrink_by(0.0)
        .px(20.0)
        .py(look.px(14.0))
        .gap(8.0)
        .items_center()
        .border_sides([1.0, 0.0, 0.0, 0.0], look.line)
        .children(folder)
        .child(spacer())
        .child(remove)
}
