use std::fs;

use am_deploy::{How, Reason};
use am_sources::Cancel;

use super::{Home, add, deploy, key, name};
use crate::{App, Did, Error, Has, Past, SkillOverview};

fn skill(app: &App, wanted: &str) -> SkillOverview {
    let skills = app.overview().unwrap().skills;
    let mut skills = skills.into_iter();
    skills.find(|one| one.name == name(wanted)).unwrap()
}

fn holders(app: &App, wanted: &str) -> Vec<String> {
    let skill = skill(app, wanted);
    skill.agents.into_keys().map(|agent| agent.0).collect()
}

fn latest(app: &App) -> Past {
    app.overview().unwrap().history.unwrap().remove(0)
}

#[test]
fn giving_and_taking_change_only_the_chosen_agents() {
    let home = Home::new();
    let app = home.app();
    for one in ["mail", "pdf", "notes"] {
        add(&app, &home, one);
    }
    let both = [key("claude_code"), key("cursor")];
    let given = app.give(&[name("mail"), name("pdf")], &both).unwrap();
    assert_eq!(given.skills, [name("mail"), name("pdf")]);
    assert_eq!(given.agents, both);
    assert_eq!(holders(&app, "pdf"), ["claude_code", "cursor"]);
    assert!(holders(&app, "notes").is_empty());
    assert_eq!(home.read(".cursor/skills/pdf/SKILL.md"), "pdf");

    let taken = app.take(&[name("pdf")], &[key("cursor")]).unwrap();
    assert_eq!(
        (&taken.skills[..], &taken.agents[..]),
        (&[name("pdf")][..], &[key("cursor")][..])
    );
    assert_eq!(holders(&app, "pdf"), ["claude_code"]);
    assert_eq!(holders(&app, "mail"), ["claude_code", "cursor"]);
    assert_eq!(skill(&app, "pdf").files, Some(1), "the library keeps it");
}

#[test]
fn giving_twice_is_no_second_action() {
    let home = Home::new();
    let app = home.app();
    add(&app, &home, "pdf");
    app.give(&[name("pdf")], &[key("cursor")]).unwrap();
    let again = app.give(&[name("pdf")], &[key("cursor")]).unwrap();
    assert!(again.skills.is_empty() && again.action.is_none());
    let taken = app.take(&[name("pdf")], &[key("claude_code")]).unwrap();
    assert!(taken.skills.is_empty() && taken.action.is_none());
    assert_eq!(app.overview().unwrap().history.unwrap().len(), 1);
}

#[test]
fn each_way_is_undone_also_after_a_restart() {
    let home = Home::new();
    let app = home.app();
    add(&app, &home, "pdf");
    deploy(&app, None, "pdf", &["claude_code"], How::Link);
    let both = [key("claude_code"), key("cursor")];
    let given = app.give(&[name("pdf")], &both).unwrap();
    assert_eq!(given.agents, [key("cursor")], "the other one had it");

    let app = home.app();
    assert_eq!((latest(&app).did, latest(&app).undoable), (Did::Given, 1));
    let undo = app.undo(given.action.unwrap()).unwrap();
    assert_eq!(
        (undo.did, &undo.skills[..]),
        (Did::Taken, &[name("pdf")][..])
    );
    assert_eq!(holders(&app, "pdf"), ["claude_code"]);

    let app = home.app();
    assert!(matches!(
        app.undo(given.action.unwrap()),
        Err(Error::NothingToUndo)
    ));
    let undo = app.undo(latest(&app).id).unwrap();
    assert_eq!(undo.did, Did::Given);
    assert_eq!(holders(&app, "pdf"), ["claude_code", "cursor"]);
}

#[test]
fn a_skill_of_the_agents_own_is_never_replaced_or_taken() {
    let home = Home::new();
    let app = home.app();
    add(&app, &home, "pdf");
    home.write(".claude/skills/pdf/SKILL.md", "mine");
    let given = app
        .give(&[name("pdf")], &[key("claude_code"), key("cursor")])
        .unwrap();
    assert_eq!(given.agents, [key("cursor")]);
    assert_eq!(given.kept.len(), 1);
    assert_eq!(given.kept[0].reason, Reason::Foreign);
    let taken = app.take(&[name("pdf")], &[key("claude_code")]).unwrap();
    assert!(taken.skills.is_empty());
    assert_eq!(home.read(".claude/skills/pdf/SKILL.md"), "mine");
    assert_eq!(holders(&app, "pdf"), ["cursor"]);
}

#[test]
fn an_edited_copy_that_is_taken_comes_back_with_the_edits() {
    let home = Home::new();
    let app = home.app();
    add(&app, &home, "pdf");
    deploy(&app, None, "pdf", &["cursor"], How::Copy);
    home.write(".cursor/skills/pdf/SKILL.md", "edited");
    let taken = app.take(&[name("pdf")], &[key("cursor")]).unwrap();
    assert_eq!(taken.edited, [home.path(".cursor/skills/pdf")]);
    assert!(!home.path(".cursor/skills/pdf").exists());
    app.undo(taken.action.unwrap()).unwrap();
    assert_eq!(home.read(".cursor/skills/pdf/SKILL.md"), "edited");
}

#[test]
fn agents_that_read_one_folder_change_together() {
    let home = Home::new();
    for agent in [".cline", ".warp", ".codex", ".agents/skills"] {
        fs::create_dir_all(home.path(agent)).unwrap();
    }
    let app = home.app();
    add(&app, &home, "pdf");
    let mut given = app.give(&[name("pdf")], &[key("cline")]).unwrap();
    given.agents.sort();
    assert_eq!(given.agents, [key("cline"), key("codex"), key("warp")]);
    let agents = skill(&app, "pdf").agents;
    assert_eq!(agents[&key("warp")], Has::Own);
    let Has::Through(mut owners) = agents[&key("codex")].clone() else {
        panic!("codex only reads that folder");
    };
    owners.sort();
    assert_eq!(owners, [key("cline"), key("warp")]);

    let nothing = app.take(&[name("pdf")], &[key("codex")]).unwrap();
    assert!(nothing.skills.is_empty(), "it is not codex's to take from");
    app.take(&[name("pdf")], &[key("warp")]).unwrap();
    assert!(holders(&app, "pdf").is_empty());
}

#[test]
fn undoing_leaves_alone_what_came_to_the_same_place_later() {
    let home = Home::new();
    let app = home.app();
    add(&app, &home, "pdf");
    let given = app.give(&[name("pdf")], &[key("cursor")]).unwrap();
    let taken = app.take(&[name("pdf")], &[key("cursor")]).unwrap();
    home.write(".cursor/skills/pdf/SKILL.md", "mine");
    assert_eq!(latest(&app).undoable, 0, "the place is taken");
    for action in [given.action, taken.action] {
        let undone = app.undo(action.unwrap());
        assert!(undone.is_err() || undone.unwrap().skills.is_empty());
    }
    assert_eq!(home.read(".cursor/skills/pdf/SKILL.md"), "mine");
}

#[test]
fn a_skill_says_what_it_is_for_and_where_it_is_from() {
    let home = Home::new();
    let app = home.app();
    home.write(
        "from/pdf/SKILL.md",
        "---\nname: pdf\ndescription: Fills in forms\n---\n",
    );
    home.write("from/pdf/extra.txt", "more");
    let finds = app.find("~/from", &Cancel::new());
    app.add(&finds.skills, &[], &Cancel::new()).unwrap();
    let pdf = skill(&app, "pdf");
    assert_eq!((pdf.about.as_str(), pdf.files), ("Fills in forms", Some(2)));
    assert_eq!((pdf.from, pdf.page), (None, None));
    assert_eq!(
        pdf.dir,
        home.dir.path().join(".agent-manager/library/skills/pdf")
    );

    fs::remove_dir_all(&pdf.dir).unwrap();
    assert_eq!(skill(&home.app(), "pdf").files, None);
}
