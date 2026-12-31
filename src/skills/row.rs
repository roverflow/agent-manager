use am_core::agents::AgentKey;
use am_core::{AgentOverview, Overview, SkillOverview};
use rune::tok::TextStyle;
use rune::{DragPayload, El, Tx, col, el, icon, row, spacer, text};

use crate::controls::{checkbox, pressable};
use crate::icons;
use crate::outcome::named;
use crate::skills::{Dragged, Held};
use crate::state::State;
use crate::status::several;
use crate::theme::Look;

pub(super) const HEIGHT: f32 = 122.0;
pub(super) const ROW_GAP: f32 = 10.0;
pub(super) const CARD_GAP: f32 = 12.0;
const CELL: f32 = 28.0;
const BETWEEN: f32 = 4.0;
const MORE: f32 = 38.0;

/// Minimum width of a skill card so descriptions and agent toggles breathe.
const NARROWEST: f32 = 370.0;
/// Minimum space reserved for the source label on the left of the card footer.
const SOURCE_MIN: f32 = 104.0;
/// Maximum cards side by side on very wide monitors.
const MOST_ACROSS: u8 = 5;

/// How the grid of skill cards uses the available width.
#[derive(Debug, Clone, Copy)]
pub(super) struct Layout {
    pub(super) across: usize,
    /// How many agents have an individual toggle on each card.
    marks: usize,
    /// How many agents are folded into the trailing overflow pill.
    rest: usize,
}

impl Layout {
    pub(super) fn fitting(agents: usize, width: f32, look: &Look) -> Self {
        let fits_across = |count: &u8| {
            let count = f32::from(*count);
            count * look.px(NARROWEST) + (count - 1.0) * CARD_GAP <= width
        };
        let across = (1..=MOST_ACROSS).rev().find(fits_across).unwrap_or(1);
        let card_width = (width - f32::from(across - 1) * CARD_GAP) / f32::from(across);
        let footer_room = (card_width - 28.0 - look.px(SOURCE_MIN) - 10.0).max(0.0);
        let fits_marks = |marks: &u8| f32::from(*marks) * (look.px(CELL) + BETWEEN) <= footer_room;
        let most: usize = (3..=8).rev().find(fits_marks).unwrap_or(3).into();
        let marks = if agents <= most { agents } else { most - 1 };
        Self {
            across: across.into(),
            marks,
            rest: agents - marks,
        }
    }
}

pub(super) fn view(state: &State, skill: &SkillOverview, layout: Layout, look: &Look) -> El {
    let name = skill.name.as_str();
    let open = state.skills.open.as_ref() == Some(&skill.name);
    let picked = state.skills.picked.contains(&skill.name);
    let missing = skill.files.is_none();
    let (about, about_colour) = match (skill.files, skill.about.as_str()) {
        (None, _) => ("Its files are gone from your library", look.danger),
        (_, "") => ("No description", look.muted),
        (_, about) => (about, look.muted),
    };
    let status = update(state, skill, look)
        .or_else(|| missing.then(|| missing_badge(look)))
        .or_else(|| tag_badges(&skill.tags, look));
    let header = row()
        .key("head")
        .w_full()
        .h(look.px(24.0))
        .gap(8.0)
        .items_center()
        .child(tick(skill, picked, look))
        .child(
            col().key("what").grow(1.0).min_w(0.0).child(
                text(name)
                    .key("name")
                    .font(look.font(13.5, 620.0).tracking(look.px(-0.15)))
                    .color(look.ink)
                    .truncate()
                    .help_when_truncated(name),
            ),
        )
        .children(status);
    let body = col()
        .key("body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(14.0)
        .pt(12.0)
        .pb(8.0)
        .gap(look.px(6.0))
        .child(header)
        .child(
            text(about)
                .key("about")
                .font(TextStyle {
                    line_height: look.px(17.5),
                    ..look.font(12.5, 400.0)
                })
                .color(about_colour)
                .w_full()
                .wrap()
                .max_lines(2)
                .help_when_truncated(about),
        );
    let source = skill.from.as_deref().unwrap_or("Local");
    let footer = row()
        .key("foot")
        .w_full()
        .h(look.px(40.0))
        .shrink_by(0.0)
        .px(14.0)
        .gap(10.0)
        .items_center()
        .border_sides([1.0, 0.0, 0.0, 0.0], look.line.alpha(0.55))
        .child(
            text(source)
                .key("from")
                .grow(1.0)
                .min_w(0.0)
                .font(look.font(11.5, 450.0))
                .color(look.muted)
                .truncate()
                .help_when_truncated(source),
        )
        .child(marks(state, skill, layout, look));
    let card = col()
        .key(format!("skill-{name}"))
        .label(format!("{name}, {about}"))
        .w(0.0)
        .grow(1.0)
        .h(look.px(HEIGHT))
        .radius(10.0)
        .clip_x()
        .clip_y()
        .focus_selected(open)
        .child(body)
        .child(footer);
    let card = if picked {
        card.fill(look.card)
            .border(1.0, look.accent.alpha(0.75))
            .hover_fill(look.control)
    } else if open {
        card.fill(open_fill(look))
            .border(1.0, look.muted.alpha(0.75))
    } else if missing {
        card.fill(look.card)
            .border(1.0, look.danger.alpha(0.45))
            .hover_fill(look.control)
            .hover_border(look.danger.alpha(0.75))
    } else {
        card.fill(look.card)
            .border(1.0, look.line)
            .hover_fill(look.control)
            .hover_border(look.edge)
    };
    let (opened, dragged, shown) = (skill.name.clone(), skill.name.clone(), skill.name.clone());
    let look = *look;
    pressable(card, &look, 2.0)
        .on_press(move |state: &mut State, _: &mut Tx| {
            let same = state.skills.open.as_ref() == Some(&opened);
            state.skills.open = (!same).then(|| opened.clone());
        })
        .draggable(move |state: &State| Some(DragPayload::new(state.dragged(&dragged))))
        .on_payload_drag_start(|state: &mut State, _, _: &mut Tx| {
            state.agents_folded = false;
            state.projects_folded = false;
        })
        .drag_ghost_offset(12.0, 38.0)
        .drag_preview(move |state: &State| preview(&state.dragged(&shown), &look))
}

fn missing_badge(look: &Look) -> El {
    row()
        .h(look.px(20.0))
        .px(7.0)
        .shrink_by(0.0)
        .items_center()
        .radius(5.0)
        .fill(look.danger.alpha(0.14))
        .border(1.0, look.danger.alpha(0.4))
        .child(
            text("Missing")
                .font(look.font(11.0, 600.0))
                .color(look.danger),
        )
}

fn tag_badges(tags: &[String], look: &Look) -> Option<El> {
    let first = tags.first()?;
    let extra = tags.len().saturating_sub(1);
    Some(
        row()
            .shrink_by(0.0)
            .gap(4.0)
            .items_center()
            .child(tag_pill(first, look))
            .children((extra > 0).then(|| {
                text(format!("+{extra}"))
                    .font(look.font(11.0, 500.0))
                    .font_features([(*b"tnum", 1)])
                    .color(look.muted)
            })),
    )
}

pub(super) fn tag_pill(name: &str, look: &Look) -> El {
    row()
        .h(look.px(20.0))
        .px(7.0)
        .shrink_by(0.0)
        .items_center()
        .radius(5.0)
        .fill(look.page)
        .border(1.0, look.line)
        .child(
            text(name)
                .font(look.font(11.0, 500.0))
                .color(look.muted)
                .max_w(look.px(92.0))
                .truncate(),
        )
}

/// What follows the pointer while skills are dragged.
fn preview(dragged: &Dragged, look: &Look) -> El {
    row().child(
        row()
            .h(look.px(32.0))
            .px(12.0)
            .items_center()
            .radius(8.0)
            .fill(look.control)
            .border(1.0, look.edge)
            .shadow(6.0, 20.0, look.shade)
            .child(
                text(named(&dragged.0))
                    .font(look.font(13.0, 600.0))
                    .color(look.ink),
            ),
    )
}

fn tick(skill: &SkillOverview, on: bool, look: &Look) -> El {
    let name = skill.name.clone();
    checkbox("pick", &format!("Select {name}"), on, true, look)
        .h(look.px(24.0))
        .px(4.5)
        .ml(-4.5)
        .mr(-2.5)
        .shrink_by(0.0)
        .radius(6.0)
        .on_press(move |state: &mut State, _: &mut Tx| state.toggle_pick(&name))
}

pub(super) fn update(state: &State, skill: &SkillOverview, look: &Look) -> Option<El> {
    if state.skills.updating.contains(&skill.name) {
        return Some(
            update_pill("Updating…", false, look).label(format!("Updating {}", skill.name)),
        );
    }
    state.can_update(&skill.name).then(|| {
        let name = skill.name.clone();
        update_pill("Update", true, look)
            .label(format!("Update {name}"))
            .on_press(move |state: &mut State, _: &mut Tx| {
                state.update_skills(std::slice::from_ref(&name));
            })
    })
}

fn update_pill(words: &str, enabled: bool, look: &Look) -> El {
    let pill = row()
        .key("update")
        .label(words)
        .h(look.px(24.0))
        .px(8.0)
        .gap(4.0)
        .shrink_by(0.0)
        .items_center()
        .radius(6.0);
    if enabled {
        pressable(pill, look, 2.0)
            .fill(look.tint)
            .border(1.0, look.accent.alpha(0.5))
            .hover_border(look.accent)
            .press_scale(0.97)
            .child(
                icon(&icons::ARROW_UP, look.px(11.0))
                    .key("icon")
                    .color(look.accent)
                    .a11y_hidden(),
            )
            .child(
                text(words)
                    .key("label")
                    .font(look.font(11.5, 600.0))
                    .color(look.accent)
                    .a11y_hidden(),
            )
    } else {
        pill.disabled(true)
            .fill(look.control)
            .border(1.0, look.line)
            .child(
                text(words)
                    .key("label")
                    .font(look.font(11.5, 500.0))
                    .color(look.muted)
                    .a11y_hidden(),
            )
    }
}

fn marks(state: &State, skill: &SkillOverview, layout: Layout, look: &Look) -> El {
    let agents = state
        .overview()
        .map_or(&[][..], |overview| &overview.agents);
    let rest = agents.get(layout.marks..).unwrap_or_default();
    let marks = agents.iter().take(layout.marks);
    let strip = row()
        .key("agents")
        .role("group")
        .label("Agents")
        .shrink_by(0.0)
        .gap(BETWEEN)
        .items_center()
        .children(marks.map(|agent| mark(state, skill, agent, look)))
        .children((layout.rest > 0).then(|| more(state, skill, rest, look)));
    if agents.is_empty() { spacer() } else { strip }
}

fn mark(state: &State, skill: &SkillOverview, agent: &AgentOverview, look: &Look) -> El {
    let held = state.held(skill, &agent.key);
    let on = held != Held::No;
    let name = agent.name.as_str();
    let all = with_sharers(agent, state.overview());
    let help = match &held {
        Held::No => format!("Give to {all}"),
        Held::Yes => format!("Take from {all}"),
        Held::Through(owners) => through(name, owners, state.overview()),
    };
    let logo = state.logos.view(
        &agent.icon.0,
        agent.badge.as_ref().map(|b| b.0.as_str()),
        name,
        look,
    );
    let mark = el()
        .key(format!("mark-{}", agent.key.0))
        .label(name)
        .help(help)
        .size(look.px(CELL), look.px(CELL))
        .shrink_by(0.0)
        .center()
        .radius(7.0)
        .hover_group()
        .child(
            el().key("icon")
                .a11y_hidden()
                .group_opacity(if on { 1.0 } else { 0.24 }, 1.0)
                .child(logo),
        );
    let mark = match &held {
        Held::Yes => mark
            .fill(tile_fill(look))
            .border_sides([0.0, 0.0, 2.0, 0.0], look.accent)
            .hover_fill(look.hover),
        Held::Through(_) => mark
            .fill(look.page)
            .border_sides([0.0, 0.0, 2.0, 0.0], look.muted),
        Held::No => mark.hover_fill(look.hover),
    };
    if matches!(held, Held::Through(_)) {
        return mark.role("checkbox").checked(true).disabled(true);
    }
    let (skill, agent) = (skill.name.clone(), agent.key.clone());
    pressable(mark, look, 1.0)
        .role("checkbox")
        .checked(on)
        .press_scale(0.94)
        .on_press(move |state: &mut State, _: &mut Tx| {
            state.share(std::slice::from_ref(&skill), &agent, !on, true);
        })
}

/// The agent, and the ones that change with it because they use the same folder.
pub(super) fn with_sharers(agent: &AgentOverview, overview: Option<&Overview>) -> String {
    let agents = overview.map_or(&[][..], |overview| &overview.agents);
    let others: Vec<&str> = agents
        .iter()
        .filter(|other| agent.shares_with.contains(&other.key))
        .map(|other| other.name.as_str())
        .collect();
    match others.as_slice() {
        [] => agent.name.clone(),
        [one] => format!("{} and {one}, which share a folder", agent.name),
        [one, rest @ ..] => format!(
            "{}, {one} and {} more, which share a folder",
            agent.name,
            rest.len()
        ),
    }
}

/// Why an agent has a skill that was not given to it.
pub(super) fn through(name: &str, owners: &[AgentKey], overview: Option<&Overview>) -> String {
    match owner_name(owners, overview) {
        Some(owner) => format!("{name} reads it from {owner}'s folder"),
        None => format!("{name} reads it from a folder it shares"),
    }
}

/// The name of the first owner agent when a skill is read through a shared folder.
pub(super) fn owner_name<'a>(
    owners: &[AgentKey],
    overview: Option<&'a Overview>,
) -> Option<&'a str> {
    let agents = overview.map_or(&[][..], |overview| &overview.agents);
    agents
        .iter()
        .find(|agent| owners.contains(&agent.key))
        .map(|agent| agent.name.as_str())
}

/// The agents that do not fit on the card. Pressing it opens the inspector with all agents.
fn more(state: &State, skill: &SkillOverview, rest: &[AgentOverview], look: &Look) -> El {
    let having = rest
        .iter()
        .filter(|agent| state.held(skill, &agent.key) != Held::No)
        .count();
    let words = format!("+{}", rest.len());
    let help = format!(
        "{} more, of which {having} have it",
        several(rest.len(), "agent", "agents")
    );
    let name = skill.name.clone();
    let more = el()
        .key("more")
        .label(help.as_str())
        .help(help.as_str())
        .size(look.px(MORE), look.px(CELL))
        .shrink_by(0.0)
        .center()
        .radius(7.0)
        .hover_fill(look.hover)
        .press_fill(look.selected)
        .child(
            text(words)
                .key("label")
                .font(look.font(11.5, 550.0))
                .font_features([(*b"tnum", 1)])
                .color(if having > 0 { look.ink } else { look.muted })
                .a11y_hidden(),
        );
    let more = if having > 0 {
        more.fill(tile_fill(look))
            .border_sides([0.0, 0.0, 2.0, 0.0], look.accent)
    } else {
        more.border(1.0, look.line)
    };
    pressable(more, look, 1.0).on_press(move |state: &mut State, _: &mut Tx| {
        state.skills.open = Some(name.clone());
    })
}

fn tile_fill(look: &Look) -> rune::Color {
    if look.control == look.card {
        look.side
    } else {
        look.control
    }
}

fn open_fill(look: &Look) -> rune::Color {
    if look.control == look.card {
        look.hover
    } else {
        look.control
    }
}
