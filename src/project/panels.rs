use am_core::{ProjectAgent, ProjectDetail, ProjectSkill, ProjectSkillState};
use rune::{El, ScrollSpec, Tx, col, icon, row, spacer, text, text_input};

use crate::add::field_box;
use crate::controls::{
    checkbox, icon_button, line, main_button, pressable, text_button, toggle_switch,
};
use crate::icons;
use crate::outcome::Outcome;
use crate::project::skills::relative_display;
use crate::skills::remove_button;
use crate::state::State;
use crate::status::several;
use crate::theme::Look;

pub(super) fn inspector_panel(
    state: &State,
    detail: &ProjectDetail,
    skill: &ProjectSkill,
    beside: bool,
    width: f32,
    look: &Look,
) -> El {
    let close = icon_button(
        "close-project-skill",
        "Close",
        &icons::CLOSE,
        28.0,
        14.0,
        false,
        look,
    )
    .on_press(|state: &mut State, _: &mut Tx| state.project.open_skill = None);

    let capable: Vec<&ProjectAgent> = detail
        .agents
        .iter()
        .filter(|agent| agent.skills_dir.is_some())
        .collect();
    let agent_rows = capable.into_iter().enumerate().map(|(at, agent)| {
        let entry = skill.states.get(&agent.key);
        let state_label = match entry {
            Some(ProjectSkillState::Linked { .. }) => ("Linked", look.accent),
            Some(ProjectSkillState::Copied {
                edited: true,
                outdated: true,
                ..
            }) => ("Edited · outdated", look.warning),
            Some(ProjectSkillState::Copied { edited: true, .. }) => ("Edited copy", look.warning),
            Some(ProjectSkillState::Copied { outdated: true, .. }) => ("Outdated", look.accent),
            Some(ProjectSkillState::Copied { .. }) => ("Copied", look.muted),
            Some(ProjectSkillState::Broken { .. }) => ("Broken link", look.danger),
            Some(ProjectSkillState::Local { .. }) => ("Project only", look.muted),
            None => ("Not in folder", look.muted),
        };
        let rel_path = entry
            .map(|e| relative_display(e.path(), &detail.path))
            .or_else(|| {
                agent
                    .skills_dir
                    .as_deref()
                    .map(|dir| format!("{dir}/{}", skill.name))
            })
            .unwrap_or_default();
        let open_btn = entry.map(|e| {
            let folder = e.path().to_path_buf();
            icon_button(
                &format!("open-agent-skill-{}", agent.key.0),
                &format!("Open in {}", agent.name),
                &icons::OPEN,
                26.0,
                13.0,
                false,
                look,
            )
            .on_press(move |state: &mut State, tx: &mut Tx| {
                if let Err(error) = tx.open_path(&folder) {
                    state.outcome = Some(Outcome::failed(&error));
                }
            })
        });
        let can_toggle =
            skill.library.is_some() && !matches!(entry, Some(ProjectSkillState::Local { .. }));
        let switch = toggle_switch(
            &format!("inspector-toggle-{}", agent.key.0),
            &format!(
                "{} {} in this project",
                if entry.is_some() {
                    "Remove from"
                } else {
                    "Add to"
                },
                agent.name
            ),
            entry.is_some(),
            can_toggle,
            look,
        );
        let switch = if let (true, Some(lib_name)) = (can_toggle, skill.library.clone()) {
            let key = agent.key.clone();
            let give = entry.is_none();
            switch.on_press(move |state: &mut State, _: &mut Tx| {
                state.toggle_project_skill_agent(lib_name.clone(), key.clone(), give);
            })
        } else {
            switch
        };
        let item = row()
            .w_full()
            .min_h(look.px(48.0))
            .px(12.0)
            .py(look.px(8.0))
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
                    .a11y_hidden(),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(look.px(1.0))
                    .child(
                        row()
                            .w_full()
                            .gap(6.0)
                            .items_center()
                            .child(
                                text(agent.name.as_str())
                                    .font(look.font(12.5, 550.0))
                                    .color(look.ink)
                                    .truncate(),
                            )
                            .child(
                                text(state_label.0)
                                    .font(look.font(11.5, 500.0))
                                    .color(state_label.1)
                                    .shrink_by(0.0),
                            ),
                    )
                    .child(
                        text(rel_path)
                            .font(look.font(11.0, 400.0).mono())
                            .color(look.muted)
                            .truncate(),
                    ),
            )
            .children(open_btn)
            .child(switch);
        if at == 0 {
            item
        } else {
            item.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
        }
    });

    let has_managed = skill.states.values().any(ProjectSkillState::is_managed);
    let remove_all = (has_managed && skill.library.is_some()).then(|| {
        let lib_name = skill.library.clone();
        remove_button(
            "project-skill-remove-all",
            "Remove this library skill from all agents in this project",
            look,
        )
        .on_press(move |state: &mut State, _: &mut Tx| {
            if let Some(name) = &lib_name {
                state.take_project_skill_from_all(name.clone());
            }
        })
    });

    let body = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .padding(18.0)
                .gap(look.px(16.0))
                .children(
                    (!skill.about.is_empty()).then(|| line(&skill.about, look).color(look.ink)),
                )
                .children(skill.from.as_ref().map(|from| {
                    row()
                        .gap(6.0)
                        .items_center()
                        .child(
                            text("Source")
                                .font(look.font(12.0, 500.0))
                                .color(look.muted),
                        )
                        .child(
                            text(from.as_str())
                                .font(look.font(12.0, 500.0).mono())
                                .color(look.ink)
                                .truncate(),
                        )
                }))
                .child(
                    col()
                        .w_full()
                        .gap(look.px(8.0))
                        .child(
                            text("Agents in this project")
                                .font(look.font(12.5, 600.0))
                                .color(look.ink),
                        )
                        .child(
                            col()
                                .w_full()
                                .radius(10.0)
                                .fill(look.page)
                                .border(1.0, look.line)
                                .clip_x()
                                .children(agent_rows),
                        ),
                )
                .children(remove_all.map(|btn| row().w_full().child(btn))),
        );

    let panel = col()
        .key("project-skill-inspector")
        .h_full()
        .min_h(0.0)
        .fill(look.card)
        .child(
            row()
                .w_full()
                .min_h(look.px(52.0))
                .px(18.0)
                .py(look.px(12.0))
                .gap(8.0)
                .items_center()
                .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
                .child(
                    text(skill.name.as_str())
                        .font(look.font(15.0, 620.0))
                        .color(look.ink)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(close),
        )
        .child(body);
    if beside {
        panel
            .w(width)
            .shrink_by(0.0)
            .border_sides([0.0, 0.0, 0.0, 1.0], look.line)
    } else {
        panel.w(0.0).grow(1.0)
    }
}

pub(super) fn add_panel(
    state: &State,
    detail: &ProjectDetail,
    beside: bool,
    width: f32,
    look: &Look,
) -> El {
    let close = icon_button(
        "close-project-add",
        "Close",
        &icons::CLOSE,
        28.0,
        14.0,
        false,
        look,
    )
    .on_press(|state: &mut State, _: &mut Tx| {
        state.project.adding = false;
        state.project.add_picked.clear();
    });

    let capable: Vec<&ProjectAgent> = detail
        .agents
        .iter()
        .filter(|agent| agent.skills_dir.is_some())
        .collect();
    let agent_chips = capable.iter().map(|agent| {
        let on = state.project.add_agents.contains(&agent.key);
        let key = agent.key.clone();
        let pill = row()
            .key(format!("add-target-{}", agent.key.0))
            .label(&agent.name)
            .help(agent.skills_dir.as_deref().map_or_else(
                || agent.name.clone(),
                |dir| format!("{} ({dir})", agent.name),
            ))
            .h(look.px(28.0))
            .px(9.0)
            .gap(6.0)
            .shrink_by(0.0)
            .items_center()
            .radius(7.0)
            .checked(on)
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
                    .font(look.font(12.0, if on { 600.0 } else { 500.0 }))
                    .color(if on { look.accent } else { look.ink })
                    .a11y_hidden(),
            );
        let pill = if on {
            pill.fill(look.tint).border(1.0, look.accent)
        } else {
            pill.fill(look.page)
                .border(1.0, look.edge)
                .hover_fill(look.hover)
        };
        pressable(pill, look, 1.0).role("checkbox").on_press(
            move |state: &mut State, _: &mut Tx| {
                if !state.project.add_agents.remove(&key) {
                    state.project.add_agents.insert(key.clone());
                }
            },
        )
    });

    let search_field = text_input(&state.project.add_query, look.font(12.5, 400.0))
        .single_line()
        .key("search-add-library")
        .label("Filter library skills")
        .placeholder("Filter library skills…", look.muted)
        .color(look.ink)
        .caret_color(look.ink)
        .grow(1.0)
        .min_w(0.0)
        .on_edit(|state: &mut State| &mut state.project.add_query);
    let search_box = field_box(
        row()
            .w_full()
            .h(look.px(32.0))
            .px(10.0)
            .gap(7.0)
            .items_center()
            .child(
                icon(&icons::SEARCH, look.px(14.0))
                    .key("icon")
                    .color(look.muted)
                    .a11y_hidden(),
            )
            .child(search_field),
        look,
    );

    let query = state.project.add_query.text.to_lowercase();
    let library_skills = state
        .overview()
        .map_or(&[][..], |overview| overview.skills.as_slice());
    let rows: Vec<El> = library_skills
        .iter()
        .filter(|skill| {
            query.is_empty()
                || skill.name.as_str().to_lowercase().contains(&query)
                || skill.about.to_lowercase().contains(&query)
        })
        .enumerate()
        .map(|(at, skill)| {
            let already_all = !state.project.add_agents.is_empty()
                && detail
                    .skills
                    .iter()
                    .find(|existing| existing.library.as_ref() == Some(&skill.name))
                    .is_some_and(|existing| {
                        state
                            .project
                            .add_agents
                            .iter()
                            .all(|agent| existing.states.contains_key(agent))
                    });
            let ticked = state.project.add_picked.contains(&skill.name);
            let name = skill.name.clone();
            let row_item = checkbox(
                &format!("pick-library-{}", skill.name),
                skill.name.as_str(),
                ticked,
                !already_all,
                look,
            )
            .w_full()
            .min_h(look.px(42.0))
            .px(12.0)
            .py(look.px(7.0))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(look.px(1.0))
                    .child(
                        text(skill.name.as_str())
                            .font(look.font(12.5, 550.0))
                            .color(if already_all { look.muted } else { look.ink })
                            .truncate(),
                    )
                    .children((!skill.about.is_empty()).then(|| {
                        text(skill.about.as_str())
                            .font(look.font(11.5, 400.0))
                            .color(look.muted)
                            .truncate()
                    })),
            )
            .children(already_all.then(|| {
                text("In project")
                    .font(look.font(11.0, 550.0))
                    .color(look.accent)
                    .shrink_by(0.0)
            }));
            let row_item = if already_all {
                row_item
            } else {
                row_item.on_press(move |state: &mut State, _: &mut Tx| {
                    if !state.project.add_picked.remove(&name) {
                        state.project.add_picked.insert(name.clone());
                    }
                })
            };
            if at == 0 {
                row_item
            } else {
                row_item.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
            }
        })
        .collect();

    let picked_count = state.project.add_picked.len();
    let agents_count = state.project.add_agents.len();
    let can_submit = picked_count > 0 && agents_count > 0 && !state.project.busy;
    let submit_label = if picked_count == 0 {
        "Select skills to add".to_owned()
    } else {
        format!("Add {}", several(picked_count, "skill", "skills"))
    };
    let submit = main_button(
        "confirm-add-project-skills",
        &submit_label,
        can_submit,
        look,
    )
    .h(look.px(32.0));
    let submit = if can_submit {
        submit.on_press(|state: &mut State, _: &mut Tx| state.add_picked_skills_to_project())
    } else {
        submit
    };

    let panel = col()
        .key("project-add-panel")
        .h_full()
        .min_h(0.0)
        .fill(look.card)
        .child(
            row()
                .w_full()
                .min_h(look.px(52.0))
                .px(18.0)
                .py(look.px(12.0))
                .gap(8.0)
                .items_center()
                .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
                .child(
                    text("Add from library")
                        .font(look.font(15.0, 620.0))
                        .color(look.ink)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(close),
        )
        .child(
            col()
                .w_full()
                .px(16.0)
                .pt(14.0)
                .pb(12.0)
                .gap(look.px(10.0))
                .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
                .child(
                    text("Target agents")
                        .font(look.font(12.0, 600.0))
                        .color(look.muted),
                )
                .child(row().w_full().flex_wrap().gap(6.0).children(agent_chips))
                .child(search_box),
        )
        .child(
            col()
                .key("add-library-list")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(col().w_full().children(rows)),
        )
        .child(
            row()
                .w_full()
                .px(16.0)
                .py(look.px(12.0))
                .gap(8.0)
                .items_center()
                .border_sides([1.0, 0.0, 0.0, 0.0], look.line)
                .child(text_button("cancel-project-add", "Cancel", look).on_press(
                    |state: &mut State, _: &mut Tx| {
                        state.project.adding = false;
                        state.project.add_picked.clear();
                    },
                ))
                .child(spacer())
                .child(submit),
        );

    if beside {
        panel
            .w(width)
            .shrink_by(0.0)
            .border_sides([0.0, 0.0, 0.0, 1.0], look.line)
    } else {
        panel.w(0.0).grow(1.0)
    }
}
