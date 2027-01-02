use am_core::agents::{Reading, Scope};
use am_core::prompts::{Disk, Layer, ProjectFile, estimate_tokens};
use am_core::{ProjectAgentPrompts, ProjectDetail};
use rune::{Align, El, ScrollSpec, Tx, auto_grow, col, el, icon, row, spacer, text, text_input};

use crate::add::{SIDES, field_box};
use crate::controls::{icon_button, line, main_button, pressable, side_button, text_button};
use crate::icons;
use crate::outcome::Outcome;
use crate::project::{LayerChoice, PromptDraft, editable_text};
use crate::prompt::diff::{LineKind, Row as DiffRow, unified};
use crate::prompt::{compact_path, format_number, format_size, mono_editor_style};
use crate::sidebar;
use crate::state::State;
use crate::theme::Look;

const LIST_WIDTH: f32 = 320.0;

pub(super) fn view(state: &State, detail: &ProjectDetail, look: &Look) -> El {
    let Some(agent) = state
        .project
        .prompt_agent
        .as_ref()
        .and_then(|key| detail.prompts.iter().find(|one| one.key == *key))
        .or_else(|| detail.prompts.first())
    else {
        return empty_prompts(look);
    };

    let page_width = look.window.0 - look.px(sidebar::WIDTH);
    let side_width = look.px(LIST_WIDTH);
    let beside = page_width - side_width >= look.px(440.0);

    let bar = agent_bar(state, detail, agent, look);
    let content = if beside {
        row()
            .key("project-prompts-split")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(layer_list(state, detail, agent, true, side_width, look))
            .child(layer_workspace(state, detail, agent, look))
    } else {
        col()
            .key("project-prompts-stack")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .child(layer_list(state, detail, agent, false, side_width, look))
            .child(layer_workspace(state, detail, agent, look))
    };

    col()
        .key("project-instructions-tab")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(bar)
        .child(content)
}

fn empty_prompts(look: &Look) -> El {
    col()
        .key("project-prompts-empty")
        .w_full()
        .grow(1.0)
        .center()
        .px(SIDES)
        .child(
            col()
                .w_full()
                .max_w(look.px(420.0))
                .items_center()
                .gap(look.px(10.0))
                .child(
                    el().size(look.px(46.0), look.px(46.0))
                        .radius(12.0)
                        .fill(look.card)
                        .border(1.0, look.line)
                        .center()
                        .child(
                            icon(&icons::PROMPT, look.px(20.0))
                                .color(look.muted)
                                .a11y_hidden(),
                        ),
                )
                .child(
                    text("No project instruction files supported")
                        .font(look.font(15.5, 620.0))
                        .color(look.ink)
                        .align(Align::Center),
                )
                .child(
                    line(
                        "None of your active agents declare project-level instruction files.",
                        look,
                    )
                    .align(Align::Center),
                ),
        )
}

fn agent_bar(
    state: &State,
    detail: &ProjectDetail,
    selected: &ProjectAgentPrompts,
    look: &Look,
) -> El {
    let pills = detail.prompts.iter().map(|agent| {
        let on = agent.key == selected.key;
        let key = agent.key.clone();
        let pill = row()
            .key(format!("prompt-agent-{}", agent.key.0))
            .label(&agent.name)
            .h(look.px(30.0))
            .px(10.0)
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
                    .font(look.font(12.5, if on { 600.0 } else { 500.0 }))
                    .color(if on { look.ink } else { look.muted })
                    .a11y_hidden(),
            );
        let pill = if on {
            pill.fill(look.selected).border(1.0, look.edge)
        } else {
            pill.fill(look.card)
                .border(1.0, look.line)
                .hover_fill(look.hover)
        };
        pressable(pill, look, 1.0)
            .role("radio")
            .on_press(move |state: &mut State, _: &mut Tx| {
                state.select_project_prompt_agent(key.clone());
            })
    });

    let total_tokens = active_tokens(selected);
    row()
        .key("project-prompt-agents")
        .role("radiogroup")
        .label("Agent instruction chain")
        .w_full()
        .shrink_by(0.0)
        .px(SIDES)
        .py(look.px(12.0))
        .gap(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
        .child(
            row()
                .flex_wrap()
                .gap(6.0)
                .grow(1.0)
                .min_w(0.0)
                .children(pills),
        )
        .child(
            text(format!("~{} active tokens", format_number(total_tokens)))
                .key("project-active-tokens")
                .font(look.font(12.0, 500.0))
                .font_features([(*b"tnum", 1)])
                .color(look.muted)
                .shrink_by(0.0),
        )
}

fn layer_list(
    state: &State,
    detail: &ProjectDetail,
    agent: &ProjectAgentPrompts,
    beside: bool,
    width: f32,
    look: &Look,
) -> El {
    let selected = state.project.prompt_layer.as_ref();
    let global_group = agent.layers.global.as_ref().map(|global| {
        let on = selected == Some(&LayerChoice::Global);
        let path_label = compact_path(&global.path, &detail.home);
        let (status, tone) = global_layer_status(global, look);
        let tokens = global.disk.text().map(estimate_tokens);
        let item = layer_row("layer-global", &path_label, status, tone, tokens, on, look).on_press(
            |state: &mut State, _: &mut Tx| {
                state.select_project_prompt_layer(LayerChoice::Global);
            },
        );
        scope_group("Global", vec![item], look)
    });

    let project_files: Vec<El> = agent
        .layers
        .files
        .iter()
        .filter(|file| file.scope == Scope::Project)
        .map(|file| project_file_row(file, selected, look))
        .collect();
    let local_files: Vec<El> = agent
        .layers
        .files
        .iter()
        .filter(|file| file.scope == Scope::Local)
        .map(|file| project_file_row(file, selected, look))
        .collect();

    let inner = col()
        .w_full()
        .padding(16.0)
        .gap(look.px(16.0))
        .children(global_group)
        .children((!project_files.is_empty()).then(|| scope_group("Project", project_files, look)))
        .children(
            (!local_files.is_empty()).then(|| scope_group("Local overrides", local_files, look)),
        );

    if beside {
        col()
            .key("project-layers-list")
            .w(width)
            .shrink_by(0.0)
            .h_full()
            .min_h(0.0)
            .fill(look.card)
            .border_sides([0.0, 1.0, 0.0, 0.0], look.line)
            .scroll(ScrollSpec::default())
            .child(inner)
    } else {
        col()
            .key("project-layers-list")
            .w_full()
            .fill(look.card)
            .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
            .child(inner)
    }
}

fn scope_group(title: &str, rows: Vec<El>, look: &Look) -> El {
    let separated = rows.into_iter().enumerate().map(|(at, item)| {
        if at == 0 {
            item
        } else {
            item.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
        }
    });
    col()
        .w_full()
        .gap(look.px(6.0))
        .child(text(title).font(look.font(12.0, 600.0)).color(look.muted))
        .child(
            col()
                .w_full()
                .radius(8.0)
                .fill(look.page)
                .border(1.0, look.line)
                .clip_x()
                .children(separated),
        )
}

fn project_file_row(file: &ProjectFile, selected: Option<&LayerChoice>, look: &Look) -> El {
    let on = matches!(selected, Some(LayerChoice::File(rel)) if rel == &file.relative_path);
    let (status, tone) = file_layer_status(file, look);
    let tokens = file.layer.disk.text().map(estimate_tokens);
    let rel = file.relative_path.clone();
    layer_row(
        &format!("layer-{}", file.relative_path.replace('/', ":")),
        &file.relative_path,
        status,
        tone,
        tokens,
        on,
        look,
    )
    .on_press(move |state: &mut State, _: &mut Tx| {
        state.select_project_prompt_layer(LayerChoice::File(rel.clone()));
    })
}

fn layer_row(
    key: &str,
    path: &str,
    status: &str,
    tone: rune::Color,
    tokens: Option<usize>,
    on: bool,
    look: &Look,
) -> El {
    let item = col()
        .key(key)
        .label(format!("{path}, {status}"))
        .w_full()
        .px(11.0)
        .py(look.px(9.0))
        .gap(look.px(3.0))
        .focus_selected(on)
        .child(
            text(path)
                .font(look.font(12.0, if on { 600.0 } else { 500.0 }).mono())
                .color(if on { look.ink } else { look.ink.alpha(0.9) })
                .truncate(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    text(status)
                        .font(look.font(11.5, 500.0))
                        .color(tone)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .children(tokens.map(|t| {
                    text(format!("~{}t", format_number(t)))
                        .font(look.font(11.0, 450.0))
                        .font_features([(*b"tnum", 1)])
                        .color(look.muted)
                        .shrink_by(0.0)
                })),
        );
    let item = if on {
        item.fill(look.selected)
    } else {
        item.hover_fill(look.hover).press_fill(look.selected)
    };
    pressable(item, look, -2.0)
}

fn layer_workspace(
    state: &State,
    detail: &ProjectDetail,
    agent: &ProjectAgentPrompts,
    look: &Look,
) -> El {
    match state.project.prompt_layer.as_ref() {
        Some(LayerChoice::Global) => match &agent.layers.global {
            Some(global) => global_layer_view(detail, agent, global, look),
            None => col().grow(1.0),
        },
        Some(LayerChoice::File(rel)) => match agent
            .layers
            .files
            .iter()
            .find(|file| file.relative_path == *rel)
        {
            Some(file) => file_layer_view(state, agent, file, look),
            None => col().grow(1.0),
        },
        None => col().grow(1.0),
    }
}

fn global_layer_view(
    detail: &ProjectDetail,
    agent: &ProjectAgentPrompts,
    global: &Layer,
    look: &Look,
) -> El {
    let path_label = compact_path(&global.path, &detail.home);
    let agent_key = agent.key.clone();
    let open_global = side_button("open-in-global-prompt", "Edit in Global prompt", true, look)
        .h(look.px(30.0))
        .px(11.0)
        .on_press(move |state: &mut State, _: &mut Tx| {
            state.open_global_prompt_for_agent(agent_key.clone());
        });

    let body = match &global.disk {
        Disk::Text { text: content, .. } => col()
            .w_full()
            .px(16.0)
            .py(look.px(14.0))
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.line)
            .child(
                text(content.as_str())
                    .font(mono_editor_style(look))
                    .color(look.ink)
                    .wrap()
                    .selectable(true),
            ),
        Disk::Missing => col()
            .w_full()
            .py(look.px(28.0))
            .px(16.0)
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.line)
            .items_center()
            .gap(look.px(6.0))
            .child(
                text("No global prompt file yet")
                    .font(look.font(13.5, 600.0))
                    .color(look.ink),
            )
            .child(line(
                "Configure a global prompt to share baseline instructions across every project.",
                look,
            )),
        Disk::NotText { .. } => error_box("This file is not plain text.", look),
        Disk::Unreadable(error) => error_box(&error.to_string(), look),
    };

    col()
        .key("project-layer-workspace")
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .px(SIDES)
                .py(look.px(18.0))
                .gap(look.px(14.0))
                .child(
                    row()
                        .w_full()
                        .gap(12.0)
                        .items_center()
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(look.px(2.0))
                                .child(
                                    text(path_label)
                                        .font(look.font(14.0, 620.0).mono())
                                        .color(look.ink)
                                        .truncate(),
                                )
                                .child(line(
                                    &format!("Read by {} before project instructions.", agent.name),
                                    look,
                                )),
                        )
                        .child(open_global),
                )
                .child(body),
        )
}

fn file_layer_view(
    state: &State,
    agent: &ProjectAgentPrompts,
    file: &ProjectFile,
    look: &Look,
) -> El {
    let draft = state
        .project
        .prompt_draft
        .as_ref()
        .filter(|d| d.agent == agent.key && d.relative_path == file.relative_path);
    let file_path = file.layer.path.clone();
    let open_file = matches!(file.layer.disk, Disk::Text { .. }).then(|| {
        icon_button(
            "open-project-prompt-file",
            "Open file",
            &icons::OPEN,
            30.0,
            14.0,
            false,
            look,
        )
        .on_press(move |state: &mut State, tx: &mut Tx| {
            if let Err(error) = tx.open_path(&file_path) {
                state.outcome = Some(Outcome::failed(&error));
            }
        })
    });

    let explanation = match (&file.layer.disk, file.reading, file.conditional) {
        (Disk::Unreadable(error), _, _) => format!("Couldn't read file: {error}"),
        (Disk::NotText { .. }, _, _) => {
            "This file is not plain text and can't be edited here.".into()
        }
        (_, Reading::Shadowed, _) => format!(
            "{} reads another file ahead of this one, so it is currently shadowed.",
            agent.name
        ),
        (_, Reading::Missing, _) => format!(
            "{} would read this file in this project if it existed.",
            agent.name
        ),
        (_, Reading::Read, true) => format!(
            "{} reads this file conditionally based on its front matter.",
            agent.name
        ),
        (_, Reading::Read, false) => format!(
            "Read by {} ({} scope).",
            agent.name,
            if file.scope == Scope::Local {
                "personal override"
            } else {
                "shared project"
            }
        ),
    };

    let body = match (&file.layer.disk, draft) {
        (Disk::Unreadable(error), _) => error_box(&error.to_string(), look),
        (Disk::NotText { .. }, _) => error_box("This file is not plain text.", look),
        (Disk::Missing, None) => {
            let agent_key = agent.key.clone();
            let rel = file.relative_path.clone();
            col()
                .key("project-prompt-create-card")
                .w_full()
                .py(look.px(32.0))
                .px(20.0)
                .radius(10.0)
                .fill(look.card)
                .border(1.0, look.line)
                .items_center()
                .gap(look.px(10.0))
                .child(
                    text(format!("{} doesn't exist yet", file.relative_path))
                        .font(look.font(14.0, 620.0))
                        .color(look.ink),
                )
                .child(line(&explanation, look).align(Align::Center))
                .child(
                    main_button(
                        "create-project-prompt",
                        &format!("Create {}", file.relative_path),
                        true,
                        look,
                    )
                    .mt(look.px(4.0))
                    .on_press(move |state: &mut State, _: &mut Tx| {
                        state.start_creating_project_prompt(agent_key.clone(), rel.clone());
                    }),
                )
        }
        (_, Some(draft)) => editor_body(file, draft, look),
        (Disk::Text { text: content, .. }, None) => col()
            .w_full()
            .px(16.0)
            .py(look.px(14.0))
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.line)
            .child(
                text(content.as_str())
                    .font(mono_editor_style(look))
                    .color(look.ink)
                    .wrap()
                    .selectable(true),
            ),
    };

    let save_controls = draft.map(|d| save_bar(state, file, d, look));

    col()
        .key("project-layer-workspace")
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .px(SIDES)
                .py(look.px(18.0))
                .gap(look.px(14.0))
                .child(
                    row()
                        .w_full()
                        .gap(10.0)
                        .items_center()
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(look.px(2.0))
                                .child(
                                    text(file.relative_path.as_str())
                                        .font(look.font(14.0, 620.0).mono())
                                        .color(look.ink)
                                        .truncate(),
                                )
                                .child(line(&explanation, look)),
                        )
                        .children(open_file)
                        .children(save_controls),
                )
                .child(body),
        )
}

fn save_bar(state: &State, file: &ProjectFile, draft: &PromptDraft, look: &Look) -> El {
    let saving = state.project.saving_prompt;
    let changed_on_disk = file.layer.disk.digest() != draft.seen.as_ref();
    let is_new = file.reading == Reading::Missing;
    let can_save = !saving && (draft.dirty() || (is_new && !draft.edit.text.trim().is_empty()));
    let revert = draft.dirty().then(|| {
        text_button("revert-project-prompt", "Revert", look)
            .h(look.px(30.0))
            .on_press(|state: &mut State, _: &mut Tx| state.reload_project_prompt_draft())
    });
    let save_label = if saving {
        "Saving…"
    } else if changed_on_disk {
        "Save anyway"
    } else if is_new {
        "Create file"
    } else {
        "Save"
    };
    let save = main_button("save-project-prompt", save_label, can_save, look).h(look.px(30.0));
    let save = if can_save {
        save.on_press(move |state: &mut State, _: &mut Tx| {
            state.save_project_prompt(changed_on_disk);
        })
    } else {
        save
    };
    row().gap(6.0).items_center().children(revert).child(save)
}

fn editor_body(file: &ProjectFile, draft: &PromptDraft, look: &Look) -> El {
    let changed_on_disk = file.layer.disk.digest() != draft.seen.as_ref();
    let tokens = estimate_tokens(&draft.edit.text);
    let metrics = format_size(&draft.edit.text, tokens);

    let mode_rail = row()
        .key("project-prompt-mode")
        .role("radiogroup")
        .label("Editor mode")
        .padding(2.0)
        .gap(2.0)
        .items_center()
        .radius(7.0)
        .fill(look.card)
        .border(1.0, look.line)
        .child(mode_pill(
            "project-mode-write",
            "Write",
            !draft.preview,
            false,
            look,
        ))
        .child(mode_pill(
            "project-mode-preview",
            "Preview",
            draft.preview,
            true,
            look,
        ));

    let conflict_notice = changed_on_disk.then(|| {
        let on_disk = file.layer.disk.text().map(editable_text).unwrap_or_default();
        let (rows, _) = unified(&on_disk, &draft.edit.text);
        let diff_rows: Vec<El> = rows
            .into_iter()
            .take(60)
            .map(|entry| {
                let (prefix, line_text, color, bg) = match entry {
                    DiffRow::Line(line) => match line.kind {
                        LineKind::Added => ("+ ", line.text, look.accent, look.tint),
                        LineKind::Removed => {
                            ("- ", line.text, look.danger, look.danger.alpha(0.10))
                        }
                        LineKind::Same => ("  ", line.text, look.muted, look.page.alpha(0.0)),
                    },
                    DiffRow::Skipped(count) => (
                        "… ",
                        format!("{count} unchanged lines"),
                        look.muted,
                        look.page.alpha(0.0),
                    ),
                };
                row()
                    .w_full()
                    .px(10.0)
                    .py(look.px(1.5))
                    .fill(bg)
                    .child(
                        text(format!("{prefix}{line_text}"))
                            .font(look.font(12.0, 400.0).mono())
                            .color(color)
                            .wrap(),
                    )
            })
            .collect();
        col()
            .key("project-prompt-conflict")
            .w_full()
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.warning.alpha(0.55))
            .clip_x()
            .child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(look.px(10.0))
                    .gap(10.0)
                    .items_center()
                    .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
                    .child(
                        icon(&icons::ALERT, look.px(14.0))
                            .key("icon")
                            .color(look.warning)
                            .a11y_hidden(),
                    )
                    .child(
                        line(
                            "This file changed on disk since you started editing. Reload to keep disk changes, or Save anyway to overwrite.",
                            look,
                        )
                        .color(look.ink)
                        .grow(1.0)
                        .min_w(0.0),
                    )
                    .child(
                        side_button("reload-project-prompt", "Reload", true, look)
                            .h(look.px(28.0))
                            .px(10.0)
                            .on_press(|state: &mut State, _: &mut Tx| {
                                state.reload_project_prompt_draft();
                            }),
                    ),
            )
            .child(col().w_full().py(look.px(6.0)).children(diff_rows))
    });

    let surface = if draft.preview {
        let content = if draft.edit.text.trim().is_empty() {
            "Nothing written yet."
        } else {
            draft.edit.text.as_str()
        };
        col()
            .key("project-prompt-preview")
            .w_full()
            .min_h(look.px(240.0))
            .px(16.0)
            .py(look.px(14.0))
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.line)
            .child(
                text(content)
                    .font(mono_editor_style(look))
                    .color(if draft.edit.text.trim().is_empty() {
                        look.muted
                    } else {
                        look.ink
                    })
                    .wrap()
                    .selectable(true),
            )
    } else {
        let field = text_input(&draft.edit, mono_editor_style(look))
            .key("project-prompt-editor")
            .label(&file.relative_path)
            .placeholder(
                "Write project-specific instructions for this repository…",
                look.muted,
            )
            .color(look.ink)
            .caret_color(look.ink)
            .return_inserts_newline(true)
            .w_full()
            .min_h(look.px(240.0))
            .px(16.0)
            .py(look.px(14.0))
            .on_edit_opt(rune::edit_access_opt(|state: &mut State| {
                state.project.prompt_draft.as_mut().map(|d| &mut d.edit)
            }));
        field_box(auto_grow(field, 12, 30), look).radius(10.0)
    };

    col()
        .w_full()
        .gap(look.px(10.0))
        .children(conflict_notice)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(
                    text(metrics)
                        .key("project-prompt-metrics")
                        .font(look.font(12.0, 450.0))
                        .font_features([(*b"tnum", 1)])
                        .color(look.muted),
                )
                .child(spacer())
                .child(mode_rail),
        )
        .child(surface)
}

fn mode_pill(key: &str, words: &str, on: bool, preview: bool, look: &Look) -> El {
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
            if let Some(draft) = &mut state.project.prompt_draft {
                draft.preview = preview;
            }
        })
}

fn error_box(error: &str, look: &Look) -> El {
    col()
        .w_full()
        .px(14.0)
        .py(look.px(12.0))
        .radius(10.0)
        .fill(look.card)
        .border(1.0, look.danger.alpha(0.45))
        .child(line(error, look).color(look.danger).selectable(true))
}

fn global_layer_status(layer: &Layer, look: &Look) -> (&'static str, rune::Color) {
    match &layer.disk {
        Disk::Text { text, .. } if text.trim().is_empty() => ("Empty", look.muted),
        Disk::Text { .. } => ("Read", look.accent),
        Disk::Missing => ("Not created", look.muted),
        Disk::NotText { .. } => ("Not text", look.danger),
        Disk::Unreadable(_) => ("Can't open", look.danger),
    }
}

fn file_layer_status(file: &ProjectFile, look: &Look) -> (&'static str, rune::Color) {
    match (&file.layer.disk, file.reading, file.conditional) {
        (Disk::Unreadable(_), _, _) => ("Can't open", look.danger),
        (Disk::NotText { .. }, _, _) => ("Not text", look.danger),
        (_, Reading::Read, true) => ("Conditional", look.warning),
        (_, Reading::Read, false) => ("Read", look.accent),
        (_, Reading::Shadowed, _) => ("Shadowed", look.muted),
        (_, Reading::Missing, _) => ("Not created", look.muted),
    }
}

fn active_tokens(agent: &ProjectAgentPrompts) -> usize {
    let global = agent
        .layers
        .global
        .as_ref()
        .and_then(|g| g.disk.text())
        .map_or(0, estimate_tokens);
    let project: usize = agent
        .layers
        .files
        .iter()
        .filter(|file| file.reading == Reading::Read && !file.conditional)
        .filter_map(|file| file.layer.disk.text())
        .map(estimate_tokens)
        .sum();
    global + project
}
