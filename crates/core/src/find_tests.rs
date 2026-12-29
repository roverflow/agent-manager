use std::path::Path;

use am_deploy::{Reason, State};
use am_library::Error as LibraryError;
use am_sources::{Cancel, Error as SourcesError, ParseError};

use super::{Home, add, key, name};
use crate::Error;
use crate::find::{Asked, understand};

fn manifest(name: &str) -> String {
    format!("---\nname: {name}\ndescription: Does {name}\n---\n")
}

#[test]
fn skills_from_several_places_are_added_and_given_in_one_go() {
    let home = Home::new();
    let app = home.app();
    add(&app, &home, "notes");
    for skill in ["pdf", "Notes"] {
        home.write(&format!("one/{skill}/SKILL.md"), &manifest(skill));
    }
    home.write("two/mail/SKILL.md", &manifest("mail"));
    home.write(".claude/skills/mail/SKILL.md", "the user's own");

    let text = format!(
        "~/one\n\n  {}\nnot a place\n~/one\n~/gone\n",
        home.path("two").display()
    );
    let finds = app.find(&text, &Cancel::new());
    let names: Vec<_> = finds.skills.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Notes", "pdf", "mail"]);
    let known = finds
        .skills
        .iter()
        .map(|find| app.overview().unwrap().has(&find.name));
    assert_eq!(known.collect::<Vec<_>>(), [true, false, false]);
    assert_eq!(finds.skills[1].about.as_deref(), Some("Does pdf"));
    let problems: Vec<_> = finds
        .problems
        .iter()
        .map(|(line, _)| line.as_str())
        .collect();
    assert_eq!(problems, ["not a place", "~/gone"]);

    let agents = [key("claude_code"), key("cursor")];
    let added = app.add(&finds.skills, &agents, &Cancel::new()).unwrap();
    assert_eq!(added.skills, [name("pdf"), name("mail")]);
    assert!(matches!(
        added.failed.as_slice(),
        [(_, Error::Library(LibraryError::Exists(_)))]
    ));
    let [kept] = added.kept.as_slice() else {
        panic!("{:?}", added.kept);
    };
    assert_eq!(kept.path, home.path(".claude/skills/mail"));
    assert_eq!(kept.reason, Reason::Foreign);
    assert_eq!(home.read(".claude/skills/mail/SKILL.md"), "the user's own");

    let survey = app.survey(None).unwrap();
    let linked = |dir: &str, skill: &str| {
        let folder = survey
            .folders()
            .iter()
            .find(|folder| folder.place.dir == home.path(dir));
        let state = folder.unwrap().get(Path::new(skill));
        assert_eq!(state, Some(&State::Linked(name(skill))), "{dir}/{skill}");
    };
    linked(".claude/skills", "pdf");
    linked(".cursor/skills", "pdf");
    linked(".cursor/skills", "mail");
}

#[test]
fn nothing_changes_when_adding_is_cancelled() {
    let home = Home::new();
    let app = home.app();
    home.write("one/pdf/SKILL.md", &manifest("pdf"));
    let finds = app.find("~/one", &Cancel::new());
    let cancel = Cancel::new();
    cancel.cancel();
    let result = app.add(&finds.skills, &[key("cursor")], &cancel);
    assert!(matches!(
        result,
        Err(Error::Sources(SourcesError::Cancelled))
    ));
    assert_eq!(app.overview().unwrap().names.len(), 0);
}

#[test]
fn text_is_searched_for_only_when_no_line_is_a_place() {
    let home = Home::new();
    let read = |text: &str| understand(text, &home.path(""));
    assert_eq!(read("pdf forms"), Asked::Words("pdf forms".into()));
    assert_eq!(read(" pdf \n\nforms\n"), Asked::Words("pdf forms".into()));
    let Asked::Places(places) = read("pdf\nanthropics/skills") else {
        panic!("one of them is a place");
    };
    assert!(matches!(places[0].1, Err(ParseError::Unrecognised(_))));
    assert!(places[1].1.is_ok());
    assert!(
        matches!(read("~/typo"), Asked::Places(_)),
        "a wrong path is not a search"
    );
}
