//! The page as the user meets it, without a library behind it.

use am_core::agents::AgentKey;
use am_core::library::SkillName;
use rune::{Ime, Key};

use crate::skills::changes::Change;
use crate::skills::{Dragged, Held};
use crate::state::{Page, State};
use crate::tests::{Window, scene};

const SIZE: (f32, f32) = (1100.0, 720.0);

fn name(text: &str) -> SkillName {
    SkillName::new(text).unwrap()
}

fn asked(state: &State) -> Vec<(Vec<String>, String, bool)> {
    let shares = state
        .skills
        .changes
        .queue
        .iter()
        .map(|change| match change {
            Change::Share {
                skills,
                agent,
                give,
                ..
            } => {
                let skills = skills.iter().map(ToString::to_string).collect();
                (skills, agent.0.clone(), *give)
            }
            change => panic!("{change:?}"),
        });
    shares.collect()
}

fn skills_shown(window: &Window) -> Vec<String> {
    let keys = window.all().into_iter().filter_map(|one| one.key);
    keys.filter_map(|key| key.strip_prefix("skill-").map(str::to_owned))
        .filter(|key| !["rows", "list"].contains(&key.as_str()))
        .collect()
}

fn press(window: &mut Window, parent: &str, key: &str) {
    let [x, y, w, h] = window.within(parent, key).rect;
    window.rt.pointer_down(x + w / 2.0, y + h / 2.0);
    window.rt.pointer_up(x + w / 2.0, y + h / 2.0);
    window.settle();
}

#[test]
fn a_mark_gives_and_takes_and_shows_it_at_once() {
    let mut window = Window::open("everyday", SIZE, 1.0);
    let marks = "skill-changelog/foot/agents";
    let lit = |window: &Window, agent: &str| {
        let icon = window.within(&format!("{marks}/mark-{agent}"), "icon");
        icon.opacity == 1.0
    };
    assert!(!lit(&window, "cursor") && lit(&window, "codex"));
    press(&mut window, marks, "mark-cursor");
    press(&mut window, marks, "mark-codex");
    window.rt.pointer_move(5.0, 5.0);
    window.settle();
    assert!(lit(&window, "cursor") && !lit(&window, "codex"));
    let just = |agent: &str, give| (vec!["changelog".to_owned()], agent.to_owned(), give);
    assert_eq!(
        asked(&window.rt.state),
        [just("cursor", true), just("codex", false)]
    );
    assert!(
        window.rt.state.skills.open.is_none(),
        "only the mark was pressed"
    );
}

#[test]
fn ticked_skills_are_given_only_where_they_are_missing() {
    let mut window = Window::open("skills-selected", SIZE, 1.0);
    window.click("share-codex");
    window.click("share-claude_code");
    let three = ["accessibility-audit", "api-design", "changelog"].map(str::to_owned);
    assert_eq!(
        asked(&window.rt.state),
        [
            (vec!["accessibility-audit".to_owned()], "codex".into(), true),
            (three.to_vec(), "claude_code".into(), false),
        ]
    );
}

#[test]
fn what_is_ticked_but_out_of_sight_is_left_alone() {
    let mut window = Window::open("skills-selected", SIZE, 1.0);
    window.click("search-skills");
    window.rt.ime(Ime::Commit("CHANGE".into()));
    window.settle();
    assert_eq!(
        skills_shown(&window),
        ["changelog", "database-migrations", "incident-review"]
    );
    let picked = window.one("picked").text;
    assert_eq!(picked.as_deref(), Some("1 skill selected"));
    window.click("remove-picked");
    let queue = &window.rt.state.skills.changes.queue;
    assert_eq!(
        queue.front(),
        Some(&Change::Remove(vec![name("changelog")]))
    );
}

#[test]
fn the_box_above_ticks_everything_listed_and_nothing_else() {
    let mut window = Window::open("everyday", SIZE, 1.0);
    window.click("show-0");
    assert_eq!(skills_shown(&window), ["api-design", "incident-review"]);
    window.click("pick-all");
    assert_eq!(window.rt.state.skills.picked, window.rt.state.updates);
    window.rt.state.skills.picked.insert(name("changelog"));
    window.click("pick-all");
    let picked = &window.rt.state.skills.picked;
    assert!(picked.iter().eq([&name("changelog")]), "{picked:?}");
    window.click("pick-all");
    assert_eq!(window.rt.state.skills.picked.len(), 3);
}

fn drag(window: &mut Window, from: &str, to: &str) {
    let [x, y, _, h] = window.one(from).rect;
    let (x, y) = (x + 120.0, y + h / 2.0);
    let [to_x, to_y, _, to_h] = window.one(to).rect;
    window.rt.pointer_down(x, y);
    for step in 1..=10u8 {
        let part = f32::from(step) / 10.0;
        let (to_x, to_y) = (to_x + 60.0, to_y + to_h / 2.0);
        window
            .rt
            .pointer_move(x + (to_x - x) * part, y + (to_y - y) * part);
        window.step();
    }
}

#[test]
fn a_skill_dropped_on_an_agent_is_given_to_it() {
    let mut window = Window::open("everyday", SIZE, 1.0);
    drag(&mut window, "skill-changelog", "agent-cursor");
    assert_eq!(window.rt.state.skills.over, Some(AgentKey("cursor".into())));
    let [x, y, _, h] = window.one("agent-cursor").rect;
    window.rt.pointer_up(x + 60.0, y + h / 2.0);
    window.settle();
    assert_eq!(
        asked(&window.rt.state),
        [(vec!["changelog".to_owned()], "cursor".into(), true)]
    );
    assert_eq!(window.rt.state.skills.over, None);
    assert_eq!(window.rt.state.page, Page::Skills, "it was no press");
}

#[test]
fn dragging_a_ticked_skill_takes_the_other_ticked_ones_along() {
    let state = scene("skills-selected");
    let all = ["accessibility-audit", "api-design", "changelog"].map(name);
    assert_eq!(state.dragged(&name("changelog")), Dragged(all.to_vec()));
    assert_eq!(state.dragged(&name("pdf")), Dragged(vec![name("pdf")]));
}

#[test]
fn a_skill_read_through_another_agent_cannot_be_taken_here() {
    let mut window = Window::open("everyday", SIZE, 1.0);
    let marks = "skill-api-design/foot/agents";
    assert!(window.within(marks, "mark-gemini_cli").disabled);
    press(&mut window, marks, "mark-gemini_cli");
    assert!(asked(&window.rt.state).is_empty());
}

#[test]
fn a_press_opens_the_details_and_escape_closes_them() {
    let mut window = Window::open("everyday", SIZE, 1.0);
    press(&mut window, "skill-changelog/body/head/what", "name");
    let title = window.one("details-title").text;
    assert_eq!(title.as_deref(), Some("changelog"));
    window.click("has-cursor");
    assert_eq!(
        asked(&window.rt.state),
        [(vec!["changelog".to_owned()], "cursor".into(), true)]
    );
    window.press(Key::Escape);
    assert_eq!(window.rt.state.skills.open, None);
}

#[test]
fn updating_does_not_start_twice() {
    let mut window = Window::open("everyday", SIZE, 1.0);
    let head = "skill-api-design/body/head";
    press(&mut window, head, "update");
    assert!(window.within(head, "update").disabled);
    let words = window.within("update-all", "label").text;
    assert_eq!(words.as_deref(), Some("Update 1 skill"));
    window.click("update-all");
    let state = &window.rt.state;
    assert_eq!(state.skills.updating, state.updates);
}

#[test]
fn what_is_gone_is_let_go_of() {
    let mut state = scene("skills-details");
    state.skills.picked = [name("api-design"), name("pdf")].into();
    let mut overview = match scene("everyday").content {
        crate::state::Content::Ready(overview) => overview,
        _ => unreachable!("the scene has content"),
    };
    overview.skills.retain(|one| one.name != name("api-design"));
    state.show(*overview);
    assert_eq!(state.skills.open, None);
    assert_eq!(state.skills.picked, [name("pdf")].into());
    assert_eq!(state.updates, [name("incident-review")].into());
}

#[test]
fn everything_stays_inside_the_window_at_any_size() {
    let sizes = [(640.0, 420.0), SIZE, (1500.0, 900.0), (2560.0, 1360.0)];
    for scene in [
        "everyday",
        "skills-details",
        "skills-crowded",
        "every-agent",
    ] {
        for size in sizes {
            let window = Window::open(scene, size, 1.0);
            let card = window.all();
            let page = window.one("skills-page").rect;
            let edge = page[0] + page[2] - 28.0;
            for part in card.iter().filter(|one| one.path.contains("skill-")) {
                let end = part.rect[0] + part.rect[2];
                assert!(
                    end <= edge + 0.5,
                    "{scene} {size:?}: {} ends at {end}",
                    part.path
                );
            }
            for row in card.iter().filter(|one| one.path.ends_with("/what")) {
                assert!(row.rect[2] >= 110.0, "{scene} {size:?}: {:?}", row.rect);
            }
        }
    }
}

#[test]
fn a_wide_window_puts_skills_side_by_side() {
    let window = Window::open("everyday", (2560.0, 1360.0), 1.0);
    let top = |skill: &str| window.one(&format!("skill-{skill}")).rect[1];
    assert_eq!(top("accessibility-audit"), top("api-design"));
    assert!(top("pdf") > top("api-design"));
    assert_eq!(skills_shown(&window).len(), 42, "all in sight at once");
}

#[test]
fn the_list_scrolls_to_its_last_skill() {
    for (scene, size) in [
        ("everyday", SIZE),
        ("skills-crowded", SIZE),
        ("everyday", (640.0, 420.0)),
    ] {
        let mut window = Window::open(scene, size, 1.0);
        let list = window.one("skill-list").rect;
        let card = window.one("skills-card").rect;
        assert!(
            list[1] + list[3] <= card[1] + card[3] + 0.5,
            "{list:?} in {card:?}"
        );
        assert!(card[1] + card[3] <= size.1, "{card:?}");
        window.rt.wheel(list[0] + 200.0, list[1] + 40.0, -100_000.0);
        window.settle();
        let last = window.one("skill-writing-tests").rect;
        assert!(
            last[1] + last[3] <= list[1] + list[3] + 0.5,
            "{last:?} in {list:?}"
        );
    }
}

#[test]
fn a_skill_that_comes_back_at_the_top_is_in_sight() {
    let mut state = scene("everyday");
    let crate::state::Content::Ready(overview) = &mut state.content else {
        unreachable!("the scene has content");
    };
    let first = overview.skills.remove(0);
    let mut window = Window::show(state, SIZE, 1.0);
    let list = window.one("skill-list").rect;
    let key = format!("skill-{}", first.name);
    window.rt.update(move |state, _| {
        let crate::state::Content::Ready(overview) = &mut state.content else {
            unreachable!("the scene has content");
        };
        overview.skills.insert(0, first);
    });
    window.settle();
    assert_eq!(window.one(&key).rect[1], list[1]);
}

#[test]
fn agents_with_one_folder_change_together() {
    let mut state = scene("everyday");
    let overview = match &mut state.content {
        crate::state::Content::Ready(overview) => overview,
        _ => panic!("the scene has skills"),
    };
    for (one, other) in [("codex", "cursor"), ("cursor", "codex")] {
        let mut agents = overview.agents.iter_mut();
        let agent = agents.find(|agent| agent.key.0 == one).unwrap();
        agent.shares_with = vec![AgentKey(other.into())];
    }
    let codex = AgentKey("codex".into());
    state.share(&[name("changelog")], &codex, false, true);
    let changelog = state.skill(&name("changelog")).unwrap();
    for agent in ["codex", "cursor"] {
        assert_eq!(state.held(changelog, &AgentKey(agent.into())), Held::No);
    }
    state.share(&[name("changelog")], &AgentKey("cursor".into()), true, true);
    let changelog = state.skill(&name("changelog")).unwrap();
    assert_eq!(state.held(changelog, &codex), Held::Yes);
}
