use std::path::Path;

use am_core::{ProjectAgent, ProjectDetail, ProjectSkill, ProjectSkillState, UnreadableFolder};
use rune::tok::TextStyle;
use rune::{Align, El, ScrollSpec, TextEdit, Tx, col, el, icon, row, spacer, text, text_input};

use crate::add::{SIDES, field_box};
use crate::controls::{icon_button, line, main_button, pressable, side_button};
use crate::icons;
use crate::project::panels::{add_panel, inspector_panel};
use crate::project::{SkillFilter, outdated_count};
use crate::prompt::compact_path;
use crate::sidebar;
use crate::state::State;
use crate::theme::Look;

const PANEL_WIDTH: f32 = 380.0;
const CARD_HEIGHT: f32 = 122.0;
const CARD_GAP: f32 = 12.0;
const ROW_GAP: f32 = 10.0;
const NARROWEST: f32 = 340.0;
const MOST_ACROSS: u8 = 4;
const CELL: f32 = 28.0;

pub(super) fn view(state: &State, detail: &ProjectDetail, look: &Look) -> El {
    let open_skill = state
        .project
        .open_skill
        .as_ref()
        .and_then(|name| detail.skills.iter().find(|one| one.name == *name));
    let has_panel = state.project.adding || open_skill.is_some();
    let page_width = look.window.0 - look.px(sidebar::WIDTH);
    let side_width = look.px(PANEL_WIDTH);
    let beside = page_width - side_width >= look.px(460.0);

    if !beside {
        let panel = if state.project.adding {
            Some(add_panel(state, detail, false, side_width, look))
        } else {
            open_skill.map(|skill| inspector_panel(state, detail, skill, false, side_width, look))
        };
        if let Some(panel) = panel {
            return row()
                .key("project-skills-tab")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(panel);
        }
    }

    let workspace_width = if has_panel {
        page_width - side_width
    } else {
        page_width
    };
    let room = (workspace_width - 2.0 * SIDES).max(200.0);

    let main = workspace(state, detail, room, look);
    let right = if state.project.adding {
        Some(add_panel(state, detail, true, side_width, look))
    } else {
        open_skill.map(|skill| inspector_panel(state, detail, skill, true, side_width, look))
    };

    row()
        .key("project-skills-tab")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(main)
        .children(right)
}

fn workspace(state: &State, detail: &ProjectDetail, room: f32, look: &Look) -> El {
    let capable: Vec<&ProjectAgent> = detail
        .agents
        .iter()
        .filter(|agent| agent.skills_dir.is_some())
        .collect();
    let warning = (!detail.unreadable.is_empty())
        .then(|| unreadable_banner(&detail.unreadable, &detail.home, look));

    if detail.skills.is_empty() {
        return col()
            .key("project-skills-workspace")
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .min_h(0.0)
            .children(warning.map(|banner| col().px(SIDES).pt(look.px(16.0)).child(banner)))
            .child(empty_skills(state, &capable, look));
    }

    let filtered = filtered_skills(state, detail);
    let content = if filtered.is_empty() {
        no_match(state, look)
    } else {
        skill_grid(state, detail, &capable, &filtered, room, look)
    };

    col()
        .key("project-skills-workspace")
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(
            col()
                .w_full()
                .pt(look.px(16.0))
                .px(SIDES)
                .gap(look.px(12.0))
                .children(warning)
                .child(toolbar(state, detail, room, !capable.is_empty(), look)),
        )
        .child(content)
}

fn empty_skills(state: &State, capable: &[&ProjectAgent], look: &Look) -> El {
    let library_count = state.overview().map_or(0, |overview| overview.skills.len());
    let folders: Vec<&str> = capable
        .iter()
        .filter_map(|agent| agent.skills_dir.as_deref())
        .take(3)
        .collect();
    let folder_hint = if folders.is_empty() {
        "None of your active agents read per-project skill folders.".to_owned()
    } else {
        format!(
            "Project skills live inside this repository ({}). Add skills from your library, or drag them onto this project in the sidebar.",
            folders.join(", ")
        )
    };
    let can_add = !capable.is_empty() && library_count > 0;
    let action = if can_add {
        main_button("empty-add-project-skills", "Add from library", true, look)
            .mt(look.px(4.0))
            .on_press(|state: &mut State, _: &mut Tx| state.open_project_add_panel())
    } else if library_count == 0 {
        main_button("empty-go-discover", "Browse skills", true, look)
            .mt(look.px(4.0))
            .on_press(|state: &mut State, _: &mut Tx| state.open_add())
    } else {
        side_button("empty-open-settings", "Manage agents", true, look)
            .mt(look.px(4.0))
            .on_press(|state: &mut State, _: &mut Tx| state.open_settings())
    };

    col()
        .key("project-skills-empty")
        .w_full()
        .grow(1.0)
        .center()
        .px(SIDES)
        .child(
            col()
                .w_full()
                .max_w(look.px(440.0))
                .items_center()
                .gap(look.px(10.0))
                .child(
                    el().size(look.px(46.0), look.px(46.0))
                        .radius(12.0)
                        .fill(look.card)
                        .border(1.0, look.line)
                        .center()
                        .child(
                            icon(&icons::SKILLS, look.px(20.0))
                                .color(look.muted)
                                .a11y_hidden(),
                        ),
                )
                .child(
                    text("No skills in this project yet")
                        .font(look.font(16.0, 620.0))
                        .color(look.ink)
                        .align(Align::Center),
                )
                .child(line(&folder_hint, look).align(Align::Center))
                .child(action),
        )
}

fn toolbar(
    state: &State,
    detail: &ProjectDetail,
    room: f32,
    has_capable_agents: bool,
    look: &Look,
) -> El {
    let library_count = state.overview().map_or(0, |overview| overview.skills.len());
    let can_add = has_capable_agents && library_count > 0;
    let add_btn = if state.project.adding {
        side_button("project-add-skills", "Add from library", true, look)
            .h(look.px(32.0))
            .px(12.0)
            .fill(look.selected)
            .on_press(|state: &mut State, _: &mut Tx| {
                state.project.adding = false;
                state.project.add_picked.clear();
            })
    } else {
        let btn = main_button("project-add-skills", "Add from library", can_add, look)
            .h(look.px(32.0))
            .px(12.0);
        if can_add {
            btn.on_press(|state: &mut State, _: &mut Tx| state.open_project_add_panel())
        } else {
            btn
        }
    };

    let inline = room >= look.px(740.0);
    if inline {
        row()
            .w_full()
            .gap(10.0)
            .items_center()
            .child(filter_rail(state, detail, look))
            .child(spacer())
            .child(search_input(state, look).w(look.px(220.0)).shrink_by(0.0))
            .child(add_btn)
    } else {
        col()
            .w_full()
            .gap(look.px(10.0))
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .items_center()
                    .child(search_input(state, look).grow(1.0).min_w(0.0))
                    .child(add_btn),
            )
            .child(filter_rail(state, detail, look))
    }
}

fn filter_rail(state: &State, detail: &ProjectDetail, look: &Look) -> El {
    let total = detail.skills.len();
    let lib = detail
        .skills
        .iter()
        .filter(|skill| skill.states.values().any(ProjectSkillState::is_managed))
        .count();
    let local = detail
        .skills
        .iter()
        .filter(|skill| skill.states.values().all(|s| !s.is_managed()))
        .count();
    let stale = outdated_count(detail);

    let mut pills = vec![
        filter_pill(
            "project-filter-all",
            "All",
            total,
            false,
            SkillFilter::All,
            state.project.filter == SkillFilter::All,
            look,
        ),
        filter_pill(
            "project-filter-library",
            "Library",
            lib,
            false,
            SkillFilter::Library,
            state.project.filter == SkillFilter::Library,
            look,
        ),
        filter_pill(
            "project-filter-local",
            "Project only",
            local,
            false,
            SkillFilter::ProjectOnly,
            state.project.filter == SkillFilter::ProjectOnly,
            look,
        ),
    ];
    if stale > 0 || state.project.filter == SkillFilter::Outdated {
        pills.push(filter_pill(
            "project-filter-outdated",
            "Outdated",
            stale,
            stale > 0,
            SkillFilter::Outdated,
            state.project.filter == SkillFilter::Outdated,
            look,
        ));
    }
    row()
        .key("project-filters")
        .role("radiogroup")
        .label("Filter project skills")
        .padding(3.0)
        .gap(2.0)
        .shrink_by(0.0)
        .items_center()
        .radius(8.0)
        .fill(look.card)
        .border(1.0, look.line)
        .children(pills)
}

fn filter_pill(
    key: &str,
    name: &str,
    count: usize,
    highlight: bool,
    target: SkillFilter,
    on: bool,
    look: &Look,
) -> El {
    let ink = if on { look.accent } else { look.muted };
    let count_ink = if on || highlight {
        look.accent
    } else {
        look.muted
    };
    let pill = row()
        .key(key)
        .label(format!("{name} {count}"))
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
        .child(
            text(count.to_string())
                .key("status")
                .font(look.font(11.5, 550.0))
                .font_features([(*b"tnum", 1)])
                .color(count_ink)
                .a11y_hidden(),
        );
    let pill = if on {
        pill.fill(look.tint)
    } else {
        pill.hover_fill(look.hover).press_fill(look.selected)
    };
    pressable(pill, look, 1.0)
        .role("radio")
        .on_press(move |state: &mut State, _: &mut Tx| state.project.filter = target)
}

fn search_input(state: &State, look: &Look) -> El {
    let field = text_input(&state.project.query, look.font(13.0, 400.0))
        .single_line()
        .key("search-project-skills")
        .label("Search project skills")
        .placeholder("Search skills…", look.muted)
        .color(look.ink)
        .caret_color(look.ink)
        .grow(1.0)
        .min_w(0.0)
        .on_edit(|state: &mut State| &mut state.project.query);
    let clear = (!state.project.query.text.is_empty()).then(|| {
        icon_button(
            "clear-project-query",
            "Clear",
            &icons::CLOSE,
            22.0,
            12.0,
            false,
            look,
        )
        .on_press(|state: &mut State, _: &mut Tx| state.project.query = TextEdit::default())
    });
    let inside = row()
        .w_full()
        .h(look.px(32.0))
        .pl(10.0)
        .pr(6.0)
        .gap(7.0)
        .items_center()
        .child(
            icon(&icons::SEARCH, look.px(14.0))
                .key("icon")
                .color(look.muted)
                .a11y_hidden(),
        )
        .child(field)
        .children(clear);
    field_box(inside, look)
}

fn filtered_skills<'a>(state: &State, detail: &'a ProjectDetail) -> Vec<&'a ProjectSkill> {
    let query = state.project.query.text.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    detail
        .skills
        .iter()
        .filter(|skill| match state.project.filter {
            SkillFilter::All => true,
            SkillFilter::Library => skill.states.values().any(ProjectSkillState::is_managed),
            SkillFilter::ProjectOnly => skill.states.values().all(|s| !s.is_managed()),
            SkillFilter::Outdated => skill
                .states
                .values()
                .any(|s| matches!(s, ProjectSkillState::Copied { outdated: true, .. })),
        })
        .filter(|skill| {
            words.iter().all(|word| {
                skill.name.to_lowercase().contains(word)
                    || skill.about.to_lowercase().contains(word)
                    || skill
                        .from
                        .as_deref()
                        .is_some_and(|from| from.to_lowercase().contains(word))
            })
        })
        .collect()
}

fn no_match(state: &State, look: &Look) -> El {
    let query = state.project.query.text.trim();
    let copy = if !query.is_empty() {
        format!("No project skills match “{query}”.")
    } else {
        "No skills in this project match that filter.".to_owned()
    };
    col()
        .key("project-skills-no-match")
        .w_full()
        .grow(1.0)
        .center()
        .px(SIDES)
        .child(
            col()
                .items_center()
                .gap(look.px(8.0))
                .child(
                    text("No matching skills")
                        .font(look.font(14.5, 620.0))
                        .color(look.ink),
                )
                .child(line(&copy, look).align(Align::Center))
                .child(
                    side_button("reset-project-filters", "Show all skills", true, look)
                        .mt(look.px(4.0))
                        .on_press(|state: &mut State, _: &mut Tx| {
                            state.project.query = TextEdit::default();
                            state.project.filter = SkillFilter::All;
                        }),
                ),
        )
}

fn skill_grid(
    state: &State,
    detail: &ProjectDetail,
    capable: &[&ProjectAgent],
    skills: &[&ProjectSkill],
    room: f32,
    look: &Look,
) -> El {
    let fits = |count: &u8| {
        let count = f32::from(*count);
        count * look.px(NARROWEST) + (count - 1.0) * CARD_GAP <= room
    };
    let across: usize = (1..=MOST_ACROSS).rev().find(fits).unwrap_or(1).into();
    let rows = skills.chunks(across).map(|chunk| {
        let cells = (0..across).map(|at| match chunk.get(at) {
            Some(skill) => skill_card(state, detail, capable, skill, look),
            None => el().w(0.0).grow(1.0).h(look.px(CARD_HEIGHT)),
        });
        row().w_full().gap(CARD_GAP).items_start().children(cells)
    });

    col()
        .key("project-skills-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .pt(look.px(14.0))
                .pb(24.0)
                .px(SIDES)
                .gap(ROW_GAP)
                .children(rows),
        )
}

fn skill_card(
    state: &State,
    detail: &ProjectDetail,
    capable: &[&ProjectAgent],
    skill: &ProjectSkill,
    look: &Look,
) -> El {
    let open = state.project.open_skill.as_deref() == Some(skill.name.as_str());
    let badge = skill_badge(skill, look);
    let about = if skill.about.is_empty() {
        "No description"
    } else {
        skill.about.as_str()
    };
    let source = skill_source_label(detail, skill);

    let marks: Vec<El> = capable
        .iter()
        .take(5)
        .map(|agent| agent_mark(state, skill, agent, look))
        .collect();
    let extra = capable.len().saturating_sub(5);
    let open_more = skill.name.clone();
    let extra_pill = (extra > 0).then(|| {
        let btn = el()
            .key("project-more-agents")
            .label(format!("{extra} more agents"))
            .size(look.px(34.0), look.px(CELL))
            .shrink_by(0.0)
            .center()
            .radius(7.0)
            .border(1.0, look.line)
            .hover_fill(look.hover)
            .child(
                text(format!("+{extra}"))
                    .key("label")
                    .font(look.font(11.5, 550.0))
                    .font_features([(*b"tnum", 1)])
                    .color(look.muted)
                    .a11y_hidden(),
            );
        pressable(btn, look, 1.0).on_press(move |state: &mut State, _: &mut Tx| {
            state.project.adding = false;
            state.project.open_skill = Some(open_more.clone());
        })
    });

    let card = col()
        .key(format!("project-skill-{}", skill.name))
        .label(format!("{}, {about}", skill.name))
        .w(0.0)
        .grow(1.0)
        .h(look.px(CARD_HEIGHT))
        .radius(10.0)
        .clip_x()
        .clip_y()
        .focus_selected(open)
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(14.0)
                .pt(12.0)
                .pb(8.0)
                .gap(look.px(6.0))
                .child(
                    row()
                        .w_full()
                        .h(look.px(22.0))
                        .gap(8.0)
                        .items_center()
                        .child(
                            text(skill.name.as_str())
                                .font(look.font(13.5, 620.0).tracking(look.px(-0.15)))
                                .color(look.ink)
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate(),
                        )
                        .children(badge),
                )
                .child(
                    text(about)
                        .font(TextStyle {
                            line_height: look.px(17.5),
                            ..look.font(12.5, 400.0)
                        })
                        .color(look.muted)
                        .w_full()
                        .wrap()
                        .max_lines(2),
                ),
        )
        .child(
            row()
                .w_full()
                .h(look.px(40.0))
                .shrink_by(0.0)
                .px(14.0)
                .gap(10.0)
                .items_center()
                .border_sides([1.0, 0.0, 0.0, 0.0], look.line.alpha(0.55))
                .child(
                    text(source)
                        .font(look.font(11.5, 450.0))
                        .color(look.muted)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    row()
                        .shrink_by(0.0)
                        .gap(4.0)
                        .items_center()
                        .children(marks)
                        .children(extra_pill),
                ),
        );

    let card = if open {
        card.fill(open_fill(look))
            .border(1.0, look.muted.alpha(0.75))
    } else {
        card.fill(look.card)
            .border(1.0, look.line)
            .hover_fill(look.control)
            .hover_border(look.edge)
    };
    let opened = skill.name.clone();
    pressable(card, look, 2.0).on_press(move |state: &mut State, _: &mut Tx| {
        state.project.adding = false;
        let same = state.project.open_skill.as_deref() == Some(opened.as_str());
        state.project.open_skill = (!same).then(|| opened.clone());
    })
}

fn agent_mark(state: &State, skill: &ProjectSkill, agent: &ProjectAgent, look: &Look) -> El {
    let entry = skill.states.get(&agent.key);
    let present = entry.is_some();
    let local = matches!(entry, Some(ProjectSkillState::Local { .. }));
    let logo = state.logos.view(
        &agent.icon.0,
        agent.badge.as_ref().map(|b| b.0.as_str()),
        &agent.name,
        look,
    );
    let help = match entry {
        Some(ProjectSkillState::Local { .. }) => {
            format!("Owned by this project in {}", agent.name)
        }
        Some(_) => format!("Remove from {} in this project", agent.name),
        None if skill.library.is_some() => format!("Add to {} in this project", agent.name),
        None => format!(
            "Not in your library, so it can't be copied to {}",
            agent.name
        ),
    };
    let mark = el()
        .key(format!("project-mark-{}-{}", skill.name, agent.key.0))
        .label(&agent.name)
        .help(help)
        .size(look.px(CELL), look.px(CELL))
        .shrink_by(0.0)
        .center()
        .radius(7.0)
        .hover_group()
        .child(
            el().key("icon")
                .a11y_hidden()
                .group_opacity(if present { 1.0 } else { 0.24 }, 1.0)
                .child(logo),
        );
    let mark = match entry {
        Some(ProjectSkillState::Local { .. }) => mark
            .fill(look.page)
            .border_sides([0.0, 0.0, 2.0, 0.0], look.muted),
        Some(ProjectSkillState::Broken { .. }) => mark
            .fill(tile_fill(look))
            .border_sides([0.0, 0.0, 2.0, 0.0], look.danger),
        Some(ProjectSkillState::Copied { edited: true, .. }) => mark
            .fill(tile_fill(look))
            .border_sides([0.0, 0.0, 2.0, 0.0], look.warning),
        Some(_) => mark
            .fill(tile_fill(look))
            .border_sides([0.0, 0.0, 2.0, 0.0], look.accent)
            .hover_fill(look.hover),
        None => mark.hover_fill(look.hover),
    };

    let Some(lib_name) = skill.library.clone() else {
        return mark.role("checkbox").checked(present).disabled(true);
    };
    if local {
        return mark.role("checkbox").checked(true).disabled(true);
    }
    let agent_key = agent.key.clone();
    let give = !present;
    pressable(mark, look, 1.0)
        .role("checkbox")
        .checked(present)
        .press_scale(0.94)
        .on_press(move |state: &mut State, _: &mut Tx| {
            state.toggle_project_skill_agent(lib_name.clone(), agent_key.clone(), give);
        })
}

fn unreadable_banner(unreadable: &[UnreadableFolder], home: &Path, look: &Look) -> El {
    let lines = unreadable.iter().map(|one| {
        let dir = compact_path(&one.dir, home);
        line(&format!("{dir}: {}", one.error), look)
            .color(look.warning)
            .selectable(true)
    });
    col()
        .key("project-unreadable")
        .w_full()
        .px(14.0)
        .py(look.px(10.0))
        .gap(look.px(4.0))
        .radius(10.0)
        .fill(look.card)
        .border(1.0, look.warning.alpha(0.5))
        .child(
            row()
                .gap(7.0)
                .items_center()
                .child(
                    icon(&icons::ALERT, look.px(14.0))
                        .key("icon")
                        .color(look.warning)
                        .a11y_hidden(),
                )
                .child(
                    text("Some skill folders in this project couldn't be opened")
                        .key("label")
                        .font(look.font(12.5, 600.0))
                        .color(look.ink),
                ),
        )
        .children(lines)
}

fn skill_badge(skill: &ProjectSkill, look: &Look) -> Option<El> {
    let broken = skill
        .states
        .values()
        .any(|s| matches!(s, ProjectSkillState::Broken { .. }));
    let edited = skill
        .states
        .values()
        .any(|s| matches!(s, ProjectSkillState::Copied { edited: true, .. }));
    let outdated = skill
        .states
        .values()
        .any(|s| matches!(s, ProjectSkillState::Copied { outdated: true, .. }));
    let project_only = skill.states.values().all(|s| !s.is_managed());

    let (words, color, fill) = if broken {
        ("Broken", look.danger, look.danger.alpha(0.14))
    } else if edited {
        ("Edited", look.warning, look.warning.alpha(0.14))
    } else if outdated {
        ("Outdated", look.accent, look.tint)
    } else if project_only {
        ("Project only", look.muted, look.page)
    } else {
        return None;
    };
    Some(
        row()
            .h(look.px(20.0))
            .px(7.0)
            .shrink_by(0.0)
            .items_center()
            .radius(5.0)
            .fill(fill)
            .border(1.0, color.alpha(0.35))
            .child(text(words).font(look.font(11.0, 600.0)).color(color)),
    )
}

fn skill_source_label(detail: &ProjectDetail, skill: &ProjectSkill) -> String {
    if let Some(from) = &skill.from {
        return from.clone();
    }
    if skill.states.values().all(|s| !s.is_managed()) {
        if let Some(first) = skill.states.values().next() {
            return relative_display(first.path(), &detail.path);
        }
        return "Project only".into();
    }
    "Local library".into()
}

pub(super) fn relative_display(path: &Path, project: &Path) -> String {
    match path.strip_prefix(project) {
        Ok(rel) => rel.display().to_string(),
        Err(_) => path.display().to_string(),
    }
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
