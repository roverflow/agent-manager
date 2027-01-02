use am_core::PromptOverview;
use am_core::prompts::{Block, Status, Take, estimate_tokens};
use rune::{
    Align, El, ScrollSpec, TextStyle, Tx, auto_grow, col, edit_access_opt, el, icon, row, spacer,
    text, text_input,
};

use crate::add::{SIDES, field_box};
use crate::controls::{
    heading, icon_button, line, main_button, pressable, side_button, toggle_switch,
};
use crate::icons;
use crate::prompt::{
    AgentTab, EditorMode, PromptLoad, behind_agents, compact_path, format_number, inspector, panel,
    render_global,
};
use crate::sidebar;
use crate::state::State;
use crate::status::several;
use crate::theme::Look;

pub(crate) fn view(state: &State, look: &Look) -> El {
    let page = row()
        .key("prompt-page")
        .role("main")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .fill(look.page);
    let overview = match &state.prompt.load {
        PromptLoad::Loading => return page.child(loading(look)),
        PromptLoad::Failed(error) => return page.child(failed(error, look)),
        PromptLoad::Ready(overview) => overview,
    };
    let open = state.prompt.open_agent.as_ref().and_then(|key| {
        overview
            .agents
            .iter()
            .find(|agent| agent.key == *key && agent.file.is_ok())
    });
    let page_width = look.window.0 - look.px(sidebar::WIDTH);
    let side_width = panel_width(page_width, open.is_some(), look);
    let beside = page_width - side_width >= look.px(460.0);

    if let Some(agent) = open
        && !beside
    {
        return page.child(
            col()
                .w(0.0)
                .grow(1.0)
                .h_full()
                .min_h(0.0)
                .child(inspector::view(
                    state, overview, agent, false, side_width, look,
                ))
                .children(state.outcome.as_ref().map(|one| one.bar(false, look))),
        );
    }

    let workspace = workspace(state, overview, beside, look);
    let main_col = col()
        .key("prompt-workspace")
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(workspace)
        .children(state.outcome.as_ref().map(|one| one.bar(false, look)));

    if !beside {
        return page.child(main_col);
    }

    let right = match open {
        Some(agent) => inspector::view(state, overview, agent, true, side_width, look),
        None => panel::view(state, overview, side_width, look),
    };
    page.child(main_col).child(right)
}

fn panel_width(page_width: f32, inspecting: bool, look: &Look) -> f32 {
    if inspecting {
        (page_width * 0.36).clamp(look.px(380.0), look.px(520.0))
    } else {
        (page_width * 0.30).clamp(look.px(340.0), look.px(410.0))
    }
}

fn loading(look: &Look) -> El {
    col()
        .key("prompt-loading")
        .w_full()
        .grow(1.0)
        .pt(26.0)
        .px(SIDES)
        .gap(look.px(12.0))
        .child(heading("Global prompt", look))
        .child(line("Reading your prompt and agent files…", look))
}

fn failed(error: &str, look: &Look) -> El {
    col()
        .key("prompt-failed")
        .w_full()
        .grow(1.0)
        .pt(26.0)
        .px(SIDES)
        .gap(look.px(8.0))
        .items_start()
        .child(heading("Can't open global prompt", look))
        .child(line(error, look).color(look.danger).selectable(true))
        .child(
            main_button("retry-prompt", "Try again", true, look)
                .mt(look.px(6.0))
                .on_press(|state: &mut State, _: &mut Tx| state.load_prompt(false)),
        )
}

fn workspace(state: &State, overview: &PromptOverview, beside: bool, look: &Look) -> El {
    let existing = state
        .prompt
        .draft
        .base
        .trim()
        .is_empty()
        .then(|| existing_files(state, overview, look))
        .flatten();
    let inline_panel = (!beside).then(|| panel::inline(state, overview, look));
    let scroll = col()
        .key("prompt-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .pt(look.px(18.0))
                .pb(28.0)
                .px(SIDES)
                .gap(look.px(24.0))
                .children(existing)
                .child(base_section(state, look))
                .child(blocks_section(state, look))
                .children(inline_panel),
        );
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(header(state, overview, look))
        .child(scroll)
}

fn header(state: &State, overview: &PromptOverview, look: &Look) -> El {
    let behind = behind_agents(overview, &state.prompt.draft);
    let enabled_count = overview
        .agents
        .iter()
        .filter(|agent| agent.enabled && agent.file.is_ok())
        .count();
    let drifted_count = overview
        .agents
        .iter()
        .filter(|agent| {
            agent
                .file
                .as_ref()
                .is_ok_and(|file| file.status == Status::Drifted)
        })
        .count();
    let dirty = state.prompt.dirty();
    let saving = state.prompt.saving;
    let syncing = state.prompt.syncing;

    let save_indicator = if saving {
        text("Saving…")
            .key("save-status")
            .font(look.font(12.0, 500.0))
            .color(look.muted)
    } else if dirty {
        side_button("save-prompt", "Save", true, look)
            .h(look.px(30.0))
            .px(11.0)
            .on_press(|state: &mut State, _: &mut Tx| state.save_prompt())
    } else {
        text("Saved")
            .key("save-status")
            .font(look.font(12.0, 500.0))
            .color(look.muted)
    };

    let (sync_label, sync_tip) = if syncing {
        ("Syncing…".to_owned(), None)
    } else if !behind.is_empty() {
        (
            format!("Sync {}", several(behind.len(), "agent", "agents")),
            None,
        )
    } else if enabled_count == 0 {
        (
            "Sync".to_owned(),
            Some("Turn on an agent to sync your prompt"),
        )
    } else if drifted_count > 0 {
        (
            "Sync".to_owned(),
            Some("Review edited files before syncing them"),
        )
    } else {
        ("All synced".to_owned(), None)
    };
    let can_sync = !behind.is_empty() && !syncing;
    let sync_btn = main_button("sync-all", &sync_label, can_sync, look).h(look.px(32.0));
    let sync_btn = match sync_tip {
        Some(tip) => sync_btn.help(tip),
        None => sync_btn,
    };
    let sync_btn = if can_sync {
        sync_btn.on_press(|state: &mut State, _: &mut Tx| state.sync_all_behind_prompts())
    } else {
        sync_btn
    };

    row()
        .key("prompt-header")
        .w_full()
        .shrink_by(0.0)
        .pt(24.0)
        .pb(16.0)
        .px(SIDES)
        .gap(12.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(look.px(2.0))
                .child(heading("Global prompt", look))
                .child(line(
                    "Shared instructions synced to each agent's file.",
                    look,
                )),
        )
        .child(save_indicator)
        .child(sync_btn)
}

fn existing_files(state: &State, overview: &PromptOverview, look: &Look) -> Option<El> {
    let found: Vec<_> = overview
        .agents
        .iter()
        .filter(|agent| {
            agent.active
                && agent
                    .file
                    .as_ref()
                    .is_ok_and(|file| file.status == Status::External && file.disk.text().is_some())
        })
        .collect();
    if found.is_empty() {
        return None;
    }
    let title = if found.len() == 1 {
        "Start from an existing file"
    } else {
        "Start from existing files"
    };
    let rows = found.into_iter().enumerate().map(|(at, agent)| {
        let file = agent.file.as_ref().ok();
        let path = file
            .map(|f| compact_path(&f.path, &overview.home))
            .unwrap_or_default();
        let tokens = file
            .and_then(|f| f.disk.text())
            .map(estimate_tokens)
            .unwrap_or(0);
        let digest = file.and_then(|f| f.disk.digest()).cloned();
        let review_key = agent.key.clone();
        let import_key = agent.key.clone();
        let review = side_button(
            &format!("review-existing-{}", agent.key.0),
            "Review",
            true,
            look,
        )
        .h(look.px(28.0))
        .px(10.0)
        .on_press(move |state: &mut State, _: &mut Tx| {
            state.inspect_prompt_agent(review_key.clone(), AgentTab::Changes);
        });
        let import = side_button(
            &format!("import-existing-{}", agent.key.0),
            "Import",
            digest.is_some() && !state.prompt.syncing,
            look,
        )
        .h(look.px(28.0))
        .px(10.0);
        let import = match digest {
            Some(seen) if !state.prompt.syncing => {
                import.on_press(move |state: &mut State, _: &mut Tx| {
                    state.take_prompt_from(import_key.clone(), Take::Global, seen.clone());
                })
            }
            _ => import,
        };
        let item = row()
            .w_full()
            .min_h(look.px(44.0))
            .px(14.0)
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
                        text(agent.name.as_str())
                            .font(look.font(13.0, 550.0))
                            .color(look.ink)
                            .truncate(),
                    )
                    .child(
                        text(path)
                            .font(look.font(11.5, 400.0).mono())
                            .color(look.muted)
                            .truncate(),
                    ),
            )
            .child(
                text(format!("~{} tokens", format_number(tokens)))
                    .font(look.font(12.0, 450.0))
                    .font_features([(*b"tnum", 1)])
                    .color(look.muted)
                    .shrink_by(0.0),
            )
            .child(review)
            .child(import);
        if at == 0 {
            item
        } else {
            item.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
        }
    });
    Some(
        col()
            .key("existing-files")
            .w_full()
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.line)
            .clip_x()
            .child(
                col()
                    .w_full()
                    .px(14.0)
                    .pt(12.0)
                    .pb(10.0)
                    .gap(look.px(2.0))
                    .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
                    .child(
                        text(title)
                            .font(look.font(13.0, 600.0))
                            .color(look.ink),
                    )
                    .child(line(
                        "These agents already have instructions on this computer. Import one to start your global prompt.",
                        look,
                    )),
            )
            .children(rows),
    )
}

fn base_section(state: &State, look: &Look) -> El {
    let mode = state.prompt.editor_mode;
    let base_tokens = estimate_tokens(&state.prompt.draft.base);
    let rendered = render_global(&state.prompt.draft);
    let metrics = if mode == EditorMode::Write {
        format_size(&state.prompt.draft.base, base_tokens)
    } else {
        format_size(&rendered, estimate_tokens(&rendered))
    };

    let tabs = row()
        .key("editor-mode")
        .role("radiogroup")
        .label("Editor view")
        .padding(2.0)
        .gap(2.0)
        .items_center()
        .radius(7.0)
        .fill(look.card)
        .border(1.0, look.line)
        .child(mode_pill(
            "mode-write",
            "Write",
            mode == EditorMode::Write,
            EditorMode::Write,
            look,
        ))
        .child(mode_pill(
            "mode-preview",
            "Preview",
            mode == EditorMode::Preview,
            EditorMode::Preview,
            look,
        ));

    let body = match mode {
        EditorMode::Write => {
            let field = text_input(&state.prompt.base_edit, mono_editor_style(look))
                .key("base-editor")
                .label("Base instructions")
                .placeholder(
                    "Write instructions every agent should follow — coding conventions, tone, verification rules…",
                    look.muted,
                )
                .color(look.ink)
                .caret_color(look.ink)
                .return_inserts_newline(true)
                .w_full()
                .min_h(look.px(220.0))
                .px(16.0)
                .py(look.px(14.0))
                .on_edit(|state: &mut State| &mut state.prompt.base_edit)
                .on_input_change(|state: &mut State, _: &mut Tx| {
                    state.prompt.sync_base_from_edit();
                })
                .on_focus_lost(|state: &mut State, _: &mut Tx| {
                    state.save_prompt();
                });
            field_box(auto_grow(field, 10, 26), look).radius(10.0)
        }
        EditorMode::Preview => preview_box("base-preview", &rendered, look),
    };

    col()
        .key("base-section")
        .w_full()
        .gap(look.px(10.0))
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(
                    text("Base instructions")
                        .font(look.font(14.0, 620.0))
                        .color(look.ink),
                )
                .child(spacer())
                .child(
                    text(metrics)
                        .key("base-metrics")
                        .font(look.font(12.0, 450.0))
                        .font_features([(*b"tnum", 1)])
                        .color(look.muted),
                )
                .child(tabs),
        )
        .child(body)
}

fn mode_pill(key: &str, words: &str, on: bool, target: EditorMode, look: &Look) -> El {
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
        .on_press(move |state: &mut State, _: &mut Tx| state.prompt.editor_mode = target)
}

fn blocks_section(state: &State, look: &Look) -> El {
    let blocks = &state.prompt.draft.blocks;
    let enabled_count = blocks.iter().filter(|b| b.enabled).count();
    let summary = if blocks.is_empty() {
        String::new()
    } else {
        format!("{enabled_count} of {} active", blocks.len())
    };
    let add = side_button("add-block", "New block", true, look)
        .h(look.px(28.0))
        .px(11.0)
        .on_press(|state: &mut State, _: &mut Tx| state.add_prompt_block());

    let content = if blocks.is_empty() {
        col()
            .key("blocks-empty")
            .w_full()
            .py(look.px(24.0))
            .px(16.0)
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.line)
            .items_center()
            .gap(look.px(4.0))
            .child(
                text("No reusable blocks yet")
                    .font(look.font(13.0, 550.0))
                    .color(look.ink),
            )
            .child(
                line(
                    "Break recurring rules like testing or git hygiene into blocks you can toggle on and off.",
                    look,
                )
                .align(Align::Center),
            )
    } else {
        let count = blocks.len();
        let rows = blocks
            .iter()
            .enumerate()
            .map(|(at, block)| block_row(state, block, at, count, look));
        col()
            .key("blocks-list")
            .w_full()
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.line)
            .clip_x()
            .children(rows)
    };

    col()
        .key("blocks-section")
        .w_full()
        .gap(look.px(10.0))
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(
                    text("Reusable blocks")
                        .font(look.font(14.0, 620.0))
                        .color(look.ink),
                )
                .children((!summary.is_empty()).then(|| {
                    text(summary)
                        .font(look.font(12.0, 500.0))
                        .font_features([(*b"tnum", 1)])
                        .color(look.muted)
                }))
                .child(spacer())
                .child(add),
        )
        .child(content)
}

fn block_row(state: &State, block: &Block, at: usize, total: usize, look: &Look) -> El {
    let open = state.prompt.open_block.as_deref() == Some(block.id.as_str());
    let name = if block.name.trim().is_empty() {
        "Untitled block"
    } else {
        block.name.as_str()
    };
    let tokens = estimate_tokens(&block.content);
    let quarter = std::f32::consts::FRAC_PI_2;
    let expand_id = block.id.clone();
    let toggle_id = block.id.clone();
    let up_id = block.id.clone();
    let down_id = block.id.clone();
    let del_id = block.id.clone();

    let header_trigger = row()
        .key(format!("block-open-{}", block.id))
        .label(format!(
            "{name}, {}",
            if open { "collapse" } else { "edit" }
        ))
        .expanded(open)
        .grow(1.0)
        .min_w(0.0)
        .h(look.px(42.0))
        .pl(12.0)
        .pr(8.0)
        .gap(8.0)
        .items_center()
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
            text(name)
                .key("label")
                .font(look.font(13.0, if block.enabled { 550.0 } else { 450.0 }))
                .color(if block.enabled { look.ink } else { look.muted })
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        )
        .child(
            text(format!("~{}t", format_number(tokens)))
                .key("status")
                .font(look.font(12.0, 450.0))
                .font_features([(*b"tnum", 1)])
                .color(look.muted)
                .shrink_by(0.0)
                .a11y_hidden(),
        );
    let header_trigger =
        pressable(header_trigger, look, -2.0).on_press(move |state: &mut State, _: &mut Tx| {
            if state.prompt.open_block.as_deref() == Some(expand_id.as_str()) {
                state.prompt.open_block = None;
            } else {
                state.prompt.open_block = Some(expand_id.clone());
            }
        });

    let switch = toggle_switch(
        &format!("block-toggle-{}", block.id),
        &format!(
            "{} {name}",
            if block.enabled { "Turn off" } else { "Turn on" }
        ),
        block.enabled,
        true,
        look,
    )
    .on_press(move |state: &mut State, _: &mut Tx| {
        state.toggle_prompt_block(&toggle_id);
    });

    let move_up = if at > 0 {
        icon_button(
            &format!("block-up-{}", block.id),
            &format!("Move {name} up"),
            &icons::ARROW_UP,
            26.0,
            13.0,
            false,
            look,
        )
        .on_press(move |state: &mut State, _: &mut Tx| {
            state.move_prompt_block(&up_id, true);
        })
    } else {
        el().size(look.px(26.0), look.px(26.0)).shrink_by(0.0)
    };
    let move_down = if at + 1 < total {
        icon_button(
            &format!("block-down-{}", block.id),
            &format!("Move {name} down"),
            &icons::ARROW_DOWN,
            26.0,
            13.0,
            false,
            look,
        )
        .on_press(move |state: &mut State, _: &mut Tx| {
            state.move_prompt_block(&down_id, false);
        })
    } else {
        el().size(look.px(26.0), look.px(26.0)).shrink_by(0.0)
    };
    let remove = icon_button(
        &format!("block-delete-{}", block.id),
        &format!("Remove {name}"),
        &icons::TRASH,
        26.0,
        13.0,
        false,
        look,
    )
    .on_press(move |state: &mut State, _: &mut Tx| {
        state.remove_prompt_block(&del_id);
    });

    let top = row()
        .w_full()
        .h(look.px(42.0))
        .pr(10.0)
        .gap(4.0)
        .items_center()
        .child(header_trigger)
        .child(switch)
        .child(move_up)
        .child(move_down)
        .child(remove);

    let editor = open.then(|| block_editor(state, &block.id, look)).flatten();

    let item = col()
        .key(format!("block-{}", block.id))
        .w_full()
        .child(top)
        .children(editor);
    if at == 0 {
        item
    } else {
        item.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
    }
}

fn block_editor(state: &State, id: &str, look: &Look) -> Option<El> {
    let edit = state.prompt.block_edits.get(id)?;
    let name_id = id.to_owned();
    let name_sync = id.to_owned();
    let body_id = id.to_owned();
    let body_sync = id.to_owned();

    let name_field = text_input(&edit.name, look.font(13.0, 500.0))
        .single_line()
        .key(format!("block-name-{id}"))
        .label("Block title")
        .placeholder("Block title (e.g. Testing rules)", look.muted)
        .color(look.ink)
        .caret_color(look.ink)
        .grow(1.0)
        .min_w(0.0)
        .on_edit_opt(edit_access_opt(move |state: &mut State| {
            state
                .prompt
                .block_edits
                .get_mut(&name_id)
                .map(|entry| &mut entry.name)
        }))
        .on_input_change(move |state: &mut State, _: &mut Tx| {
            state.prompt.sync_block_from_edit(&name_sync);
        })
        .on_focus_lost(|state: &mut State, _: &mut Tx| {
            state.save_prompt();
        });
    let name_box = row()
        .w_full()
        .h(look.px(34.0))
        .px(11.0)
        .items_center()
        .child(name_field);

    let content_field = text_input(&edit.content, mono_editor_style(look))
        .key(format!("block-content-{id}"))
        .label("Block instructions")
        .placeholder("Write instructions for this block…", look.muted)
        .color(look.ink)
        .caret_color(look.ink)
        .return_inserts_newline(true)
        .w_full()
        .min_h(look.px(120.0))
        .px(12.0)
        .py(look.px(10.0))
        .on_edit_opt(edit_access_opt(move |state: &mut State| {
            state
                .prompt
                .block_edits
                .get_mut(&body_id)
                .map(|entry| &mut entry.content)
        }))
        .on_input_change(move |state: &mut State, _: &mut Tx| {
            state.prompt.sync_block_from_edit(&body_sync);
        })
        .on_focus_lost(|state: &mut State, _: &mut Tx| {
            state.save_prompt();
        });

    Some(
        col()
            .key(format!("block-editor-{id}"))
            .w_full()
            .px(14.0)
            .py(look.px(12.0))
            .gap(look.px(10.0))
            .fill(look.page)
            .border_sides([1.0, 0.0, 0.0, 0.0], look.line)
            .child(field_box(name_box, look))
            .child(field_box(auto_grow(content_field, 5, 16), look)),
    )
}

pub(super) fn preview_box(key: &str, content: &str, look: &Look) -> El {
    let inner = if content.is_empty() {
        col().w_full().min_h(look.px(160.0)).center().child(line(
            "Nothing to preview yet. Write a base prompt or turn on a block.",
            look,
        ))
    } else {
        col().w_full().child(
            text(content)
                .font(mono_editor_style(look))
                .color(look.ink)
                .wrap()
                .selectable(true),
        )
    };
    col()
        .key(key)
        .w_full()
        .min_h(look.px(220.0))
        .px(16.0)
        .py(look.px(14.0))
        .radius(10.0)
        .fill(look.card)
        .border(1.0, look.line)
        .child(inner)
}

pub(crate) fn mono_editor_style(look: &Look) -> TextStyle {
    TextStyle {
        line_height: look.px(20.5),
        ..look.font(13.0, 400.0).mono()
    }
}

pub(crate) fn format_size(text: &str, tokens: usize) -> String {
    if text.trim().is_empty() {
        return "Empty".into();
    }
    let lines = text.strip_suffix('\n').unwrap_or(text).split('\n').count();
    format!(
        "~{} tokens, {}",
        format_number(tokens),
        several(lines, "line", "lines")
    )
}
