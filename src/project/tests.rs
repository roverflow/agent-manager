use std::path::PathBuf;

use am_core::agents::AgentKey;
use am_core::library::SkillName;
use am_core::prompts::Disk;
use am_core::storage::Digest;
use rune::{Key, KeyEvent, Mods};

use crate::project::{LayerChoice, ProjectLoad, ProjectTab, SkillFilter};
use crate::state::{Page, State};
use crate::tests::{Window, scene};

#[test]
fn project_skills_filter_inspect_toggle_and_add_from_library() {
    let mut window = Window::open("project-skills", (1100.0, 720.0), 1.0);
    assert_eq!(window.rt.state.project.tab, ProjectTab::Skills);

    window.click("project-filter-local");
    assert_eq!(window.rt.state.project.filter, SkillFilter::ProjectOnly);
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("project-skill-deploy-checks"))
    );
    assert!(
        window
            .all()
            .iter()
            .all(|el| el.key.as_deref() != Some("project-skill-api-design"))
    );

    window.click("project-filter-all");
    window.click("project-skill-api-design");
    assert_eq!(
        window.rt.state.project.open_skill.as_deref(),
        Some("api-design")
    );
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("project-skill-inspector"))
    );

    window.click("inspector-toggle-cursor");
    let has_cursor = window
        .rt
        .state
        .project
        .detail()
        .unwrap()
        .skills
        .iter()
        .find(|s| s.name == "api-design")
        .unwrap()
        .states
        .contains_key(&AgentKey("cursor".into()));
    assert!(has_cursor);

    window.press(Key::Escape);
    window.settle();
    assert!(window.rt.state.project.open_skill.is_none());

    window.click("project-add-skills");
    assert!(window.rt.state.project.adding);
    window.click("pick-library-changelog");
    window.click("confirm-add-project-skills");
    assert!(!window.rt.state.project.adding);
    assert!(
        window
            .rt
            .state
            .project
            .detail()
            .unwrap()
            .skills
            .iter()
            .any(|s| s.name == "changelog")
    );
}

#[test]
fn project_instructions_edit_save_create_and_conflict_diff() {
    let mut window = Window::open("project-instructions", (1100.0, 720.0), 1.0);
    assert_eq!(window.rt.state.project.tab, ProjectTab::Instructions);
    assert_eq!(
        window.rt.state.project.prompt_layer,
        Some(LayerChoice::File("CLAUDE.md".into()))
    );

    window.click("project-prompt-editor");
    window.rt.key(KeyEvent {
        key: Key::Text("\n- Always check clippy.".into()),
        mods: Mods::NONE,
    });
    window.settle();
    assert!(
        window
            .rt
            .state
            .project
            .prompt_draft
            .as_ref()
            .unwrap()
            .dirty()
    );

    window.rt.key(KeyEvent {
        key: Key::Command('s'),
        mods: Mods::CMD,
    });
    window.settle();
    assert!(
        !window
            .rt
            .state
            .project
            .prompt_draft
            .as_ref()
            .unwrap()
            .dirty()
    );
    assert!(
        window
            .rt
            .state
            .outcome
            .as_ref()
            .is_some_and(|o| o.text.contains("CLAUDE.md"))
    );

    window.click("layer-CLAUDE.local.md");
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("create-project-prompt"))
    );
    window.click("create-project-prompt");
    assert!(window.rt.state.project.prompt_draft.is_some());

    window.click("prompt-agent-codex");
    assert_eq!(
        window.rt.state.project.prompt_agent,
        Some(AgentKey("codex".into()))
    );
    assert_eq!(
        window.rt.state.project.prompt_layer,
        Some(LayerChoice::File("AGENTS.md".into()))
    );

    if let ProjectLoad::Ready(detail) = &mut window.rt.state.project.load {
        let agents_md = detail.prompts[1]
            .layers
            .files
            .iter_mut()
            .find(|f| f.relative_path == "AGENTS.md")
            .unwrap();
        let outside = "Changed outside.\n".to_owned();
        agents_md.layer.disk = Disk::Text {
            digest: Digest::of(outside.as_bytes()),
            text: outside,
        };
    }
    window.click("project-mode-preview");
    assert!(
        window
            .all()
            .iter()
            .any(|el| el.key.as_deref() == Some("project-prompt-conflict"))
    );
}

#[test]
fn skill_dropped_on_project_in_sidebar_adds_it_without_navigating() {
    let mut window = Window::open("everyday", (1100.0, 720.0), 1.0);
    let target_key = "project-:home:sam:code:api-server";
    let [x, y, _, h] = window.one("skill-changelog").rect;
    let (x, y) = (x + 120.0, y + h / 2.0);
    let [to_x, to_y, _, to_h] = window.one(target_key).rect;
    window.rt.pointer_down(x, y);
    for step in 1..=10u8 {
        let part = f32::from(step) / 10.0;
        let (tx, ty) = (to_x + 60.0, to_y + to_h / 2.0);
        window
            .rt
            .pointer_move(x + (tx - x) * part, y + (ty - y) * part);
        window.step();
    }
    assert_eq!(
        window.rt.state.skills.over_project,
        Some(PathBuf::from("/home/sam/code/api-server"))
    );
    window.rt.pointer_up(to_x + 60.0, to_y + to_h / 2.0);
    window.settle();
    assert_eq!(window.rt.state.skills.over_project, None);
    assert_eq!(window.rt.state.page, Page::Skills);
    assert!(
        window
            .rt
            .state
            .outcome
            .as_ref()
            .is_some_and(|o| o.text.contains("api-server"))
    );
}

#[test]
fn project_screens_stay_inside_window_at_every_size() {
    for (name, size) in [
        ("project-skills", (640.0, 420.0)),
        ("project-skills", (1100.0, 720.0)),
        ("project-skills", (2560.0, 1360.0)),
        ("project-add", (640.0, 420.0)),
        ("project-add", (1100.0, 720.0)),
        ("project-instructions", (640.0, 420.0)),
        ("project-instructions", (1100.0, 720.0)),
        ("project-missing", (1100.0, 720.0)),
    ] {
        let window = Window::open(name, size, 1.0);
        let page = window.one("project-page").rect;
        assert!(
            page[0] + page[2] <= size.0 + 0.5,
            "{name} at {size:?}: project page overflows right edge"
        );
    }
}

#[test]
fn only_copies_without_edits_are_offered_for_an_update() {
    let mut state = scene("project-skills");
    let window = Window::open("project-skills", (1100.0, 720.0), 1.0);
    let label = window.within("refresh-project-copies", "label").text;
    assert_eq!(label.as_deref(), Some("Update 1 copy"));
    let ProjectLoad::Ready(detail) = &mut state.project.load else {
        panic!("the scene has a project");
    };
    for state in detail
        .skills
        .iter_mut()
        .flat_map(|one| one.states.values_mut())
    {
        if let am_core::ProjectSkillState::Copied { edited, .. } = state {
            *edited = true;
        }
    }
    let window = Window::show(state, (1100.0, 720.0), 1.0);
    let mut all = window.all().into_iter();
    assert!(all.all(|one| one.key.as_deref() != Some("refresh-project-copies")));
    window.one("project-filter-outdated");
}

#[test]
fn a_press_while_another_is_carried_out_waits_for_it() {
    let mut state = scene("project-skills");
    let press = |state: &mut State, skill: &str| {
        let skills = vec![SkillName::new(skill).unwrap()];
        let agents = vec![AgentKey("cursor".into())];
        state.run_project_share("/p".into(), skills, agents, "Cursor".into(), true, true);
    };
    press(&mut state, "api-design");
    press(&mut state, "changelog");
    assert!(state.project.busy);
    assert_eq!(state.project.waiting.len(), 1);
    state.project.busy = false;
    state.next_project_share();
    assert!(state.project.busy && state.project.waiting.is_empty());
}
