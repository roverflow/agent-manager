use std::fs;
use std::path::Path;

use am_library::{Catalog, Library, NewSkill, Preset, SkillName, Source};
use tempfile::{TempDir, tempdir};

use super::{Backup, Choice, Connection, Error};

fn git(dir: &Path, args: &[&str]) -> String {
    let mut cmd = Vec::new();
    if args.first() == Some(&"commit") {
        cmd.extend([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.org",
        ]);
    }
    cmd.extend_from_slice(args);
    super::git::Git::new(dir.to_owned()).run(&cmd).unwrap()
}

struct Pair {
    root: TempDir,
    a: Library,
    b: Library,
}

impl Pair {
    fn new() -> Self {
        let root = tempdir().unwrap();
        git(root.path(), &["init", "--bare", "-b", "main", "remote"]);
        let a = Library::open(&root.path().join("a")).unwrap();
        let b = Library::open(&root.path().join("b")).unwrap();
        Self { root, a, b }
    }

    fn url(&self) -> String {
        self.root.path().join("remote").to_str().unwrap().to_owned()
    }

    fn connect(&self) {
        Backup::new(&self.a).connect(&self.url()).unwrap();
        Backup::new(&self.b).connect(&self.url()).unwrap();
    }
}

fn name(s: &str) -> SkillName {
    SkillName::new(s).unwrap()
}

fn add(lib: &Library, s: &str) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("SKILL.md"), s).unwrap();
    let skill = NewSkill {
        name: name(s),
        staged: lib.stage(dir.path()).unwrap(),
        source: Source::Local,
    };
    lib.add(vec![skill]).unwrap().pop().unwrap().unwrap();
}

fn edit(lib: &Library, f: impl FnOnce(&mut Catalog)) {
    lib.edit(|c| {
        f(c);
        Ok::<_, am_library::Error>(())
    })
    .unwrap();
}

fn read(lib: &Library, s: &str) -> String {
    fs::read_to_string(lib.skill_dir(&name(s)).join("SKILL.md")).unwrap()
}

fn change(lib: &Library, s: &str, text: &str) {
    fs::write(lib.skill_dir(&name(s)).join("SKILL.md"), text).unwrap();
}

#[test]
fn history_includes_unsaved_edits_before_restore() {
    let p = Pair::new();
    let a = Backup::new(&p.a);
    assert_eq!(a.status().unwrap().connection, Connection::NotSetUp);
    add(&p.a, "one");
    let first = a.save("first").unwrap().unwrap();
    assert_eq!(first.message, "first");
    assert_eq!(a.status().unwrap().connection, Connection::Local);
    fs::write(p.a.backup_dir().join(".draft.tmp"), "work").unwrap();
    assert!(a.save("no change").unwrap().is_none());
    change(&p.a, "one", "unsaved");
    edit(&p.a, |c| {
        c.skills.get_mut(&name("one")).unwrap().note = "new".into()
    });
    assert!(a.status().unwrap().uncommitted);
    a.restore(&first.id).unwrap();
    assert_eq!(read(&p.a, "one"), "one");
    let history = a.versions(2).unwrap();
    assert_eq!(history.len(), 2);
    a.restore(&history[1].id).unwrap();
    assert_eq!(read(&p.a, "one"), "unsaved");
    assert_eq!(
        p.a.snapshot().skill(&name("one")).unwrap().record.note,
        "new"
    );
    assert!(!a.status().unwrap().uncommitted);
}

#[test]
fn first_connect_uploads_or_restores_and_disconnected_history_stays_local() {
    let p = Pair::new();
    add(&p.a, "one");
    fs::write(p.a.backup_dir().join("prompts.json"), r#"{"text":"hi"}"#).unwrap();
    p.connect();
    assert_eq!(read(&p.b, "one"), "one");
    assert_eq!(
        fs::read(p.b.backup_dir().join("prompts.json")).unwrap(),
        br#"{"text":"hi"}"#
    );
    let a = Backup::new(&p.a);
    let b = Backup::new(&p.b);
    add(&p.a, "two");
    add(&p.b, "three");
    b.save("three").unwrap();
    assert_eq!(b.status().unwrap().ahead, 1);
    assert_eq!(a.sync().unwrap().sent, [name("two")]);
    let result = b.sync().unwrap();
    assert_eq!(result.received, [name("two")]);
    assert_eq!(result.sent, [name("three")]);
    a.sync().unwrap();
    assert_eq!(read(&p.a, "three"), "three");
    let status = b.status().unwrap();
    assert_eq!(status.connection, Connection::Connected(p.url()));
    assert!(status.last_sync.is_some());
    assert_eq!(
        (status.ahead, status.behind, status.uncommitted),
        (0, 0, false)
    );
    b.disconnect().unwrap();
    assert!(matches!(b.sync(), Err(Error::Disconnected)));
    assert_eq!(b.status().unwrap().connection, Connection::Local);
    assert!(!b.versions(1).unwrap().is_empty());
}

#[test]
fn independent_roots_merge_tags_presets_and_delete_versus_edit() {
    let p = Pair::new();
    add(&p.a, "a");
    add(&p.b, "b");
    edit(&p.a, |c| {
        c.skills
            .get_mut(&name("a"))
            .unwrap()
            .tags
            .insert("old".into());
    });
    p.connect();
    assert_eq!(read(&p.b, "a"), "a");
    let a = Backup::new(&p.a);
    let b = Backup::new(&p.b);
    a.sync().unwrap();
    for (lib, tag) in [(&p.a, "red"), (&p.b, "green")] {
        edit(lib, |c| {
            let tags = &mut c.skills.get_mut(&name("a")).unwrap().tags;
            tags.insert(tag.into());
            if tag == "red" {
                tags.remove("old");
            }
            c.presets.push(Preset {
                name: tag.into(),
                skills: vec![name("a")],
            });
        });
    }
    p.a.remove(&[name("b")]).unwrap();
    change(&p.b, "b", "kept");
    a.sync().unwrap();
    assert!(b.sync().unwrap().conflicts.is_empty());
    a.sync().unwrap();
    assert_eq!(read(&p.a, "b"), "kept");
    let snapshot = p.a.snapshot();
    assert_eq!(snapshot.presets.len(), 2);
    assert_eq!(
        snapshot.skill(&name("a")).unwrap().record.tags,
        ["red".into(), "green".into()].into()
    );
    assert_eq!(snapshot, p.b.snapshot());
    assert!(!a.status().unwrap().uncommitted);
}

#[test]
fn pending_versions_survive_sync_and_all_three_choices_work() {
    let p = Pair::new();
    for n in ["one skill", "two", "three", "three-2"] {
        add(&p.a, n);
    }
    p.connect();
    let a = Backup::new(&p.a);
    let b = Backup::new(&p.b);
    for n in ["one skill", "two", "three"] {
        change(&p.a, n, "remote");
        change(&p.b, n, "local");
    }
    add(&p.a, "other");
    a.sync().unwrap();
    assert_eq!(b.sync().unwrap().conflicts.len(), 3);
    assert_eq!(read(&p.b, "other"), "other");
    assert_eq!(read(&p.b, "one skill"), "local");
    b.sync().unwrap();
    let reopened = Library::open(&p.root.path().join("b")).unwrap();
    let b = Backup::new(&reopened);
    assert_eq!(b.conflicts().unwrap().len(), 3);
    b.resolve(&name("one skill"), Choice::Ours).unwrap();
    b.resolve(&name("two"), Choice::Theirs).unwrap();
    b.resolve(&name("three"), Choice::Both).unwrap();
    assert!(b.conflicts().unwrap().is_empty());
    b.sync().unwrap();
    a.sync().unwrap();
    assert_eq!(read(&p.a, "one skill"), "local");
    assert_eq!(read(&p.a, "two"), "remote");
    assert_eq!(read(&p.a, "three"), "local");
    assert_eq!(read(&p.a, "three-2"), "three-2");
    assert_eq!(read(&p.a, "three-3"), "remote");
}

#[test]
fn rejects_credentials_and_hostile_trees_before_applying_any_file() {
    let p = Pair::new();
    add(&p.a, "safe");
    let a = Backup::new(&p.a);
    for url in [
        "https://token@host/repo",
        "ssh://git:secret@host/path",
        "https://host/path?token=secret",
    ] {
        assert!(matches!(a.connect(url), Err(Error::Credentials)));
    }
    p.connect();
    let dir = p.b.backup_dir();
    change(&p.b, "safe", "incoming");
    let hostile = [
        "skills/.hidden",
        "skills/new/SKILL.md",
        #[cfg(target_os = "linux")]
        "skills/CON",
        #[cfg(target_os = "linux")]
        "skills/Safe",
        #[cfg(target_os = "linux")]
        "skills/..\\outside",
    ];
    for bad in hostile {
        let path = dir.join(bad);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("SKILL.md"), "x").unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-m", "invalid"]);
        git(&dir, &["push", "origin", "HEAD:main"]);
        assert!(a.sync().is_err(), "{bad}");
        assert!(a.status().unwrap().behind > 0);
        assert_eq!(read(&p.a, "safe"), "safe");
        fs::remove_dir_all(path).unwrap();
    }
}

#[test]
fn an_interrupted_replacement_resumes_after_reopening() {
    let p = Pair::new();
    add(&p.a, "old");
    p.connect();
    add(&p.a, "new");
    change(&p.a, "old", "updated");
    Backup::new(&p.a).sync().unwrap();
    let blocked = p.b.device_dir().join("trash");
    fs::write(&blocked, "blocked").unwrap();
    assert!(Backup::new(&p.b).sync().is_err());
    let b = Library::open(&p.root.path().join("b")).unwrap();
    assert_eq!(read(&b, "old"), "old");
    assert_eq!(read(&b, "new"), "new");
    fs::remove_file(blocked).unwrap();
    let backup = Backup::new(&b);
    backup.sync().unwrap();
    assert_eq!(read(&b, "old"), "updated");
    assert_eq!(b.snapshot(), p.a.snapshot());
    assert!(!backup.status().unwrap().uncommitted);
    assert_eq!(b.trash().list().unwrap().len(), 1);
    assert_eq!(
        backup.versions(10).unwrap(),
        Backup::new(&p.a).versions(10).unwrap()
    );
}

#[cfg(unix)]
#[test]
fn a_competing_push_between_fetch_and_update_is_merged_once() {
    use std::os::unix::fs::PermissionsExt;
    let p = Pair::new();
    add(&p.a, "base");
    p.connect();
    add(&p.a, "race");
    Backup::new(&p.a).save("racing commit").unwrap();
    git(
        &p.a.backup_dir(),
        &["push", "origin", "HEAD:refs/heads/competitor"],
    );
    let hook = p.root.path().join("remote/hooks/pre-receive");
    fs::write(
        &hook,
        "#!/bin/sh
rm hooks/pre-receive
unset GIT_QUARANTINE_PATH
git update-ref refs/heads/main refs/heads/competitor
",
    )
    .unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    add(&p.b, "ours");
    let result = Backup::new(&p.b).sync().unwrap();
    assert_eq!(result.received, [name("race")]);
    assert_eq!(result.sent, [name("ours")]);
    assert_eq!(read(&p.b, "race"), "race");
    Backup::new(&p.a).sync().unwrap();
    assert_eq!(read(&p.a, "ours"), "ours");
}

#[test]
fn identical_edits_and_whole_file_changes_converge_without_conflicts() {
    let p = Pair::new();
    add(&p.a, "common");
    add(&p.a, "deleted");
    p.connect();
    change(&p.a, "common", "same");
    change(&p.b, "common", "same");
    p.a.remove(&[name("deleted")]).unwrap();
    fs::write(p.a.backup_dir().join("prompts.json"), b"{}").unwrap();
    fs::write(p.b.backup_dir().join("notes.txt"), b"local note").unwrap();
    Backup::new(&p.a).sync().unwrap();
    let result = Backup::new(&p.b).sync().unwrap();
    assert!(result.conflicts.is_empty());
    assert_eq!(
        fs::read(p.b.backup_dir().join("prompts.json")).unwrap(),
        b"{}"
    );
    assert!(p.b.snapshot().skill(&name("deleted")).is_none());
    Backup::new(&p.a).sync().unwrap();
    assert!(!p.a.backup_dir().join("notes.txt").exists());
    assert_eq!(
        fs::read(p.b.backup_dir().join("notes.txt")).unwrap(),
        b"local note"
    );
}

#[test]
fn recovery_preserves_notes_written_after_interruption() {
    let p = Pair::new();
    add(&p.a, "skill");
    p.connect();
    change(&p.a, "skill", "remote");
    edit(&p.a, |c| {
        c.skills
            .get_mut(&name("skill"))
            .unwrap()
            .tags
            .insert("work".into());
    });
    Backup::new(&p.a).sync().unwrap();
    let blocked = p.b.device_dir().join("trash");
    fs::write(&blocked, "blocked").unwrap();
    let b = Backup::new(&p.b);
    assert!(b.sync().is_err());
    fs::remove_file(blocked).unwrap();
    edit(&p.b, |c| {
        c.skills.get_mut(&name("skill")).unwrap().note = "later".into()
    });
    b.sync().unwrap();
    let snapshot = p.b.snapshot();
    let record = &snapshot.skill(&name("skill")).unwrap().record;
    assert_eq!(record.note, "later");
    assert!(record.tags.contains("work"));
}

#[test]
fn status_rejects_a_remote_url_with_a_newline() {
    let p = Pair::new();
    let a = Backup::new(&p.a);
    add(&p.a, "one");
    a.save("first").unwrap();
    git(
        &p.a.backup_dir(),
        &[
            "config",
            "--local",
            "remote.origin.url",
            "https://example.com/repo.git\ninjected",
        ],
    );
    assert!(matches!(a.status(), Err(Error::InvalidRemote)));
}

mod content;
mod memory;
mod transport;

mod remote;
