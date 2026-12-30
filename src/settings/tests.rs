use am_core::agents::AgentKey;
use am_core::{Appearance, TextSize};
use rune::{Key, KeyEvent, Mods};

use crate::settings::SettingsTab;
use crate::tests::Window;

#[test]
fn general_settings_switch_theme_text_size_and_delivery_mode() {
    let mut window = Window::open("settings", (1100.0, 720.0), 1.0);
    assert_eq!(window.rt.state.appearance, Appearance::System);
    assert_eq!(window.rt.state.text_size, TextSize::Default);

    window.click("theme-dark");
    assert_eq!(window.rt.state.appearance, Appearance::Dark);

    window.click("size-large");
    assert_eq!(window.rt.state.text_size, TextSize::Large);

    window.click("delivery-copy");
    assert!(window.rt.state.settings.overview().unwrap().settings.copy);

    let before_projects = window
        .rt
        .state
        .settings
        .overview()
        .unwrap()
        .settings
        .projects
        .len();
    window.click("remove-project-0");
    assert_eq!(
        window
            .rt
            .state
            .settings
            .overview()
            .unwrap()
            .settings
            .projects
            .len(),
        before_projects - 1
    );
}

#[test]
fn agents_tab_toggles_reorders_edits_paths_and_adds_custom_agent() {
    let mut window = Window::open("settings-agents", (1100.0, 720.0), 1.0);
    assert_eq!(window.rt.state.settings.tab, SettingsTab::Agents);

    window.click("agent-toggle-claude_code");
    let claude = window
        .rt
        .state
        .settings
        .overview()
        .unwrap()
        .agents
        .iter()
        .find(|a| a.key == AgentKey("claude_code".into()))
        .unwrap();
    assert!(!claude.enabled);

    window.click("agent-down-claude_code");
    assert_eq!(
        window.rt.state.settings.overview().unwrap().agents[1].key,
        AgentKey("claude_code".into())
    );

    window.click("edit-path-cursor");
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("path-editor-cursor"))
    );
    window.press(Key::Escape);
    window.settle();
    assert!(window.rt.state.settings.editing_path.is_none());

    window.click("open-custom-agent");
    window.click("custom-agent-name");
    window.rt.key(KeyEvent {
        key: Key::Text("Acme Bot".into()),
        mods: Mods::NONE,
    });
    window.click("custom-agent-dir");
    let folder = if cfg!(windows) {
        r"C:\Users\sam\.acme\skills"
    } else {
        "/home/sam/.acme/skills"
    };
    window.rt.key(KeyEvent {
        key: Key::Text(folder.into()),
        mods: Mods::NONE,
    });
    window.settle();
    window.click("save-custom-agent");
    assert!(
        window
            .rt
            .state
            .settings
            .overview()
            .unwrap()
            .agents
            .iter()
            .any(|a| a.name == "Acme Bot" && a.custom)
    );
}

#[test]
fn trash_tab_restores_and_empties_with_confirmation() {
    let mut window = Window::open("settings-trash", (1100.0, 720.0), 1.0);
    assert_eq!(window.rt.state.settings.overview().unwrap().trash.len(), 3);

    window.click("restore-trash-trash-1");
    assert_eq!(window.rt.state.settings.overview().unwrap().trash.len(), 2);

    window.click("empty-trash");
    assert!(window.rt.state.settings.confirm_empty_trash);
    window.click("confirm-empty-trash");
    assert!(
        window
            .rt
            .state
            .settings
            .overview()
            .unwrap()
            .trash
            .is_empty()
    );
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("trash-empty"))
    );
}

#[test]
fn settings_screens_stay_inside_window_at_every_size() {
    for (name, size) in [
        ("settings", (640.0, 420.0)),
        ("settings", (1100.0, 720.0)),
        ("settings", (2560.0, 1360.0)),
        ("settings-agents", (1100.0, 720.0)),
        ("settings-trash", (1100.0, 720.0)),
    ] {
        let window = Window::open(name, size, 1.0);
        let page = window.one("settings-page").rect;
        assert!(
            page[0] + page[2] <= size.0 + 0.5,
            "{name} at {size:?}: settings page overflows right edge"
        );
    }
}
