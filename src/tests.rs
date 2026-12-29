//! The sidebar as the user meets it: where things are, and what a click or a key does.

use std::collections::HashMap;

use rune::{App, Cursor, ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

use crate::state::{Content, Page, State};
use crate::{scenes, spec};

pub(crate) fn scene(name: &str) -> State {
    let mut state = State::default();
    let (_, set_up) = scenes::ALL
        .iter()
        .find(|(known, _)| *known == name)
        .unwrap();
    set_up(&mut state);
    state
}

pub(crate) struct Window {
    pub(crate) rt: Runtime<State>,
}

impl Window {
    pub(crate) fn open(name: &str, size: (f32, f32), scale: f32) -> Self {
        Self::show(scene(name), size, scale)
    }

    pub(crate) fn show(state: State, size: (f32, f32), scale: f32) -> Self {
        let env = Env {
            system_dark: false,
            scale,
        };
        let mut rt = App::new(spec()).headless_runtime(size, env);
        rt.state = state;
        rt.set_system_reduced_motion(false);
        let mut window = Self { rt };
        window.settle();
        window
    }

    pub(crate) fn step(&mut self) {
        self.rt.frame(1.0 / 60.0);
    }

    pub(crate) fn settle(&mut self) {
        for _ in 0..90 {
            self.step();
        }
    }

    pub(crate) fn press(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.step();
    }

    pub(crate) fn focused(&self) -> String {
        let focused = self.all().into_iter().find(|one| one.focused);
        focused.and_then(|one| one.key).unwrap_or_default()
    }

    pub(crate) fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.settle();
    }

    pub(crate) fn all(&self) -> Vec<ElementInfo> {
        self.rt.elements()
    }

    pub(crate) fn one(&self, key: &str) -> ElementInfo {
        let found = self
            .all()
            .into_iter()
            .find(|one| one.key.as_deref() == Some(key));
        found.unwrap_or_else(|| panic!("{key} is on screen"))
    }

    pub(crate) fn within(&self, parent: &str, key: &str) -> ElementInfo {
        let end = format!("{parent}/{key}");
        let found = self.all().into_iter().find(|one| one.path.ends_with(&end));
        found.unwrap_or_else(|| panic!("{end} is on screen"))
    }

    fn top(&self, key: &str) -> f32 {
        self.one(key).rect[1]
    }
}

fn middle(rect: [f32; 4]) -> [f32; 2] {
    [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0]
}

#[test]
fn everything_in_a_row_or_button_is_centred_in_it() {
    let measured: usize = std::thread::scope(|threads| {
        let runs: Vec<_> = scenes::ALL
            .chunks(scenes::ALL.len().div_ceil(8))
            .map(|scenes| threads.spawn(|| scenes.iter().map(|(name, _)| centred(name)).sum()))
            .collect();
        let count = |run: std::thread::ScopedJoinHandle<'_, usize>| run.join().unwrap();
        runs.into_iter().map(count).sum()
    });
    assert!(measured > 500, "measured {measured} parts");
}

/// How many parts of the scene were checked.
fn centred(name: &str) -> usize {
    let mut measured = 0;
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let window = Window::open(name, (1100.0, 720.0), scale);
        let all = window.all();
        let half_pixel = 0.5 / scale + 0.01;
        let places: HashMap<&str, [f32; 4]> =
            all.iter().map(|one| (&*one.path, one.rect)).collect();
        for part in &all {
            let key = part.key.as_deref().unwrap_or_default();
            if !["icon", "label", "status", "chevron"].contains(&key) {
                continue;
            }
            let row = part.path.rsplit_once('/').unwrap().0;
            let [x, y] = middle(part.rect);
            let [row_x, row_y] = middle(places[row]);
            assert!(
                (y - row_y).abs() <= half_pixel,
                "{name} at {scale}: {} is {} off",
                part.path,
                y - row_y
            );
            if row.ends_with("/add-projects") || row.ends_with("/settings") {
                assert!((x - row_x).abs() <= half_pixel, "{}", part.path);
            }
            measured += 1;
        }
    }
    measured
}

#[test]
fn icons_share_one_column_and_statuses_end_on_one_line() {
    let window = Window::open("needs-you", (1100.0, 720.0), 2.0);
    let all = window.all();
    let rows = |key: &str| {
        let parts = all.iter().filter(|one| {
            one.key.as_deref() == Some(key)
                && one.path.contains("sidebar")
                && !one.path.contains("brand")
                && !one.path.contains("add-projects")
                && !one.path.contains("settings")
                && !one.path.contains("heading")
        });
        parts.map(|one| one.rect).collect::<Vec<_>>()
    };
    let icons = rows("icon");
    assert_eq!(icons.len(), 10);
    for icon in &icons {
        assert_eq!((icon[0], icon[2]), (icons[0][0], 16.0));
    }
    let labels = rows("label");
    for label in &labels {
        assert_eq!(label[0], labels[0][0]);
    }
    let statuses = rows("status");
    assert_eq!(statuses.len(), 5);
    for status in &statuses {
        let end = status[0] + status[2];
        assert!((end - (240.0 - 8.0 - 9.0)).abs() <= 0.5, "ends at {end}");
    }
}

#[test]
fn the_plus_is_right_above_the_gear() {
    for scale in [1.0, 2.0] {
        let window = Window::open("everyday", (1100.0, 720.0), scale);
        let plus = middle(window.within("add-projects", "icon").rect);
        let gear = middle(window.within("settings", "icon").rect);
        assert_eq!(plus[0], gear[0]);
    }
}

#[test]
fn a_click_opens_the_page_and_marks_only_it() {
    let mut window = Window::open("everyday", (1100.0, 720.0), 1.0);
    window.click("agent-codex");
    assert!(matches!(&window.rt.state.page, Page::Agent(key) if key.0 == "codex"));
    assert_eq!(window.one("title").text.as_deref(), Some("Codex"));
    let bold = |key: &str| {
        let style = window.within(key, "label").text_style;
        style.unwrap().weight
    };
    assert_eq!(bold("agent-codex"), 600.0);
    assert_eq!(bold("skills"), 400.0);
}

#[test]
fn an_agent_that_is_gone_gives_way_to_the_skills() {
    let mut state = scene("agent");
    let one_less = match scene("everyday").content {
        Content::Ready(mut overview) => {
            overview.agents.retain(|agent| agent.key.0 != "codex");
            overview
        }
        _ => unreachable!("the scene has content"),
    };
    state.show(*one_less);
    assert_eq!(state.page, Page::Skills);
}

#[test]
fn folding_a_group_hides_its_rows_and_says_the_worst_of_them() {
    let mut window = Window::open("needs-you", (1100.0, 720.0), 1.0);
    let before = window.top("projects-heading");
    assert_eq!(window.within("fold-Agents", "status").opacity, 0.0);
    window.click("fold-Agents");
    assert_eq!(window.top("projects-heading"), before - 4.0 * 30.0 - 14.0);
    let status = window.within("fold-Agents", "status");
    assert_eq!(status.text.as_deref(), Some("Can't open"));
    assert_eq!(status.opacity, 1.0);
}

#[test]
fn folding_can_be_turned_back_halfway() {
    let mut window = Window::open("everyday", (1100.0, 720.0), 1.0);
    let (x, y) = window.rt.find("fold-Agents").unwrap();
    let press = |window: &mut Window| {
        window.rt.pointer_down(x, y);
        window.rt.pointer_up(x, y);
    };
    let open = window.top("projects-heading");
    press(&mut window);
    let mut places = vec![open];
    for frame in 1..60 {
        if frame == 6 {
            press(&mut window);
        }
        window.step();
        places.push(window.top("projects-heading"));
    }
    let halfway = places[5];
    assert!(halfway < open - 40.0, "it was moving: {halfway}");
    for step in places.windows(2) {
        assert!((step[1] - step[0]).abs() < 20.0, "it jumped: {places:?}");
    }
    assert_eq!(places.last(), Some(&open));
}

#[test]
fn projects_out_of_sight_wait_at_the_bottom_and_a_click_brings_them() {
    let mut window = Window::open("many-agents", (1100.0, 560.0), 1.0);
    let bottom = |window: &Window, key: &str| {
        let rect = window.one(key).rect;
        rect[1] + rect[3]
    };
    let edge = bottom(&window, "list");
    assert_eq!(bottom(&window, "projects-heading"), edge);
    let count = window.within("fold-Projects", "status");
    assert_eq!((count.text.as_deref(), count.opacity), (Some("3"), 1.0));

    window.click("fold-Projects");
    assert!(!window.rt.state.projects_folded);
    assert!(bottom(&window, "rows-Projects") <= edge + 0.5);
    assert_eq!(window.within("fold-Projects", "status").opacity, 0.0);
    assert_eq!(window.top("agents-heading"), window.top("list"));
}

#[test]
fn the_keyboard_reaches_everything_and_presses_it() {
    let mut window = Window::open("everyday", (1100.0, 720.0), 1.0);
    window.press(Key::Tab);
    assert_eq!(window.focused(), "skills", "it starts at the open page");
    let mut reached = Vec::new();
    while !reached.contains(&window.focused()) {
        reached.push(window.focused());
        window.press(Key::Down);
    }
    let buttons = window
        .all()
        .into_iter()
        .filter(|one| one.role == "button" && one.path.contains("sidebar"));
    let mut missed = buttons.filter_map(|one| one.key);
    assert_eq!(missed.find(|key| !reached.contains(key)), None);

    window.press(Key::Down);
    window.press(Key::Enter);
    assert_eq!(window.rt.state.page, Page::Prompt);
}

#[test]
fn a_folded_row_cannot_be_reached_by_keyboard() {
    let mut window = Window::open("folded", (1100.0, 720.0), 1.0);
    window.press(Key::Tab);
    for _ in 0..12 {
        assert!(!window.focused().starts_with("agent-"));
        window.press(Key::Down);
    }
}

#[test]
fn the_pointer_is_a_hand_over_what_can_be_pressed_and_only_there() {
    for name in ["everyday", "nothing-found", "cannot-open", "add-found"] {
        let mut window = Window::open(name, (1100.0, 720.0), 1.0);
        let list = window.all().into_iter();
        let list = list.filter(|one| one.key.as_deref() == Some("skill-list"));
        let list = list.map(|one| one.rect).next();
        let in_sight = |one: &&ElementInfo| {
            let y = middle(one.rect)[1];
            !one.path.contains("skill-list/")
                || list.is_some_and(|list| y > list[1] && y < list[1] + list[3])
        };
        for button in window
            .all()
            .iter()
            .filter(|one| ["button", "checkbox"].contains(&one.role) && !one.disabled)
            .filter(in_sight)
        {
            let [x, y] = middle(button.rect);
            window.rt.pointer_move(x, y);
            window.step();
            assert_eq!(
                window.rt.cursor(),
                Cursor::Pointer,
                "{name}: {}",
                button.path
            );
        }
        let [x, y] = middle(window.one("brand").rect);
        window.rt.pointer_move(x, y);
        window.step();
        assert_eq!(window.rt.cursor(), Cursor::Default);
    }
}
