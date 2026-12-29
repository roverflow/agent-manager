use std::fs;
use std::path::PathBuf;

use am_agents::{ProjectPrompt, Reading, Scope};

use super::{CLAUDE, Setup, setup};
use crate::project::{is_conditional, layers};
use crate::{Digest, Disk, Error, Undo};

fn listed(path: &str) -> ProjectPrompt {
    ProjectPrompt {
        path: path.into(),
        scope: Scope::Project,
        reading: Reading::Read,
    }
}

fn project(s: &Setup) -> PathBuf {
    let project = s.home.path().join("app");
    fs::create_dir_all(&project).unwrap();
    project
}

fn save(s: &Setup, path: &str, text: &str, seen: Option<&Digest>) -> crate::Result<Undo> {
    let listing = [listed(path)];
    s.prompts
        .save_listed(&listing, &project(s), path, text, seen)
}

#[test]
fn shows_the_global_file_the_agent_reads_and_then_the_projects() {
    let mut s = setup();
    let shadow = s.home.path().join(".claude/override.md");
    s.file_of(CLAUDE).override_path = Some(shadow.clone());
    s.put(CLAUDE, "Global");
    let project = project(&s);
    fs::create_dir_all(project.join(".claude/rules")).unwrap();
    fs::write(project.join("CLAUDE.md"), "Project").unwrap();
    let rule = "---\npaths:\n  - src/**\n---\nOnly there";
    fs::write(project.join(".claude/rules/api.md"), rule).unwrap();
    let listing = || {
        ["CLAUDE.md", ".claude/rules/api.md", "CLAUDE.local.md"]
            .map(listed)
            .into()
    };

    let read = layers(s.agent(CLAUDE), listing(), &project).unwrap();
    assert_eq!(read.global.unwrap().disk.text(), Some("Global"));
    let files: Vec<_> = read
        .files
        .iter()
        .map(|f| (f.layer.disk.text(), f.conditional, f.layer.disk.size()))
        .collect();
    assert_eq!(
        files,
        [
            (Some("Project"), false, Some(7)),
            (Some(rule), true, Some(36)),
            (None, false, None),
        ]
    );
    assert_eq!(read.files[2].layer.disk, Disk::Missing);

    fs::write(&shadow, "Wins").unwrap();
    let read = layers(s.agent(CLAUDE), listing(), &project).unwrap();
    assert_eq!(read.global.unwrap().path, shadow);
    assert_eq!(layers(s.agent(CLAUDE), Vec::new(), &project), None);
}

#[test]
fn saving_needs_what_was_seen_and_can_be_undone() {
    let s = setup();
    let file = project(&s).join("AGENTS.md");

    let created = save(&s, "AGENTS.md", "One\n", None).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "One\n");
    for seen in [None, Some(Digest::of(b"Zero"))] {
        let saved = save(&s, "AGENTS.md", "Two\n", seen.as_ref());
        assert!(matches!(saved, Err(Error::Changed(_))));
    }
    let edited = save(&s, "AGENTS.md", "Two\n", Some(&Digest::of(b"One\n"))).unwrap();
    let kept = s.prompts.snapshots(&file).unwrap();
    assert_eq!(s.prompts.read_snapshot(&kept[0]).unwrap(), "One\n");

    assert!(s.prompts.undo(created.clone()).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "Two\n");
    s.prompts.undo(edited).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "One\n");
    s.prompts.undo(created).unwrap();
    assert!(!file.exists());
}

#[test]
fn only_listed_files_are_saved() {
    let s = setup();
    let project = project(&s);
    let listing = [listed("AGENTS.md")];
    for path in ["README.md", "../AGENTS.md", ""] {
        let saved = s.prompts.save_listed(&listing, &project, path, "x", None);
        assert!(matches!(saved, Err(Error::NotInProject(_))), "{path}");
    }
    for path in ["../out.md", "/tmp/out.md", ""] {
        let saved = save(&s, path, "x", None);
        assert!(matches!(saved, Err(Error::NotInProject(_))), "{path}");
    }
    assert!(!s.home.path().join("out.md").exists());
}

#[cfg(unix)]
#[test]
fn a_link_cannot_lead_a_save_out_of_the_project() {
    use std::os::unix::fs::symlink;
    let s = setup();
    let project = project(&s);
    let outside = s.home.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("notes.md"), "mine").unwrap();
    symlink(&outside, project.join("rules")).unwrap();
    symlink(outside.join("notes.md"), project.join("linked.md")).unwrap();
    symlink(outside.join("nothing.md"), project.join("dangling.md")).unwrap();
    let seen = Digest::of(b"mine");

    for (path, seen) in [
        ("rules/notes.md", Some(&seen)),
        ("rules/new.md", None),
        ("linked.md", Some(&seen)),
        ("dangling.md", None),
    ] {
        let saved = save(&s, path, "x", seen);
        assert!(matches!(saved, Err(Error::NotInProject(_))), "{path}");
    }
    assert_eq!(
        fs::read_to_string(outside.join("notes.md")).unwrap(),
        "mine"
    );
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);

    fs::write(project.join("AGENTS.md"), "in").unwrap();
    symlink("AGENTS.md", project.join("CLAUDE.md")).unwrap();
    save(&s, "CLAUDE.md", "still in", Some(&Digest::of(b"in"))).unwrap();
    assert_eq!(
        fs::read_to_string(project.join("AGENTS.md")).unwrap(),
        "still in"
    );
}

#[test]
fn a_project_file_keeps_its_line_endings() {
    let s = setup();
    let file = project(&s).join("AGENTS.md");
    for (before, after) in [
        ("One\r\nTwo\r\n", "One\r\nThree\r\n"),
        ("One\nTwo\n", "One\nThree\n"),
        ("One\r\nTwo\nTwo\n", "One\nThree\n"),
        ("One", "One\nThree\n"),
    ] {
        fs::write(&file, before).unwrap();
        let seen = Digest::of(before.as_bytes());
        save(&s, "AGENTS.md", "One\nThree\n", Some(&seen)).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), after);
    }
}

#[test]
fn front_matter_makes_a_rule_conditional() {
    for (text, conditional) in [
        ("# paths: none", false),
        ("---\npaths: src/**\n---\nx", true),
        ("---\nglobs: '*.ts'\nalwaysApply: false\n---\nx", true),
        ("---\nglobs: '*.ts'\nalwaysApply: true\n---\nx", false),
        ("---\ndescription: a\nalwaysApply: false\n---\nx", true),
        ("---\napplyTo: \"**\"\n---\nx", false),
        ("---\napplyTo: \"**/*.py\"\n---\nx", true),
        ("---\ndescription: a\n---\npaths: x", false),
    ] {
        assert_eq!(is_conditional(text), conditional, "{text}");
    }
}
