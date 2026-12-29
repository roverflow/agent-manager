use am_core::AgentDetail;
use am_core::agents::NoPrompt;
use am_core::prompts::Status as PromptStatus;
use rune::{El, ScrollSpec, Tx, col, icon, row, spacer, text, text_input};

use crate::add::field_box;
use crate::controls::{checkbox, icon_button, main_button, side_button, text_button};
use crate::icons;
use crate::outcome::Outcome;
use crate::prompt::compact_path;
use crate::state::State;
use crate::status::several;
use crate::theme::Look;

pub(super) fn info_panel(detail: &AgentDetail, beside: bool, width: f32, look: &Look) -> El {
    let inner = col()
        .w_full()
        .padding(if beside { 18.0 } else { 0.0 })
        .gap(look.px(16.0))
        .child(prompt_summary_card(detail, look))
        .child(folders_summary_card(detail, look));

    if beside {
        col()
            .key("agent-info-panel")
            .w(width)
            .shrink_by(0.0)
            .h_full()
            .min_h(0.0)
            .fill(look.card)
            .border_sides([0.0, 0.0, 0.0, 1.0], look.line)
            .scroll(ScrollSpec::default())
            .child(inner)
    } else {
        col().key("agent-info-panel").w_full().child(inner)
    }
}

fn prompt_summary_card(detail: &AgentDetail, look: &Look) -> El {
    let (status_text, status_color, path_line, can_open) = match &detail.prompt.file {
        Ok(file) => {
            let path = compact_path(&file.path, &detail.home);
            let (label, color) = if !detail.prompt.enabled {
                match file.status {
                    PromptStatus::External => ("Existing file", look.warning),
                    _ => ("Sync off", look.muted),
                }
            } else {
                match file.status {
                    PromptStatus::Synced => ("Synced", look.accent),
                    PromptStatus::Drifted => ("Edited outside", look.warning),
                    PromptStatus::NotSynced => ("Out of date", look.accent),
                    PromptStatus::External => ("Existing file", look.warning),
                }
            };
            (label, color, Some(path), true)
        }
        Err(reason) => {
            let reason_text = match reason {
                NoPrompt::InSettings => "Managed in app settings",
                NoPrompt::Persona => "Uses agent persona file",
                NoPrompt::Undocumented => "No documented prompt file",
                NoPrompt::Custom => "Custom agent",
            };
            (reason_text, look.muted, None, false)
        }
    };

    let open_key = detail.key.clone();
    let open_btn = can_open.then(|| {
        side_button("agent-open-prompt", "Open in Global prompt", true, look)
            .h(look.px(28.0))
            .px(10.0)
            .on_press(move |state: &mut State, _: &mut Tx| {
                state.open_agent_prompt(open_key.clone());
            })
    });

    col()
        .key("agent-prompt-card")
        .w_full()
        .padding(14.0)
        .gap(look.px(8.0))
        .radius(10.0)
        .fill(look.page)
        .border(1.0, look.line)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    text("Global prompt")
                        .font(look.font(12.5, 620.0))
                        .color(look.ink)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    text(status_text)
                        .font(look.font(12.0, 550.0))
                        .color(status_color)
                        .shrink_by(0.0),
                ),
        )
        .children(path_line.map(|p| {
            text(p)
                .font(look.font(11.5, 400.0).mono())
                .color(look.muted)
                .truncate()
                .selectable(true)
        }))
        .children(open_btn.map(|btn| row().w_full().mt(look.px(2.0)).child(btn)))
}

fn folders_summary_card(detail: &AgentDetail, look: &Look) -> El {
    let mut items = vec![folder_entry(
        "Primary skills",
        &compact_path(&detail.skills_dir, &detail.home),
        Some(detail.skills_dir.clone()),
        "open-primary-dir",
        look,
    )];
    for (at, extra) in detail.also_reads.iter().enumerate() {
        items.push(folder_entry(
            "Also reads",
            &compact_path(extra, &detail.home),
            Some(extra.clone()),
            &format!("open-extra-dir-{at}"),
            look,
        ));
    }
    if let Some(rel) = &detail.project_skills_dir {
        items.push(folder_entry("In projects", rel, None, "", look));
    }

    let separated = items.into_iter().enumerate().map(|(at, item)| {
        if at == 0 {
            item
        } else {
            item.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
        }
    });

    col()
        .key("agent-folders-card")
        .w_full()
        .gap(look.px(8.0))
        .child(text("Folders").font(look.font(12.5, 620.0)).color(look.ink))
        .child(
            col()
                .w_full()
                .radius(10.0)
                .fill(look.page)
                .border(1.0, look.line)
                .clip_x()
                .children(separated),
        )
}

fn folder_entry(
    role: &str,
    path: &str,
    open_path: Option<std::path::PathBuf>,
    key: &str,
    look: &Look,
) -> El {
    let open = open_path.map(|dir| {
        icon_button(key, "Open folder", &icons::OPEN, 24.0, 12.0, false, look).on_press(
            move |state: &mut State, tx: &mut Tx| {
                if let Err(error) = tx.open_path(&dir) {
                    state.outcome = Some(Outcome::failed(&error));
                }
            },
        )
    });
    row()
        .w_full()
        .px(12.0)
        .py(look.px(9.0))
        .gap(8.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(look.px(2.0))
                .child(text(role).font(look.font(11.5, 550.0)).color(look.muted))
                .child(
                    text(path)
                        .font(look.font(11.5, 450.0).mono())
                        .color(look.ink)
                        .truncate()
                        .selectable(true),
                ),
        )
        .children(open)
}

pub(super) fn add_panel(
    state: &State,
    detail: &AgentDetail,
    beside: bool,
    width: f32,
    look: &Look,
) -> El {
    let close = icon_button(
        "close-agent-add",
        "Close",
        &icons::CLOSE,
        28.0,
        14.0,
        false,
        look,
    )
    .on_press(|state: &mut State, _: &mut Tx| {
        state.agent.adding = false;
        state.agent.add_picked.clear();
    });

    let search = field_box(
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
            .child(
                text_input(&state.agent.add_query, look.font(12.5, 400.0))
                    .single_line()
                    .key("search-agent-add")
                    .label("Filter library skills")
                    .placeholder("Filter library skills…", look.muted)
                    .color(look.ink)
                    .caret_color(look.ink)
                    .grow(1.0)
                    .min_w(0.0)
                    .on_edit(|state: &mut State| &mut state.agent.add_query),
            ),
        look,
    );

    let query = state.agent.add_query.text.to_lowercase();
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
            let present = detail
                .skills
                .iter()
                .any(|existing| existing.library.as_ref() == Some(&skill.name));
            let ticked = state.agent.add_picked.contains(&skill.name);
            let name = skill.name.clone();
            let item = checkbox(
                &format!("agent-pick-{}", skill.name),
                skill.name.as_str(),
                ticked,
                !present,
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
                            .color(if present { look.muted } else { look.ink })
                            .truncate(),
                    )
                    .children((!skill.about.is_empty()).then(|| {
                        text(skill.about.as_str())
                            .font(look.font(11.5, 400.0))
                            .color(look.muted)
                            .truncate()
                    })),
            )
            .children(present.then(|| {
                text("Installed")
                    .font(look.font(11.0, 550.0))
                    .color(look.accent)
                    .shrink_by(0.0)
            }));
            let item = if present {
                item
            } else {
                item.on_press(move |state: &mut State, _: &mut Tx| {
                    if !state.agent.add_picked.remove(&name) {
                        state.agent.add_picked.insert(name.clone());
                    }
                })
            };
            if at == 0 {
                item
            } else {
                item.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
            }
        })
        .collect();

    let picked = state.agent.add_picked.len();
    let can_submit = picked > 0 && !state.agent.busy;
    let label = if picked == 0 {
        "Select skills to add".to_owned()
    } else {
        format!("Add {}", several(picked, "skill", "skills"))
    };
    let submit = main_button("confirm-agent-add", &label, can_submit, look).h(look.px(32.0));
    let submit = if can_submit {
        submit.on_press(|state: &mut State, _: &mut Tx| state.add_picked_skills_to_agent())
    } else {
        submit
    };

    let panel = col()
        .key("agent-add-panel")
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
                .py(look.px(12.0))
                .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
                .child(search),
        )
        .child(
            col()
                .key("agent-add-list")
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
                .child(text_button("cancel-agent-add", "Cancel", look).on_press(
                    |state: &mut State, _: &mut Tx| {
                        state.agent.adding = false;
                        state.agent.add_picked.clear();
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
