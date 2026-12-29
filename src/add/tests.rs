//! The page as the user meets it, without a library behind it.

use std::sync::Arc;

use am_core::ActionId;
use rune::{ImageCache, Ime, Key};

use crate::add::browse::decoded;
use crate::add::{Load, Tab, Work};
use crate::scenes::listed;
use crate::tests::{Window, scene};

const SIZE: (f32, f32) = (1100.0, 720.0);

fn words(window: &Window, button: &str) -> String {
    window.within(button, "label").text.unwrap_or_default()
}

#[test]
fn the_button_says_how_many_and_to_whom_as_they_are_ticked() {
    let mut window = Window::open("add-found", SIZE, 1.0);
    assert_eq!(words(&window, "add-picked"), "Add 4 skills");
    window.click("find-0");
    window.click("give-codex");
    assert_eq!(words(&window, "add-picked"), "Add 3 skills");
    assert_eq!(window.one("for").text.as_deref(), Some("to 3 agents"));

    window.click("toggle-all");
    assert_eq!(words(&window, "add-picked"), "Add 4 skills");
    window.click("toggle-all");
    assert_eq!(words(&window, "add-picked"), "Select skills to add");
}

#[test]
fn a_skill_the_library_has_cannot_be_ticked() {
    let mut window = Window::open("add-found", SIZE, 1.0);
    let before = window.rt.state.adding.picked.clone();
    let [x, y, w, h] = window.one("find-2").rect;
    window.rt.pointer_down(x + w / 2.0, y + h / 2.0);
    window.rt.pointer_up(x + w / 2.0, y + h / 2.0);
    window.settle();
    assert_eq!(window.rt.state.adding.picked, before);
}

#[test]
fn of_two_skills_with_one_name_only_one_is_ticked() {
    let mut state = scene("add-found");
    let (tab, mut finds) = state.adding.finds.take().unwrap();
    finds.skills[4].name = finds.skills[0].name.clone();
    state.adding.found(tab, finds);
    let mut window = Window::show(state, SIZE, 1.0);
    assert_eq!(words(&window, "add-picked"), "Add 3 skills");
    window.click("find-4");
    assert_eq!(words(&window, "add-picked"), "Add 3 skills");
    assert_eq!(window.rt.state.adding.picked, [1, 2, 3, 4].into());
}

#[test]
fn return_looks_for_what_was_typed() {
    let mut window = Window::open("add-links", SIZE, 1.0);
    window.click("from");
    window.rt.ime(Ime::Commit("anthropics/skills".into()));
    window.settle();
    assert!(window.rt.state.adding.busy.is_none());
    window.press(Key::Enter);
    let adding = &window.rt.state.adding;
    assert_eq!(adding.text.text, "anthropics/skills");
    assert!(adding.is_busy_with(Work::Find));

    window.settle();
    window.click("stop");
    assert!(window.rt.state.adding.busy.is_none());
}

#[test]
fn the_button_to_add_stays_in_sight_below_the_skills_to_pick() {
    for size in [SIZE, (640.0, 420.0)] {
        let window = Window::open("add-found", size, 1.0);
        let [_, y, _, h] = window.one("add-picked").rect;
        assert!(y + h <= size.1, "{size:?}: ends at {}", y + h);
        assert!(window.one("page").rect[3] >= 100.0, "the list has room");
    }
}

fn names(window: &Window) -> Vec<String> {
    let all = window.all().into_iter();
    let names = all.filter(|one| one.key.as_deref() == Some("name"));
    names.filter_map(|one| one.text).collect()
}

fn found(names: &[&str]) -> Load {
    let found = names
        .iter()
        .map(|name| listed(name, "someone/skills", 9, ""));
    Load::Ready(found.map(Option::unwrap).collect())
}

fn type_in(window: &mut Window, words: &str) {
    window.click("search");
    window.rt.ime(Ime::Commit(words.into()));
    window.settle();
}

#[test]
fn typing_narrows_the_cards_and_looks_everywhere() {
    let mut window = Window::open("add-discover", SIZE, 1.0);
    assert!(names(&window).len() > 5);
    type_in(&mut window, "Colleague REVIEW");
    assert_eq!(names(&window), ["code-review"], "also by what it does");
    let browse = &window.rt.state.adding.browse;
    assert!(matches!(browse.answer(), Some(Load::Loading)));

    window.click("clear-search");
    let browse = &window.rt.state.adding.browse;
    assert!(browse.query.text.is_empty());
    assert!(names(&window).len() > 5);
}

#[test]
fn what_is_on_the_shelf_comes_first_and_only_once() {
    let mut state = scene("add-discover");
    let shelf = state.adding.browse.cards().here[0].clone();
    let mut all = vec![shelf];
    let Load::Ready(others) = found(&["find-more"]) else {
        unreachable!()
    };
    all.extend(others);
    state.show_search("find".into(), Load::Ready(all));
    let window = Window::show(state, SIZE, 1.0);
    assert_eq!(names(&window), ["find-skills", "find-more"]);
}

#[test]
fn an_earlier_answer_is_narrowed_while_the_next_is_on_its_way() {
    let mut state = scene("add-discover");
    state.show_search("zeb".into(), found(&["zebra", "zebu"]));
    let mut window = Window::show(state, SIZE, 1.0);
    assert_eq!(names(&window), ["zebra", "zebu"]);
    type_in(&mut window, "r");
    assert_eq!(window.rt.state.adding.browse.query.text, "zebr");
    assert_eq!(names(&window), ["zebra"]);
}

#[test]
fn few_questions_are_asked_at_a_time_and_never_a_link() {
    let mut window = Window::open("add-discover", SIZE, 1.0);
    for letters in ["ze", "b", "r", "a"] {
        type_in(&mut window, letters);
    }
    let asked = |window: &Window| -> Vec<String> {
        let mut asked: Vec<String> = window
            .rt
            .state
            .adding
            .browse
            .answers
            .keys()
            .cloned()
            .collect();
        asked.sort();
        asked
    };
    assert_eq!(asked(&window), ["ze", "zeb", "zebr"]);
    let browse = &window.rt.state.adding.browse;
    assert!(matches!(browse.answer(), Some(Load::Loading)));

    let mut window = Window::open("add-discover", SIZE, 1.0);
    type_in(&mut window, "sam@host:sam/private");
    assert_eq!(asked(&window), Vec::<String>::new());
    assert!(words(&window, "open-link").contains("sam@host:sam/private"));
}

#[test]
fn a_finished_look_at_links_leaves_the_open_tab_alone() {
    let mut state = scene("add-found");
    let (tab, finds) = state.adding.finds.take().unwrap();
    state.adding.tab = Tab::Discover;
    let count = finds.skills.len();
    state.adding.found(tab, finds);
    let window = Window::show(state, SIZE, 1.0);
    assert_eq!(window.rt.state.adding.tab, Tab::Discover);
    let said = window.within("tab-links", "status").text;
    assert_eq!(said, Some(count.to_string()), "but says so");
}

#[test]
fn a_skill_fetched_ahead_is_added_when_pressed() {
    let mut state = scene("add-discover");
    state.adding.ahead.wanted.clear();
    let card = state.adding.browse.cards().here[0].clone();
    state.consider(&card);
    state.arrived(&card, card.clone());
    assert!(state.adding.busy.is_none(), "nothing is added unasked");
    state.add_one(card);
    assert!(state.adding.is_busy_with(Work::AddOne));
}

#[test]
fn a_skill_that_takes_long_does_not_hold_back_the_next() {
    let mut state = scene("add-discover");
    state.adding.ahead.wanted.clear();
    let cards = state.adding.browse.cards();
    let (slow, quick) = (cards.here[0].clone(), cards.here[4].clone());
    state.add_one(slow.clone());
    state.add_one(quick.clone());
    assert!(state.adding.busy.is_none());
    state.arrived(&quick, quick.clone());
    state.add_wanted();
    assert!(state.adding.is_busy_with(Work::AddOne));
    assert!(state.adding.ahead.wants(&slow));
}

#[test]
fn a_skill_pressed_while_links_are_looked_at_is_added_after_a_stop() {
    let mut state = scene("add-discover");
    state.adding.ahead.wanted.clear();
    let card = state.adding.browse.cards().here[0].clone();
    state.adding.begin(Work::Find);
    state.add_one(card.clone());
    state.arrived(&card, card.clone());
    state.stop();
    assert!(state.adding.is_busy_with(Work::AddOne));
}

#[test]
fn only_a_pressed_skill_that_cannot_be_had_is_worth_a_message() {
    let mut state = scene("add-discover");
    state.adding.ahead.wanted.clear();
    let card = state.adding.browse.cards().here[0].clone();
    state.consider(&card);
    state.lost(&card, &"no internet connection");
    assert!(state.outcome.is_none());

    state.add_one(card.clone());
    state.lost(&card, &"no internet connection");
    assert!(!state.adding.ahead.wants(&card), "it can be pressed again");
    let window = Window::show(state, SIZE, 1.0);
    let _ = window.one("outcome");
    let all: String = window
        .all()
        .into_iter()
        .filter_map(|one| one.text)
        .collect();
    assert!(all.contains("no internet connection"));
}

#[test]
fn the_history_offers_a_way_back_only_where_there_is_one() {
    let mut window = Window::open("add-history", SIZE, 1.0);
    let row = |at: usize| {
        window
            .within(&format!("past-{at}/what"), "did")
            .text
            .unwrap()
    };
    assert_eq!(row(0), "Added docx and pdf");
    assert_eq!(row(1), "Removed old-notes");
    assert_eq!(words(&window, "undo-0"), "Undo");
    assert_eq!(words(&window, "undo-1"), "Put back");
    let keys: Vec<String> = window.all().into_iter().filter_map(|one| one.key).collect();
    assert!(!keys.iter().any(|key| key == "undo-3" || key == "undo-7"));

    window.click("undo-1");
    assert!(window.rt.state.skills.changes.is_undoing(ActionId(4)));
}

#[test]
fn what_was_just_done_leads_to_the_history() {
    let mut window = Window::open("add-done", SIZE, 1.0);
    window.click("see-history");
    assert_eq!(window.rt.state.adding.tab, Tab::History);
}

#[test]
fn a_card_says_whether_its_skill_is_there_already_or_on_its_way() {
    let mut window = Window::open("add-discover", SIZE, 1.0);
    let button = |window: &Window, name: &str| {
        let at = names(window).iter().position(|one| one == name).unwrap();
        let all = window.all().into_iter();
        let mut parts = all.filter(|one| one.path.contains(&format!("card-{at}/")));
        parts
            .find(|one| one.key.as_deref() == Some("label"))
            .unwrap()
            .text
            .unwrap()
    };
    assert_eq!(button(&window, "find-skills"), "Add");
    assert_eq!(button(&window, "pdf"), "In library");
    assert_eq!(button(&window, "frontend-design"), "Adding…");
    window.click("add-0");
    assert_eq!(button(&window, "find-skills"), "Adding…");
}

#[test]
fn links_that_are_only_words_become_a_search() {
    let mut state = scene("add-links");
    state.show_search("pdf forms".into(), Load::Ready(Vec::new()));
    let window = Window::show(state, SIZE, 1.0);
    assert_eq!(window.rt.state.adding.tab, Tab::Discover);
    assert_eq!(window.one("search").text.as_deref(), Some("pdf forms"));
    assert!(window.one("no-cards").text.unwrap().contains("Nothing on"));
}

#[test]
fn who_gets_new_skills_is_said_and_changed_in_place() {
    let mut window = Window::open("add-discover", SIZE, 1.0);
    assert_eq!(words(&window, "choose-agents"), "Add to all 4 agents");
    window.click("choose-agents");
    window.click("give-codex");
    assert_eq!(words(&window, "choose-agents"), "Add to 3 agents");
    window.press(Key::Escape);
    assert!(!window.rt.state.adding.choosing_agents);
}

#[test]
fn cards_stay_inside_the_window_at_every_width() {
    for (width, across) in [(640.0, 1), (1100.0, 2), (1500.0, 3), (2560.0, 5)] {
        let window = Window::open("add-discover", (width, 720.0), 1.0);
        let cards = window.all().into_iter().filter(|one| {
            one.key
                .as_deref()
                .is_some_and(|key| key.starts_with("card-"))
        });
        let cards: Vec<[f32; 4]> = cards.map(|one| one.rect).collect();
        let first_row = cards.iter().filter(|rect| rect[1] == cards[0][1]).count();
        assert_eq!(first_row, across, "at {width}");
        let end = cards[across - 1][0] + cards[across - 1][2];
        assert!((end - (width - 28.0)).abs() < 1.0, "none is left empty");
        assert!(cards.iter().all(|rect| rect[0] + rect[2] <= width - 28.0));
        assert!(cards.iter().all(|rect| (rect[2] - cards[0][2]).abs() < 1.0));
    }
}

#[test]
fn a_jpeg_picture_is_shown_and_a_broken_one_is_left_out() {
    let jpeg = include_bytes!("fixture.jpg").to_vec();
    let cache = ImageCache::new(Arc::new(|| {}));
    assert!(decoded(&cache, jpeg).is_some());
    assert!(decoded(&cache, b"<html>".to_vec()).is_none());
}
