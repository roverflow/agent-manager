use std::fs;

use am_library::Error as LibraryError;
use am_sources::Cancel;

use super::{Home, add, key, name};
use crate::{ActionId, App, Did, Error, Past};

fn past(app: &App) -> Vec<Past> {
    app.overview().unwrap().history.unwrap()
}

fn did(app: &App) -> Vec<(Did, usize)> {
    past(app)
        .iter()
        .map(|one| (one.did, one.undoable))
        .collect()
}

fn add_from_folder(app: &App, home: &Home, skills: &[&str]) -> ActionId {
    for skill in skills {
        home.write(&format!("from/{skill}/SKILL.md"), skill);
    }
    let finds = app.find("~/from", &Cancel::new());
    let agents = [key("claude_code"), key("cursor")];
    let added = app.add(&finds.skills, &agents, &Cancel::new()).unwrap();
    assert_eq!(added.skills.len(), skills.len());
    added.action.unwrap()
}

#[test]
fn an_addition_is_undone_and_put_back_also_after_a_restart() {
    let home = Home::new();
    let app = home.app();
    let id = add_from_folder(&app, &home, &["mail", "pdf"]);
    let [added] = &past(&app)[..] else {
        panic!("one action");
    };
    assert_eq!((added.id, added.did, added.undoable), (id, Did::Added, 2));
    assert_eq!(added.skills, [name("mail"), name("pdf")]);
    assert_eq!(added.agents, [key("claude_code"), key("cursor")]);

    let app = home.app();
    let undo = app.undo(id).unwrap();
    assert_eq!((undo.did, undo.skills.len()), (Did::Removed, 2));
    assert!(app.overview().unwrap().names.is_empty());
    assert!(!home.path(".claude/skills/pdf").exists());
    assert_eq!(did(&app), [(Did::Removed, 2), (Did::Added, 0)]);
    assert!(matches!(app.undo(id), Err(Error::NothingToUndo)));

    let app = home.app();
    let removal = past(&app)[0].id;
    let undo = app.undo(removal).unwrap();
    assert_eq!(undo.did, Did::PutBack);
    assert!(undo.failed.is_empty() && undo.missing.is_empty());
    assert_eq!(home.read(".claude/skills/pdf/SKILL.md"), "pdf");
    assert_eq!(home.read(".cursor/skills/mail/SKILL.md"), "mail");
    assert_eq!(
        did(&app),
        [(Did::PutBack, 0), (Did::Removed, 0), (Did::Added, 2)]
    );
}

#[test]
fn undoing_leaves_another_skill_that_got_the_name_later() {
    let home = Home::new();
    let app = home.app();
    let id = add_from_folder(&app, &home, &["mail", "pdf"]);
    app.remove(&[name("pdf")], false).unwrap();
    add(&app, &home, "pdf");
    let undo = app.undo(id).unwrap();
    assert_eq!(undo.skills, [name("mail")]);
    assert_eq!(app.overview().unwrap().names, ["pdf".to_owned()].into());

    let gone = past(&app)
        .into_iter()
        .find(|one| one.did == Did::Removed && one.skills == [name("pdf")]);
    let gone = gone.unwrap();
    assert_eq!(gone.undoable, 0, "the name is taken");
}

#[test]
fn undoing_part_of_a_removal_leaves_the_rest_alone() {
    let home = Home::new();
    let app = home.app();
    let id = add_from_folder(&app, &home, &["mail", "pdf"]);
    app.undo(id).unwrap();
    add(&app, &home, "pdf");
    let undo = app.undo(past(&app)[0].id).unwrap();
    assert_eq!(undo.skills, [name("mail")]);
    assert!(undo.missing.is_empty(), "{:?}", undo.missing);
    assert!(home.path(".claude/skills/mail").exists());
    assert!(!home.path(".claude/skills/pdf").exists());
}

#[test]
fn undoing_an_import_gives_agents_their_own_files_back() {
    let home = Home::new();
    home.write(".claude/skills/own/SKILL.md", "mine");
    let app = home.app();
    app.adopt_all().unwrap();
    assert!(home.path(".claude/skills/own").is_symlink());
    let [imported] = &past(&app)[..] else {
        panic!("one action");
    };
    assert_eq!((imported.did, imported.undoable), (Did::Imported, 1));
    let undo = app.undo(imported.id).unwrap();
    assert!(undo.missing.is_empty(), "{:?}", undo.missing);
    assert!(!home.path(".claude/skills/own").is_symlink());
    assert_eq!(home.read(".claude/skills/own/SKILL.md"), "mine");
}

#[cfg(unix)]
#[test]
fn undoing_an_import_gives_agents_their_own_links_back() {
    let home = Home::new();
    home.write("shared/pdf/SKILL.md", "pdf");
    fs::create_dir_all(home.path(".claude/skills")).unwrap();
    let link = home.path(".claude/skills/pdf");
    std::os::unix::fs::symlink(home.path("shared/pdf"), &link).unwrap();
    let app = home.app();

    let id = app.adopt_all().unwrap().action.unwrap();
    assert_ne!(fs::read_link(&link).unwrap(), home.path("shared/pdf"));
    let undo = app.undo(id).unwrap();
    assert!(undo.missing.is_empty(), "{:?}", undo.missing);
    assert_eq!(fs::read_link(&link).unwrap(), home.path("shared/pdf"));
    assert_eq!(app.overview().unwrap().importable, 1);
}

#[test]
fn an_edited_copy_stops_an_undo_before_anything_changes() {
    let home = Home::new();
    let app = home.app();
    app.edit_settings(|settings| settings.copy = true).unwrap();
    let id = add_from_folder(&app, &home, &["pdf"]);
    home.write(".claude/skills/pdf/SKILL.md", "edited by the user");
    assert!(matches!(app.undo(id), Err(Error::Deploy(_))));
    assert_eq!(did(&app), [(Did::Added, 1)]);
    assert_eq!(
        home.read(".claude/skills/pdf/SKILL.md"),
        "edited by the user"
    );
}

#[test]
fn a_damaged_history_is_set_aside_and_does_not_lock_the_app() {
    let home = Home::new();
    home.write(".agent-manager/device/history.json", "{oops");
    let app = home.app();
    assert!(past(&app).is_empty());
    assert_eq!(
        home.read(".agent-manager/device/history.damaged.json"),
        "{oops"
    );
    add_from_folder(&app, &home, &["pdf"]);
    assert_eq!(did(&app), [(Did::Added, 1)]);
    let missing = app.remove(&[name("gone")], false);
    assert!(matches!(
        missing,
        Err(Error::Library(LibraryError::NoSkill(_)))
    ));
    assert_eq!(past(&app).len(), 1, "what failed is not an action");
}
