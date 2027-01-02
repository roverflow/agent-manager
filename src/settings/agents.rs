//! The Agents tab in Settings: enable/disable, reorder, override skills folder, and add custom
//! agents.

use am_core::SettingsOverview;
use am_core::agents::Agent;
use rune::{
    El, FileDialogOptions, TextEdit, Tx, col, edit_access_opt, el, icon, row, text, text_input,
};

use crate::add::field_box;
use crate::controls::{
    icon_button, line, main_button, pressable, side_button, text_button, toggle_switch,
};
use crate::icons;
use crate::prompt::compact_path;
use crate::settings::view::card_rows;
use crate::state::State;
use crate::status::several;
use crate::theme::Look;

pub(super) fn view(state: &State, overview: &SettingsOverview, look: &Look) -> El {
    let query = state.settings.agent_query.text.trim().to_lowercase();
    let matches = |agent: &Agent| {
        query.is_empty()
            || agent.name.to_lowercase().contains(&query)
            || agent.key.0.to_lowercase().contains(&query)
    };
    let installed: Vec<&Agent> = overview
        .agents
        .iter()
        .filter(|agent| agent.installed && matches(agent))
        .collect();
    let uninstalled: Vec<&Agent> = overview
        .agents
        .iter()
        .filter(|agent| !agent.installed && matches(agent))
        .collect();

    let installed_section = if installed.is_empty() {
        col()
            .w_full()
            .px(16.0)
            .py(look.px(20.0))
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.line)
            .child(line(
                if query.is_empty() {
                    "No installed agents found on this computer."
                } else {
                    "No installed agents match that search."
                },
                look,
            ))
    } else {
        let total = installed.len();
        let can_reorder = query.is_empty();
        let rows: Vec<El> = installed
            .iter()
            .enumerate()
            .map(|(at, agent)| agent_row(state, overview, agent, at, total, can_reorder, look))
            .collect();
        card_rows(rows, look).key("installed-agents")
    };

    let uninstalled_section = (!uninstalled.is_empty())
        .then(|| uninstalled_disclosure(state, overview, &uninstalled, !query.is_empty(), look));

    col()
        .key("settings-agents")
        .w_full()
        .max_w(look.px(880.0))
        .gap(look.px(16.0))
        .child(toolbar(state, look))
        .children(
            state
                .settings
                .adding_custom
                .then(|| custom_form(state, look)),
        )
        .child(
            col()
                .w_full()
                .gap(look.px(8.0))
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(8.0)
                        .child(
                            text("On this computer")
                                .font(look.font(13.5, 620.0))
                                .color(look.ink),
                        )
                        .child(
                            text(several(installed.len(), "agent", "agents"))
                                .font(look.font(12.0, 500.0))
                                .font_features([(*b"tnum", 1)])
                                .color(look.muted),
                        ),
                )
                .child(installed_section),
        )
        .children(uninstalled_section)
}

fn toolbar(state: &State, look: &Look) -> El {
    let field = text_input(&state.settings.agent_query, look.font(13.0, 400.0))
        .single_line()
        .key("filter-agents")
        .label("Filter agents")
        .placeholder("Filter agents…", look.muted)
        .color(look.ink)
        .caret_color(look.ink)
        .grow(1.0)
        .min_w(0.0)
        .on_edit(|state: &mut State| &mut state.settings.agent_query);
    let clear = (!state.settings.agent_query.text.is_empty()).then(|| {
        icon_button(
            "clear-agent-filter",
            "Clear",
            &icons::CLOSE,
            22.0,
            12.0,
            false,
            look,
        )
        .on_press(|state: &mut State, _: &mut Tx| state.settings.agent_query = TextEdit::default())
    });
    let search = field_box(
        row()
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
            .children(clear),
        look,
    )
    .w(0.0)
    .grow(1.0);

    let add = side_button("open-custom-agent", "Add custom agent", true, look)
        .h(look.px(34.0))
        .px(12.0)
        .on_press(|state: &mut State, _: &mut Tx| {
            state.settings.adding_custom = !state.settings.adding_custom;
        });

    row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(search)
        .child(add)
}

fn custom_form(state: &State, look: &Look) -> El {
    let name_field = text_input(&state.settings.custom_name, look.font(13.0, 400.0))
        .single_line()
        .key("custom-agent-name")
        .label("Agent name")
        .placeholder("Agent name (e.g. My Agent)", look.muted)
        .color(look.ink)
        .caret_color(look.ink)
        .grow(1.0)
        .min_w(0.0)
        .on_edit(|state: &mut State| &mut state.settings.custom_name);

    let dir_field = text_input(&state.settings.custom_dir, look.font(12.5, 400.0).mono())
        .single_line()
        .key("custom-agent-dir")
        .label("Global skills folder")
        .placeholder("/path/to/agent/skills", look.muted)
        .color(look.ink)
        .caret_color(look.ink)
        .grow(1.0)
        .min_w(0.0)
        .on_edit(|state: &mut State| &mut state.settings.custom_dir);

    let project_field = text_input(
        &state.settings.custom_project_dir,
        look.font(12.5, 400.0).mono(),
    )
    .single_line()
    .key("custom-agent-project-dir")
    .label("Project skills subfolder (optional)")
    .placeholder(
        "Project subfolder, optional (e.g. .myagent/skills)",
        look.muted,
    )
    .color(look.ink)
    .caret_color(look.ink)
    .grow(1.0)
    .min_w(0.0)
    .on_edit(|state: &mut State| &mut state.settings.custom_project_dir);

    let browse = side_button("browse-custom-dir", "Browse", true, look)
        .h(look.px(34.0))
        .px(11.0)
        .on_press(|_: &mut State, tx: &mut Tx| {
            let options = FileDialogOptions {
                title: "Choose global skills folder".into(),
                ..FileDialogOptions::default()
            };
            tx.open_folder(options, |state: &mut State, chosen, _: &mut Tx| {
                if let Ok(Some(folder)) = chosen {
                    state.settings.custom_dir = TextEdit::new(folder.display().to_string());
                }
            });
        });

    let ready = !state.settings.custom_name.text.trim().is_empty()
        && !state.settings.custom_dir.text.trim().is_empty();
    let save = main_button("save-custom-agent", "Add agent", ready, look).h(look.px(30.0));
    let save = if ready {
        save.on_press(|state: &mut State, _: &mut Tx| state.add_custom_agent())
    } else {
        save
    };
    let cancel = text_button("cancel-custom-agent", "Cancel", look)
        .h(look.px(30.0))
        .on_press(|state: &mut State, _: &mut Tx| state.settings.adding_custom = false);

    let input_row = |field: El| {
        field_box(
            row()
                .w_full()
                .h(look.px(34.0))
                .px(10.0)
                .items_center()
                .child(field),
            look,
        )
        .fill(look.page)
    };

    col()
        .key("custom-agent-form")
        .w_full()
        .px(16.0)
        .py(look.px(14.0))
        .gap(look.px(10.0))
        .radius(10.0)
        .fill(look.card)
        .border(1.0, look.line)
        .child(
            text("New custom agent")
                .font(look.font(13.5, 620.0))
                .color(look.ink),
        )
        .child(input_row(name_field))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(input_row(dir_field).w(0.0).grow(1.0))
                .child(browse),
        )
        .child(input_row(project_field))
        .child(row().gap(8.0).items_center().child(save).child(cancel))
}

fn agent_row(
    state: &State,
    overview: &SettingsOverview,
    agent: &Agent,
    at: usize,
    total: usize,
    can_reorder: bool,
    look: &Look,
) -> El {
    let overridden = overview
        .settings
        .agents
        .skills_dirs
        .contains_key(&agent.key);
    let path = compact_path(&agent.skills_dir, &overview.home);
    let editing = state
        .settings
        .editing_path
        .as_ref()
        .is_some_and(|(key, _)| *key == agent.key);

    let edit_key = agent.key.clone();
    let edit_btn = text_button(&format!("edit-path-{}", agent.key.0), "Path", look)
        .h(look.px(26.0))
        .px(8.0)
        .on_press(move |state: &mut State, _: &mut Tx| {
            if state
                .settings
                .editing_path
                .as_ref()
                .is_some_and(|(key, _)| *key == edit_key)
            {
                state.settings.editing_path = None;
            } else {
                state.start_editing_agent_path(edit_key.clone());
            }
        });
    let edit_btn = if editing {
        edit_btn.fill(look.selected)
    } else {
        edit_btn
    };

    let remove_custom = agent.custom.then(|| {
        let key = agent.key.clone();
        let name = agent.name.clone();
        icon_button(
            &format!("remove-agent-{}", agent.key.0),
            &format!("Remove {}", agent.name),
            &icons::TRASH,
            26.0,
            13.0,
            false,
            look,
        )
        .on_press(move |state: &mut State, _: &mut Tx| {
            state.remove_custom_agent(key.clone(), name.clone());
        })
    });

    let reorder = can_reorder.then(|| {
        let up_key = agent.key.clone();
        let down_key = agent.key.clone();
        let up = if at > 0 {
            icon_button(
                &format!("agent-up-{}", agent.key.0),
                &format!("Move {} up", agent.name),
                &icons::ARROW_UP,
                26.0,
                13.0,
                false,
                look,
            )
            .on_press(move |state: &mut State, _: &mut Tx| {
                state.move_agent_in_order(up_key.clone(), true);
            })
        } else {
            el().size(look.px(26.0), look.px(26.0)).shrink_by(0.0)
        };
        let down = if at + 1 < total {
            icon_button(
                &format!("agent-down-{}", agent.key.0),
                &format!("Move {} down", agent.name),
                &icons::ARROW_DOWN,
                26.0,
                13.0,
                false,
                look,
            )
            .on_press(move |state: &mut State, _: &mut Tx| {
                state.move_agent_in_order(down_key.clone(), false);
            })
        } else {
            el().size(look.px(26.0), look.px(26.0)).shrink_by(0.0)
        };
        row().gap(2.0).items_center().child(up).child(down)
    });

    let toggle_key = agent.key.clone();
    let switch = toggle_switch(
        &format!("agent-toggle-{}", agent.key.0),
        &format!(
            "{} {}",
            if agent.enabled { "Disable" } else { "Enable" },
            agent.name
        ),
        agent.enabled,
        true,
        look,
    )
    .on_press(move |state: &mut State, _: &mut Tx| {
        state.toggle_agent_managed(toggle_key.clone());
    });

    let top = row()
        .w_full()
        .min_h(look.px(52.0))
        .px(14.0)
        .py(look.px(9.0))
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
                .opacity(if agent.enabled { 1.0 } else { 0.55 })
                .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(look.px(2.0))
                .child(
                    row()
                        .gap(6.0)
                        .items_center()
                        .child(
                            text(agent.name.as_str())
                                .font(look.font(13.0, if agent.enabled { 550.0 } else { 450.0 }))
                                .color(if agent.enabled { look.ink } else { look.muted })
                                .truncate(),
                        )
                        .children(agent.custom.then(|| badge("Custom", look)))
                        .children(overridden.then(|| badge("Custom path", look))),
                )
                .child(
                    text(path)
                        .font(look.font(11.5, 400.0).mono())
                        .color(look.muted)
                        .truncate(),
                ),
        )
        .children(remove_custom)
        .child(edit_btn)
        .children(reorder)
        .child(switch);

    let editor = editing
        .then(|| path_editor(state, agent, overridden, look))
        .flatten();

    col()
        .key(format!("settings-agent-{}", agent.key.0))
        .w_full()
        .child(top)
        .children(editor)
}

fn path_editor(state: &State, agent: &Agent, overridden: bool, look: &Look) -> Option<El> {
    let (_, edit) = state.settings.editing_path.as_ref()?;
    let field = text_input(edit, look.font(12.5, 400.0).mono())
        .single_line()
        .key(format!("path-input-{}", agent.key.0))
        .label(format!("Skills folder for {}", agent.name))
        .color(look.ink)
        .caret_color(look.ink)
        .grow(1.0)
        .min_w(0.0)
        .on_edit_opt(edit_access_opt(|state: &mut State| {
            state.settings.editing_path.as_mut().map(|(_, edit)| edit)
        }))
        .on_submit(|state: &mut State, _: &mut Tx| state.save_agent_skills_dir());
    let input = field_box(
        row()
            .w_full()
            .h(look.px(32.0))
            .px(10.0)
            .items_center()
            .child(field),
        look,
    )
    .w(0.0)
    .grow(1.0)
    .fill(look.card);

    let browse = side_button("browse-agent-path", "Browse", true, look)
        .h(look.px(32.0))
        .px(10.0)
        .on_press(|_: &mut State, tx: &mut Tx| {
            let options = FileDialogOptions {
                title: "Choose skills folder".into(),
                ..FileDialogOptions::default()
            };
            tx.open_folder(options, |state: &mut State, chosen, _: &mut Tx| {
                if let Ok(Some(folder)) = chosen
                    && let Some((_, edit)) = &mut state.settings.editing_path
                {
                    *edit = TextEdit::new(folder.display().to_string());
                }
            });
        });

    let save = main_button("save-agent-path", "Save", true, look)
        .h(look.px(32.0))
        .px(11.0)
        .on_press(|state: &mut State, _: &mut Tx| state.save_agent_skills_dir());

    let reset = overridden.then(|| {
        let key = agent.key.clone();
        text_button("reset-agent-path", "Reset", look)
            .h(look.px(32.0))
            .on_press(move |state: &mut State, _: &mut Tx| {
                state.reset_agent_skills_dir(key.clone());
            })
    });

    Some(
        row()
            .key(format!("path-editor-{}", agent.key.0))
            .w_full()
            .px(14.0)
            .py(look.px(10.0))
            .gap(8.0)
            .items_center()
            .fill(look.page)
            .border_sides([1.0, 0.0, 0.0, 0.0], look.line)
            .child(input)
            .child(browse)
            .child(save)
            .children(reset),
    )
}

fn uninstalled_disclosure(
    state: &State,
    overview: &SettingsOverview,
    agents: &[&Agent],
    force_open: bool,
    look: &Look,
) -> El {
    let open = force_open || state.settings.show_uninstalled;
    let quarter = std::f32::consts::FRAC_PI_2;
    let label = format!("Not installed ({})", agents.len());
    let trigger = row()
        .key("toggle-uninstalled-agents")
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
                .font(look.font(12.5, 550.0))
                .color(look.muted)
                .a11y_hidden(),
        );
    let trigger = pressable(trigger, look, 1.0).on_press(|state: &mut State, _: &mut Tx| {
        state.settings.show_uninstalled = !state.settings.show_uninstalled;
    });

    let body = open.then(|| {
        let rows: Vec<El> = agents
            .iter()
            .enumerate()
            .map(|(at, agent)| agent_row(state, overview, agent, at, agents.len(), false, look))
            .collect();
        card_rows(rows, look).key("uninstalled-agents")
    });

    col()
        .w_full()
        .gap(look.px(8.0))
        .child(trigger)
        .children(body)
}

fn badge(words: &str, look: &Look) -> El {
    el().h(look.px(17.0))
        .px(5.5)
        .center()
        .radius(4.0)
        .fill(look.selected)
        .child(text(words).font(look.font(10.5, 600.0)).color(look.muted))
}
