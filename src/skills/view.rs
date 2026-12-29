use std::borrow::Cow;
use std::rc::Rc;

use am_core::library::SkillName;
use am_core::{Overview, SkillOverview};
use rune::{
    Align, El, GrowthSpec, ScrollSpec, TextEdit, Tx, col, el, icon, row, spacer, text, text_input,
};

use crate::add::{SIDES, field_box};
use crate::controls::{
    Tick, checkbox, heading, icon_button, line, main_button, pressable, side_button, text_button,
};
use crate::icons;
use crate::sidebar;
use crate::skills::row::{self as skill_row, CARD_GAP, Layout, ROW_GAP};
use crate::skills::{Shown, Skills, accent_update_button, details, pick_bar};
use crate::state::State;
use crate::status::several;
use crate::theme::Look;

pub(crate) fn view(state: &State, overview: &Overview, look: &Look) -> El {
    let page = row()
        .key("skills-page")
        .role("main")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .fill(look.page);
    if overview.skills.is_empty() {
        return page.child(
            col()
                .w(0.0)
                .grow(1.0)
                .h_full()
                .min_h(0.0)
                .child(empty(overview, look))
                .children(state.outcome.as_ref().map(|one| one.bar(true, look))),
        );
    }
    let listed = state.listed();
    let picks = state.picks(&listed);
    let open = state
        .skills
        .open
        .as_ref()
        .and_then(|name| state.skill(name));
    let page_width = look.window.0 - look.px(sidebar::WIDTH);
    let inspector_width = look.px(details::WIDTH);
    let beside = page_width - inspector_width >= look.px(440.0);
    if let Some(skill) = open
        && !beside
    {
        return page.child(
            col()
                .w(0.0)
                .grow(1.0)
                .h_full()
                .min_h(0.0)
                .child(details::view(state, skill, false, look))
                .children(state.outcome.as_ref().map(|one| one.bar(true, look))),
        );
    }
    let workspace_width = if open.is_some() {
        page_width - inspector_width
    } else {
        page_width
    };
    let room = (workspace_width - 2.0 * SIDES).max(200.0);
    let workspace = col()
        .key("workspace")
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .pt(24.0)
                .pb(12.0)
                .px(SIDES)
                .child(title(state, overview, look))
                .child(toolbar(state, overview, room, look))
                .child(list(state, overview, &listed, &picks, room, look)),
        )
        .children(state.outcome.as_ref().map(|one| one.bar(true, look)))
        .children((!picks.is_empty()).then(|| pick_bar::view(state, overview, &picks, look)));
    page.child(workspace)
        .children(open.map(|skill| details::view(state, skill, true, look)))
}

impl Skills {
    /// Closes the details, or else clears the ticks. Whether there was either.
    pub(crate) fn step_back(&mut self) -> bool {
        if self.open.take().is_some() {
            return true;
        }
        let any = !self.picked.is_empty();
        self.picked.clear();
        any
    }
}

fn empty(overview: &Overview, look: &Look) -> El {
    let waiting: usize = overview
        .agents
        .iter()
        .map(|agent| agent.skills.importable)
        .sum();
    let copy = if waiting > 0 {
        format!(
            "Your agents already have {} on this computer. Bring them into your library, or browse skills.sh to add new ones.",
            several(waiting, "skill", "skills")
        )
    } else {
        "Skills give your coding agents reusable instructions and workflows. Browse skills.sh or bring in folders from this computer."
            .to_owned()
    };
    col()
        .key("no-skills")
        .w_full()
        .grow(1.0)
        .center()
        .px(SIDES)
        .child(
            col()
                .w_full()
                .max_w(look.px(420.0))
                .items_center()
                .gap(look.px(12.0))
                .child(
                    el().size(look.px(48.0), look.px(48.0))
                        .radius(12.0)
                        .fill(look.card)
                        .border(1.0, look.line)
                        .center()
                        .child(
                            icon(&icons::SKILLS, look.px(22.0))
                                .color(look.muted)
                                .a11y_hidden(),
                        ),
                )
                .child(heading("Your skill library is empty", look).align(Align::Center))
                .child(line(&copy, look).align(Align::Center))
                .child(
                    main_button("start-adding", "Add skills", true, look)
                        .mt(look.px(4.0))
                        .on_press(|state: &mut State, _: &mut Tx| state.open_add()),
                ),
        )
}

fn title(state: &State, overview: &Overview, look: &Look) -> El {
    let waiting: Vec<_> = state
        .updates
        .iter()
        .filter(|name| state.can_update(name))
        .cloned()
        .collect();
    let updating = state.skills.updating.len();
    let button = if !waiting.is_empty() {
        let words = match waiting.len() {
            1 => "Update 1 skill".to_owned(),
            count => format!("Update all {count}"),
        };
        Some(
            accent_update_button("update-all", &words, 32.0, 13.0, 13.0, look)
                .px(12.0)
                .radius(8.0)
                .on_press(move |state: &mut State, _: &mut Tx| state.update_skills(&waiting)),
        )
    } else if updating > 0 {
        let words = format!("Updating {}…", several(updating, "skill", "skills"));
        Some(side_button("update-all", &words, false, look))
    } else {
        None
    };
    let count = row()
        .h(look.px(22.0))
        .px(8.0)
        .items_center()
        .radius(look.px(11.0))
        .fill(look.card)
        .border(1.0, look.line)
        .child(
            text(overview.skills.len().to_string())
                .font(look.font(12.0, 550.0))
                .font_features([(*b"tnum", 1)])
                .color(look.muted),
        );
    row()
        .w_full()
        .min_h(look.px(34.0))
        .gap(10.0)
        .items_center()
        .child(heading("Skills", look))
        .child(count)
        .child(spacer())
        .children(button)
}

fn toolbar(state: &State, overview: &Overview, room: f32, look: &Look) -> El {
    let inline = room >= look.px(740.0);
    if inline {
        let search_width = if room >= look.px(1200.0) {
            300.0
        } else {
            250.0
        };
        row()
            .w_full()
            .mt(look.px(16.0))
            .gap(12.0)
            .items_center()
            .child(filters(state, overview, look).grow(1.0).min_w(0.0))
            .child(
                search(&state.skills, look)
                    .w(look.px(search_width))
                    .shrink_by(0.0),
            )
    } else {
        col()
            .w_full()
            .mt(look.px(14.0))
            .gap(look.px(10.0))
            .child(search(&state.skills, look).w_full())
            .child(filters(state, overview, look))
    }
}

fn search(skills: &Skills, look: &Look) -> El {
    let field = text_input(&skills.query, look.font(13.0, 400.0))
        .single_line()
        .key("search-skills")
        .label("Search your skills")
        .placeholder("Search skills…", look.muted)
        .color(look.ink)
        .caret_color(look.ink)
        .grow(1.0)
        .min_w(0.0)
        .on_edit(|state: &mut State| &mut state.skills.query);
    let clear = (!skills.query.text.is_empty()).then(|| {
        icon_button(
            "clear-query",
            "Clear",
            &icons::CLOSE,
            22.0,
            12.0,
            false,
            look,
        )
        .on_press(|state: &mut State, _: &mut Tx| state.skills.query = TextEdit::default())
    });
    let inside = row()
        .w_full()
        .h(look.px(34.0))
        .pl(10.0)
        .pr(6.0)
        .gap(7.0)
        .items_center()
        .child(
            icon(&icons::SEARCH, look.px(15.0))
                .key("icon")
                .color(look.muted)
                .a11y_hidden(),
        )
        .child(field)
        .children(clear);
    field_box(inside, look)
}

fn filters(state: &State, overview: &Overview, look: &Look) -> El {
    let count = |shown: &Shown| {
        overview
            .skills
            .iter()
            .filter(|skill| state.is_shown(skill, shown))
            .count()
    };
    let mut tags: Vec<&String> = overview.skills.iter().flat_map(|one| &one.tags).collect();
    tags.sort();
    tags.dedup();
    let fixed = [
        (Shown::ToUpdate, "Updates", true),
        (Shown::Unused, "Unused", false),
    ];
    let mut segments: Vec<El> = vec![filter_pill(
        "show-all",
        "All",
        None,
        false,
        Shown::All,
        state,
        look,
    )];
    let mut index = 0usize;
    for (shown, name, highlight) in fixed {
        let total = count(&shown);
        if total > 0 || shown == Shown::Unused || state.skills.shown == shown {
            segments.push(filter_pill(
                &format!("show-{index}"),
                name,
                Some(total),
                highlight && total > 0,
                shown,
                state,
                look,
            ));
        }
        index += 1;
    }
    let rail = row()
        .padding(3.0)
        .gap(2.0)
        .items_center()
        .radius(8.0)
        .fill(look.card)
        .border(1.0, look.line)
        .children(segments);
    let mut tag_chips: Vec<El> = Vec::new();
    for tag in tags {
        let shown = Shown::Tagged(tag.clone());
        let total = count(&shown);
        let on = state.skills.shown == shown;
        let pill = filter_pill(
            &format!("show-{index}"),
            tag,
            Some(total),
            false,
            shown,
            state,
            look,
        )
        .h(look.px(28.0))
        .px(9.0)
        .radius(7.0);
        tag_chips.push(if on {
            pill.border(1.0, look.accent.alpha(0.6))
        } else {
            pill
        });
        index += 1;
    }
    let divider =
        (!tag_chips.is_empty()).then(|| el().w(1.0).h(look.px(18.0)).mx(3.0).fill(look.line));
    row()
        .key("show")
        .role("radiogroup")
        .label("Which skills to show")
        .flex_wrap()
        .gap(6.0)
        .items_center()
        .child(rail)
        .children(divider)
        .children(tag_chips)
}

fn filter_pill(
    key: &str,
    name: &str,
    count: Option<usize>,
    highlight: bool,
    shown: Shown,
    state: &State,
    look: &Look,
) -> El {
    let on = state.skills.shown == shown;
    let spoken = match count {
        Some(total) => format!("{name} {total}"),
        None => name.to_owned(),
    };
    let ink = if on { look.accent } else { look.muted };
    let count_ink = if on || highlight {
        look.accent
    } else {
        look.muted
    };
    let pill = row()
        .key(key)
        .label(spoken)
        .h(look.px(26.0))
        .px(10.0)
        .gap(5.0)
        .shrink_by(0.0)
        .items_center()
        .radius(6.0)
        .hover_group()
        .checked(on)
        .child(
            text(name)
                .key("label")
                .font(look.font(12.5, if on { 600.0 } else { 500.0 }))
                .color(ink)
                .group_color(if on { look.accent } else { look.ink })
                .a11y_hidden(),
        )
        .children(count.map(|total| {
            text(total.to_string())
                .key("status")
                .font(look.font(11.5, 550.0))
                .font_features([(*b"tnum", 1)])
                .color(count_ink)
                .a11y_hidden()
        }));
    let pill = if on {
        pill.fill(look.tint)
    } else {
        pill.hover_fill(look.hover).press_fill(look.selected)
    };
    pressable(pill, look, 1.0)
        .role("radio")
        .on_press(move |state: &mut State, _: &mut Tx| state.skills.shown = shown.clone())
}

fn list(
    state: &State,
    overview: &Overview,
    listed: &Rc<[usize]>,
    picks: &[SkillName],
    width: f32,
    look: &Look,
) -> El {
    if listed.is_empty() {
        let query = state.skills.query.text.trim();
        let copy = if !query.is_empty() {
            format!("No skills match “{query}”.")
        } else {
            "None of your skills match that filter.".to_owned()
        };
        return col()
            .key("no-match")
            .w_full()
            .grow(1.0)
            .min_w(0.0)
            .center()
            .child(
                col()
                    .items_center()
                    .gap(look.px(10.0))
                    .child(
                        el().size(look.px(42.0), look.px(42.0))
                            .radius(10.0)
                            .fill(look.card)
                            .border(1.0, look.line)
                            .center()
                            .child(
                                icon(&icons::SEARCH, look.px(18.0))
                                    .color(look.muted)
                                    .a11y_hidden(),
                            ),
                    )
                    .child(
                        text("No matching skills")
                            .font(look.font(15.0, 620.0))
                            .color(look.ink),
                    )
                    .child(line(&copy, look).align(Align::Center))
                    .child(
                        side_button("show-everything", "Show all skills", true, look)
                            .mt(look.px(4.0))
                            .on_press(|state: &mut State, _: &mut Tx| {
                                state.skills.query = TextEdit::default();
                                state.skills.shown = Shown::All;
                            }),
                    ),
            );
    }
    let layout = Layout::fitting(overview.agents.len(), width, look);
    let (keys, rows) = (listed.clone(), listed.clone());
    let look = *look;
    let stride = look.px(skill_row::HEIGHT) + ROW_GAP;
    let grid = col()
        .key("skill-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            listed.len().div_ceil(layout.across),
            stride,
            move |state: &State, at| {
                let first = skills_in(state, &keys, at, layout).next();
                Cow::Owned(first.map_or_else(String::new, |skill| format!("row-{}", skill.name)))
            },
            move |state: &State, at| {
                let skills: Vec<_> = skills_in(state, &rows, at, layout).collect();
                card_row(state, &skills, layout, &look)
            },
        );
    let rows = col()
        .key("skill-list")
        .role("list")
        .label("Skills")
        .w_full()
        .min_h(0.0)
        .shrink_by(1.0)
        .scroll(ScrollSpec::default())
        .scroll_anchor_off_top()
        .child(grid);
    let filtered = !state.skills.query.text.is_empty() || state.skills.shown != Shown::All;
    col()
        .key("skills-card")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .mt(look.px(12.0))
        .child(top(
            listed.len(),
            overview.skills.len(),
            picks.len(),
            filtered,
            &look,
        ))
        .child(rows)
}

/// The skills in one row of the grid.
fn skills_in<'a>(
    state: &'a State,
    listed: &[usize],
    row: usize,
    layout: Layout,
) -> impl Iterator<Item = &'a SkillOverview> {
    let listed = listed.chunks(layout.across).nth(row).unwrap_or_default();
    let skills = state
        .overview()
        .map_or(&[][..], |overview| &overview.skills);
    listed.iter().filter_map(|at| skills.get(*at))
}

fn card_row(state: &State, skills: &[&SkillOverview], layout: Layout, look: &Look) -> El {
    let cells = (0..layout.across).map(|at| match skills.get(at) {
        Some(skill) => skill_row::view(state, skill, layout, look),
        None => el().w(0.0).grow(1.0).h(look.px(skill_row::HEIGHT)),
    });
    row()
        .w_full()
        .h(look.px(skill_row::HEIGHT) + ROW_GAP)
        .pb(ROW_GAP)
        .gap(CARD_GAP)
        .items_start()
        .children(cells)
}

fn top(listed: usize, total: usize, picked: usize, filtered: bool, look: &Look) -> El {
    let tick = match picked {
        0 => Tick::Off,
        picked if picked == listed => Tick::On,
        _ => Tick::Some,
    };
    let words = if picked > 0 {
        format!("{picked} of {listed} selected")
    } else if filtered {
        format!("Showing {listed} of {total}")
    } else {
        "Select all".to_owned()
    };
    let reset = filtered.then(|| {
        text_button("reset-filters", "Reset filters", look).on_press(
            |state: &mut State, _: &mut Tx| {
                state.skills.query = TextEdit::default();
                state.skills.shown = Shown::All;
            },
        )
    });
    row()
        .key("skills-top")
        .w_full()
        .h(look.px(28.0))
        .mb(look.px(6.0))
        .shrink_by(0.0)
        .items_center()
        .child(
            checkbox("pick-all", "Select all", tick, true, look)
                .h(look.px(26.0))
                .px(6.0)
                .ml(-6.0)
                .gap(9.0)
                .radius(6.0)
                .child(
                    text(words)
                        .key("label")
                        .font(look.font(12.0, 500.0))
                        .font_features([(*b"tnum", 1)])
                        .color(look.muted)
                        .a11y_hidden(),
                )
                .on_press(|state: &mut State, _: &mut Tx| state.toggle_all()),
        )
        .child(spacer())
        .children(reset)
}
