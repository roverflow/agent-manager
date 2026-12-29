use rune::Key;

use crate::tests::Window;

#[test]
fn restore_requires_inline_confirmation_and_escape_cancels_it() {
    let mut window = Window::open("sync-connected", (1100.0, 720.0), 1.0);
    assert!(window.rt.state.sync.confirm_restore.is_none());

    window.click("restore-1");
    assert!(window.rt.state.sync.confirm_restore.is_some());
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("confirm-restore-1"))
    );

    window.press(Key::Escape);
    window.settle();
    assert!(window.rt.state.sync.confirm_restore.is_none());
}

#[test]
fn disconnect_and_change_remote_flows_toggle_inline() {
    let mut window = Window::open("sync-connected", (1100.0, 720.0), 1.0);
    window.click("disconnect-remote");
    assert!(window.rt.state.sync.confirm_disconnect);
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("confirm-disconnect"))
    );
    window.click("cancel-disconnect");
    assert!(!window.rt.state.sync.confirm_disconnect);

    window.click("change-remote");
    assert!(window.rt.state.sync.editing_remote);
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("remote-input"))
    );
    window.press(Key::Escape);
    window.settle();
    assert!(!window.rt.state.sync.editing_remote);
}

#[test]
fn conflicts_screen_shows_all_three_resolution_choices() {
    let window = Window::open("sync-conflicts", (1100.0, 720.0), 1.0);
    let all = window.all();
    let keys: Vec<&str> = all.iter().filter_map(|e| e.key.as_deref()).collect();
    assert!(keys.contains(&"conflict-ours-pdf"));
    assert!(keys.contains(&"conflict-theirs-pdf"));
    assert!(keys.contains(&"conflict-both-pdf"));
    assert!(keys.contains(&"conflict-ours-api-design"));
}

#[test]
fn sync_screens_stay_inside_window_at_every_size() {
    for (name, size) in [
        ("sync-setup", (640.0, 420.0)),
        ("sync-setup", (1100.0, 720.0)),
        ("sync-connected", (1100.0, 720.0)),
        ("sync-connected", (2560.0, 1360.0)),
        ("sync-conflicts", (1100.0, 720.0)),
    ] {
        let window = Window::open(name, size, 1.0);
        let page = window.one("sync-page").rect;
        assert!(
            page[0] + page[2] <= size.0 + 0.5,
            "{name} at {size:?}: sync page overflows right edge"
        );
    }
}
