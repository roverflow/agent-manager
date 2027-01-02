use am_core::agents::AgentKey;
use am_core::prompts::{Mode, render};
use rune::{Key, KeyEvent, Mods};

use crate::prompt::{
    AgentTab, EditorMode, PromptLoad, behind_agents, compact_path, format_number, is_up_to_date,
};
use crate::tests::Window;

#[test]
fn base_editor_switches_between_write_and_preview() {
    let mut window = Window::open("prompt-everyday", (1100.0, 720.0), 1.0);
    assert_eq!(window.rt.state.prompt.editor_mode, EditorMode::Write);
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("base-editor"))
    );

    window.click("mode-preview");
    assert_eq!(window.rt.state.prompt.editor_mode, EditorMode::Preview);
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("base-preview"))
    );
}

#[test]
fn blocks_can_be_added_toggled_reordered_removed_and_undone() {
    let mut window = Window::open("prompt-everyday", (1100.0, 720.0), 1.0);
    let before = window.rt.state.prompt.draft.blocks.len();
    assert_eq!(before, 3);

    let was_enabled = window.rt.state.prompt.draft.blocks[0].enabled;
    window.click("block-toggle-coding-standards");
    assert_eq!(window.rt.state.prompt.draft.blocks[0].enabled, !was_enabled);

    window.click("block-down-coding-standards");
    assert_eq!(
        window.rt.state.prompt.draft.blocks[1].id,
        "coding-standards"
    );

    window.click("add-block");
    assert_eq!(window.rt.state.prompt.draft.blocks.len(), before + 1);
    let added_id = window
        .rt
        .state
        .prompt
        .draft
        .blocks
        .last()
        .unwrap()
        .id
        .clone();
    assert_eq!(
        window.rt.state.prompt.open_block.as_deref(),
        Some(added_id.as_str())
    );

    window.click(&format!("block-delete-{added_id}"));
    assert_eq!(window.rt.state.prompt.draft.blocks.len(), before);
    assert!(window.rt.state.outcome.is_some());

    window.click("undo");
    assert_eq!(window.rt.state.prompt.draft.blocks.len(), before + 1);
    assert_eq!(
        window.rt.state.prompt.draft.blocks.last().unwrap().id,
        added_id
    );
}

#[test]
fn clicking_drifted_agent_opens_changes_with_diff_and_escape_closes_it() {
    let mut window = Window::open("prompt-everyday", (1100.0, 720.0), 1.0);
    window.click("drift-alert");
    assert_eq!(
        window.rt.state.prompt.open_agent,
        Some(AgentKey("codex".into()))
    );
    assert_eq!(window.rt.state.prompt.agent_tab, AgentTab::Changes);
    let all = window.all();
    let keys: Vec<&str> = all.iter().filter_map(|el| el.key.as_deref()).collect();
    assert!(keys.contains(&"resolve-pull"));
    assert!(keys.contains(&"resolve-agent"));
    assert!(keys.contains(&"resolve-overwrite"));
    assert!(keys.contains(&"changes-diff"));

    window.press(Key::Escape);
    window.settle();
    assert_eq!(window.rt.state.prompt.open_agent, None);
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("prompt-budget"))
    );
}

#[test]
fn custom_addition_mode_switches_between_append_and_replace() {
    let mut window = Window::open("prompt-custom", (1100.0, 720.0), 1.0);
    let claude = AgentKey("claude_code".into());
    assert_eq!(
        window.rt.state.prompt.addition_for(&claude).mode,
        Mode::Append
    );
    let appended = render(&window.rt.state.prompt.draft, &claude);
    assert!(appended.contains("Prefer small, focused changes"));
    assert!(appended.contains("Keep explanations terse"));

    window.click("addition-replace");
    assert_eq!(
        window.rt.state.prompt.addition_for(&claude).mode,
        Mode::Replace
    );
    let replaced = render(&window.rt.state.prompt.draft, &claude);
    assert!(!replaced.contains("Prefer small, focused changes"));
    assert!(replaced.contains("Keep explanations terse"));
}

#[test]
fn turning_on_external_agent_opens_review_instead_of_overwriting() {
    let mut window = Window::open("prompt-first-run", (1100.0, 720.0), 1.0);
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("existing-files"))
    );

    window.click("prompt-toggle-claude_code");
    assert_eq!(
        window.rt.state.prompt.open_agent,
        Some(AgentKey("claude_code".into()))
    );
    assert_eq!(window.rt.state.prompt.agent_tab, AgentTab::Changes);
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("resolve-global"))
    );
}

#[test]
fn typing_marks_dirty_and_cmd_s_saves_unsaved_edits() {
    let mut window = Window::open("prompt-everyday", (1100.0, 720.0), 1.0);
    window.click("base-editor");
    window.rt.key(KeyEvent {
        key: Key::Text(" Extra rule.".into()),
        mods: Mods::NONE,
    });
    window.settle();
    assert!(window.rt.state.prompt.dirty());
    assert!(window.rt.state.prompt.draft.base.contains("Extra rule."));
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("save-prompt"))
    );

    window.rt.key(KeyEvent {
        key: Key::Command('s'),
        mods: Mods::CMD,
    });
    window.settle();
    assert!(!window.rt.state.prompt.dirty());
}

#[test]
fn other_agents_disclosure_reveals_unsupported_and_inactive_agents() {
    let mut window = Window::open("prompt-everyday", (1100.0, 720.0), 1.0);
    assert!(!window.rt.state.prompt.show_others);
    window.click("toggle-other-agents");
    assert!(window.rt.state.prompt.show_others);
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("other-agents"))
    );
}

#[test]
fn prompt_screen_stays_inside_window_at_every_size() {
    for (name, size) in [
        ("prompt-everyday", (640.0, 420.0)),
        ("prompt-everyday", (1100.0, 720.0)),
        ("prompt-everyday", (2560.0, 1360.0)),
        ("prompt-diff", (640.0, 420.0)),
        ("prompt-diff", (1100.0, 720.0)),
        ("prompt-diff", (2560.0, 1360.0)),
        ("prompt-first-run", (1100.0, 720.0)),
        ("prompt-custom", (1100.0, 720.0)),
    ] {
        let window = Window::open(name, size, 1.0);
        let page = window.one("prompt-page").rect;
        assert!(
            page[0] + page[2] <= size.0 + 0.5,
            "{name} at {size:?}: page overflows right edge"
        );
        for key in ["prompt-header", "base-section", "blocks-section"] {
            if let Some(el) = window
                .all()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
            {
                assert!(
                    el.rect[0] + el.rect[2] <= size.0 + 0.5,
                    "{name} at {size:?}: {key} overflows right edge ({} > {})",
                    el.rect[0] + el.rect[2],
                    size.0
                );
            }
        }
    }
}

#[test]
fn sync_button_reflects_behind_and_unconfigured_states() {
    let everyday = Window::open("prompt-everyday", (1100.0, 720.0), 1.0);
    let sync = everyday.within("sync-all", "label");
    assert_eq!(sync.text.as_deref(), Some("Sync 1 agent"));
    assert!(!everyday.one("sync-all").disabled);

    let first_run = Window::open("prompt-first-run", (1100.0, 720.0), 1.0);
    assert_eq!(
        first_run.within("sync-all", "label").text.as_deref(),
        Some("Sync")
    );
    assert!(first_run.one("sync-all").disabled);
}

#[test]
fn helpers_format_paths_and_numbers_cleanly() {
    assert_eq!(
        compact_path(
            std::path::Path::new("/home/sam/.claude/CLAUDE.md"),
            std::path::Path::new("/home/sam")
        ),
        "~/.claude/CLAUDE.md"
    );
    assert_eq!(format_number(42), "42");
    assert_eq!(format_number(4_000), "4,000");
    assert_eq!(format_number(1_234_567), "1,234,567");
}

#[test]
fn agents_with_different_texts_for_one_file_are_not_synced_over_each_other() {
    let mut state = crate::tests::scene("prompt-everyday");
    let PromptLoad::Ready(overview) = &mut state.prompt.load else {
        panic!("the scene has a prompt");
    };
    let behind: Vec<AgentKey> = behind_agents(overview, &state.prompt.draft)
        .iter()
        .map(|agent| agent.key.clone())
        .collect();
    assert_eq!(behind.len(), 1);
    let in_sync = overview.agents.iter().find(|agent| {
        let rendered = render(&state.prompt.draft, &agent.key);
        let file = agent.file.as_ref();
        agent.enabled && file.is_ok_and(|file| is_up_to_date(file, &rendered))
    });
    let in_sync = in_sync.unwrap().key.clone();
    let mut agents = overview.agents.iter_mut();
    let agent = agents.find(|agent| agent.key == behind[0]).unwrap();
    agent.file.as_mut().unwrap().same_file_as = vec![in_sync];
    assert!(behind_agents(overview, &state.prompt.draft).is_empty());
}
