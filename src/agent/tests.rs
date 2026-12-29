use rune::Key;

use crate::agent::AgentFilter;
use crate::settings::SettingsTab;
use crate::state::Page;
use crate::tests::Window;

#[test]
fn agent_screen_imports_filters_takes_and_adds_from_library() {
    let mut window = Window::open("agent", (1100.0, 720.0), 1.0);
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("agent-import-card"))
    );

    window.click("agent-import-hand-written-review");
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("agent-skill-hand-written-review"))
    );

    window.click("agent-filter-shared");
    assert_eq!(window.rt.state.agent.filter, AgentFilter::Shared);
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("agent-skill-writing-tests"))
    );
    assert!(
        window
            .all()
            .iter()
            .all(|el| el.key.as_deref() != Some("agent-skill-api-design"))
    );

    window.click("agent-filter-all");
    window.click("take-agent-skill-api-design");
    assert!(
        window
            .rt
            .state
            .agent
            .detail()
            .unwrap()
            .skills
            .iter()
            .all(|s| s.name != "api-design")
    );

    window.click("agent-add-skills");
    assert!(window.rt.state.agent.adding);
    window.click("agent-pick-changelog");
    window.click("confirm-agent-add");
    assert!(!window.rt.state.agent.adding);
    assert!(
        window
            .rt
            .state
            .agent
            .detail()
            .unwrap()
            .skills
            .iter()
            .any(|s| s.name == "changelog")
    );
}

#[test]
fn agent_screen_escape_and_shortcuts_to_settings_and_prompt() {
    let mut window = Window::open("agent", (1100.0, 720.0), 1.0);

    window.click("agent-add-skills");
    assert!(window.rt.state.agent.adding);
    window.press(Key::Escape);
    window.settle();
    assert!(!window.rt.state.agent.adding);

    window.click("agent-configure");
    assert_eq!(window.rt.state.page, Page::Settings);
    assert_eq!(window.rt.state.settings.tab, SettingsTab::Agents);

    let mut window = Window::open("agent", (1100.0, 720.0), 1.0);
    window.click("agent-open-prompt");
    assert_eq!(window.rt.state.page, Page::Prompt);
}

#[test]
fn agent_screens_stay_inside_window_at_every_size() {
    for (name, size) in [
        ("agent", (640.0, 420.0)),
        ("agent", (1100.0, 720.0)),
        ("agent", (2560.0, 1360.0)),
        ("agent-problem", (640.0, 420.0)),
        ("agent-problem", (1100.0, 720.0)),
    ] {
        let window = Window::open(name, size, 1.0);
        let page = window.one("agent-page").rect;
        assert!(
            page[0] + page[2] <= size.0 + 0.5,
            "{name} at {size:?}: agent page overflows right edge"
        );
    }
}
