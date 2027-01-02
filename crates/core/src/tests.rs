use std::fs;
use std::path::{Path, PathBuf};

use am_agents::{AgentKey, Environment};
use am_deploy::{How, Request, State, Want, plan};
use am_library::{Error as LibraryError, NewSkill, SkillName, Source};
use tempfile::TempDir;

use am_library::GitSource;
use am_sources::{Cancel, Origin};

use crate::{App, Error, Pick, Removal};

#[path = "find_tests.rs"]
mod find;
#[path = "history_tests.rs"]
mod history;
#[path = "overview_tests.rs"]
mod overview;
#[path = "share_tests.rs"]
mod share;
#[path = "timings_tests.rs"]
mod timings;

struct Home {
    dir: TempDir,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for agent in [".claude", ".cursor"] {
            fs::create_dir(dir.path().join(agent)).unwrap();
        }
        Self { dir }
    }

    fn path(&self, path: &str) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join(path)
    }

    fn app(&self) -> App {
        let env = Environment {
            home: self.path(""),
            ..Environment::default()
        };
        App::open(&self.dir.path().join(".agent-manager"), env).unwrap()
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap()
    }
}

fn name(text: &str) -> SkillName {
    SkillName::new(text).unwrap()
}

fn key(text: &str) -> AgentKey {
    AgentKey(text.into())
}

fn add(app: &App, home: &Home, skill: &str) {
    home.write(&format!("made/{skill}/SKILL.md"), skill);
    let staged = app
        .library()
        .stage(&home.path(&format!("made/{skill}")))
        .unwrap();
    let new = NewSkill {
        name: name(skill),
        staged,
        source: Source::Local,
    };
    app.library()
        .add(vec![new])
        .unwrap()
        .pop()
        .unwrap()
        .unwrap();
}

fn deploy(app: &App, project: Option<&Path>, skill: &str, agents: &[&str], how: How) {
    let request = Request {
        skills: vec![name(skill)],
        agents: agents.iter().map(|agent| key(agent)).collect(),
        want: Want::Present,
        how,
        replace: false,
        shared: false,
    };
    let plan = plan(&app.survey(project).unwrap(), &request);
    for item in app.deployer().apply(plan).unwrap().items {
        item.result.unwrap();
    }
}

fn undo(app: &App, removal: &Removal) {
    let undone = app.undo_remove(removal);
    for (_, result) in undone.skills {
        result.unwrap();
    }
    for item in undone.deployed.unwrap().items {
        item.result.unwrap();
    }
}

#[test]
fn adopting_moves_one_copy_to_the_library_and_links_every_agent() {
    let home = Home::new();
    home.write(".claude/skills/pdf/SKILL.md", "same");
    home.write(".cursor/skills/pdf/SKILL.md", "same");
    home.write(".claude/skills/mail/SKILL.md", "one");
    home.write(".cursor/skills/mail/SKILL.md", "another");
    let app = home.app();
    let survey = app.survey(None).unwrap();
    let entries = [
        ".claude/skills/pdf",
        ".cursor/skills/pdf",
        ".claude/skills/mail",
        ".cursor/skills/mail",
    ]
    .map(|path| home.path(path));

    let adopted = app.adopt(&survey, &entries).unwrap();
    assert_eq!(adopted.skills, [name("mail"), name("pdf")]);
    assert_eq!(adopted.skipped.len(), 1);
    assert_eq!(adopted.skipped[0].0, entries[3]);
    assert!(matches!(
        adopted.skipped[0].1,
        Error::Library(LibraryError::Exists(_))
    ));

    for linked in &entries[..3] {
        assert!(linked.is_symlink(), "{}", linked.display());
    }
    assert!(!entries[3].is_symlink());
    assert_eq!(home.read(".cursor/skills/mail/SKILL.md"), "another");
    assert_eq!(app.library().trash().list().unwrap().len(), 3);
}

#[test]
fn removing_a_skill_takes_it_from_agents_and_projects_and_can_be_undone() {
    let home = Home::new();
    let app = home.app();
    let project = home.path("work");
    fs::create_dir(&project).unwrap();
    app.edit_settings(|settings| settings.projects.push(project.clone()))
        .unwrap();
    add(&app, &home, "pdf");
    deploy(&app, None, "pdf", &["claude_code"], How::Link);
    deploy(&app, Some(&project), "pdf", &["claude_code"], How::Copy);
    home.write(".cursor/skills/pdf/SKILL.md", "the user's own");
    app.edit_settings(|settings| {
        settings.agents.disabled.insert(key("claude_code"));
    })
    .unwrap();

    let removal = app.remove(&[name("pdf")], false).unwrap();
    assert!(!home.path(".claude/skills/pdf").is_symlink());
    assert!(!project.join(".claude/skills/pdf").exists());
    assert_eq!(home.read(".cursor/skills/pdf/SKILL.md"), "the user's own");
    assert!(app.library().snapshot().skills.is_empty());

    undo(&app, &removal);
    assert!(home.path(".claude/skills/pdf").is_symlink());
    assert_eq!(home.read("work/.claude/skills/pdf/SKILL.md"), "pdf");
    assert!(!project.join(".claude/skills/pdf").is_symlink());
}

#[test]
fn an_edited_copy_stops_the_removal_before_anything_changes() {
    let home = Home::new();
    let app = home.app();
    add(&app, &home, "pdf");
    deploy(&app, None, "pdf", &["claude_code"], How::Link);
    deploy(&app, None, "pdf", &["cursor"], How::Copy);
    home.write(".cursor/skills/pdf/SKILL.md", "edited");

    assert!(matches!(
        app.remove(&[name("pdf")], false),
        Err(Error::Deploy(am_deploy::Error::Conflicts(_)))
    ));
    assert_eq!(home.read(".claude/skills/pdf/SKILL.md"), "pdf");
    assert_eq!(home.read(".cursor/skills/pdf/SKILL.md"), "edited");

    let removal = app.remove(&[name("pdf")], true).unwrap();
    assert!(!home.path(".cursor/skills/pdf").exists());
    undo(&app, &removal);
    assert_eq!(home.read(".claude/skills/pdf/SKILL.md"), "pdf");
    assert_eq!(home.read(".cursor/skills/pdf/SKILL.md"), "edited");
}

#[test]
fn removing_with_an_unknown_name_changes_nothing() {
    let home = Home::new();
    let app = home.app();
    add(&app, &home, "pdf");
    deploy(&app, None, "pdf", &["claude_code"], How::Link);
    assert!(matches!(
        app.remove(&[name("pdf"), name("typo")], false),
        Err(Error::Library(LibraryError::NoSkill(_)))
    ));
    assert!(home.path(".claude/skills/pdf").is_symlink());
}

#[cfg(unix)]
#[test]
fn a_removal_that_stops_halfway_can_be_undone_or_tried_again() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    let app = home.app();
    add(&app, &home, "pdf");
    deploy(&app, None, "pdf", &["claude_code", "cursor"], How::Link);
    let locked = home.path(".cursor/skills");
    let mode = |mode| fs::set_permissions(&locked, fs::Permissions::from_mode(mode)).unwrap();

    mode(0o555);
    let Err(Error::Incomplete { done, .. }) = app.remove(&[name("pdf")], false) else {
        panic!("the locked folder did not stop the removal");
    };
    assert!(!home.path(".claude/skills/pdf").is_symlink());
    undo(&app, &done);
    assert_eq!(home.read(".claude/skills/pdf/SKILL.md"), "pdf");

    mode(0o000);
    let removal = app.remove(&[name("pdf")], false).unwrap();
    assert_eq!(removal.unreadable, std::slice::from_ref(&locked));
    mode(0o755);
    undo(&app, &removal);
    app.remove(&[name("pdf")], false).unwrap();
    assert!(!locked.join("pdf").is_symlink());
}

#[cfg(unix)]
#[test]
fn importing_replaces_links_to_elsewhere_and_leaves_their_targets_alone() {
    let home = Home::new();
    fs::create_dir_all(home.path(".claude/skills")).unwrap();
    for skill in ["pdf", "changed"] {
        home.write(&format!("shared/{skill}/SKILL.md"), skill);
        std::os::unix::fs::symlink(
            home.path(&format!("shared/{skill}")),
            home.path(&format!(".claude/skills/{skill}")),
        )
        .unwrap();
    }
    let app = home.app();
    add(&app, &home, "changed");
    fs::write(
        app.library().skill_dir(&name("changed")).join("SKILL.md"),
        "different here",
    )
    .unwrap();

    let entries = ["pdf", "changed"].map(|skill| home.path(&format!(".claude/skills/{skill}")));
    app.adopt(&app.survey(None).unwrap(), &entries).unwrap();
    let survey = app.survey(None).unwrap();
    let state = |skill: &str| {
        survey
            .folders()
            .iter()
            .find(|folder| folder.place.dir == home.path(".claude/skills"))
            .unwrap()
            .get(Path::new(skill))
            .unwrap()
    };
    assert_eq!(*state("pdf"), State::Linked(name("pdf")));
    assert!(matches!(state("changed"), State::Foreign { .. }));
    assert_eq!(home.read("shared/pdf/SKILL.md"), "pdf");
}

#[test]
fn settings_that_cannot_be_used_are_not_saved() {
    let home = Home::new();
    let app = home.app();
    let relative = app.edit_settings(|settings| settings.projects.push("work".into()));
    assert!(matches!(relative, Err(Error::Project(_))));
    assert!(app.settings().unwrap().projects.is_empty());
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.test"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", dir.join("none"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

#[test]
fn updating_replaces_changed_skills_and_unedited_copies_only() {
    let home = Home::new();
    let app = home.app();
    let repo = home.path("repo");
    home.write("repo/pdf/SKILL.md", "old");
    home.write("repo/mail/SKILL.md", "same");
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "one"]);
    let first = git(&repo, &["rev-parse", "HEAD"]);

    let origin = Origin::parse(repo.to_str().unwrap(), &home.path("")).unwrap();
    let fetched = app.fetcher().fetch(&origin, &Cancel::new()).unwrap();
    let names: Vec<SkillName> = fetched.skills.iter().map(|s| name(&s.name)).collect();
    let picks: Vec<Pick<'_>> = fetched
        .skills
        .iter()
        .zip(&names)
        .map(|(found, name)| Pick {
            from: &fetched,
            found,
            name,
        })
        .collect();
    for (_, result) in app.install(&picks).unwrap() {
        result.unwrap();
    }
    for (_, result) in app.install(&picks).unwrap() {
        assert!(matches!(
            result,
            Err(Error::Library(LibraryError::Exists(_)))
        ));
    }
    let url = home.dir.path().join("repo").display().to_string();
    let url = format!("file:///{}", url.replace('\\', "/").trim_start_matches('/'));
    app.library()
        .edit(|catalog| {
            for (name, record) in &mut catalog.skills {
                record.note = "kept".into();
                record.source = Source::Git(GitSource {
                    url: url.clone(),
                    subpath: name.as_str().into(),
                    branch: None,
                    revision: first.clone(),
                });
            }
            Ok::<_, LibraryError>(())
        })
        .unwrap();
    deploy(&app, None, "pdf", &["claude_code"], How::Copy);
    deploy(&app, None, "pdf", &["cursor"], How::Copy);
    home.write(".cursor/skills/pdf/SKILL.md", "edited");

    home.write("repo/pdf/SKILL.md", "new");
    git(&repo, &["commit", "-qam", "two"]);
    let second = git(&repo, &["rev-parse", "HEAD"]);
    let updated = app.update(None, &Cancel::new()).unwrap();
    assert!(updated.failed.is_empty(), "{:?}", updated.failed);
    assert_eq!(updated.changed, [name("pdf")]);
    assert_eq!(updated.unchanged, [name("mail")]);

    assert_eq!(home.read(".claude/skills/pdf/SKILL.md"), "new");
    assert_eq!(home.read(".cursor/skills/pdf/SKILL.md"), "edited");
    let snapshot = app.library().snapshot();
    for skill in &snapshot.skills {
        assert_eq!(skill.record.note, "kept");
        let Source::Git(source) = &skill.record.source else {
            panic!("{} lost its source", skill.name);
        };
        assert_eq!(source.revision, second);
    }
}

/// What T3 Code's Antigravity profile reads is up to its `skills.json`. `path` is in it.
fn with_t3_antigravity(path: &str) -> Home {
    let home = Home::new();
    fs::create_dir_all(home.path(".gemini/config/skills")).unwrap();
    fs::create_dir_all(home.path(".gemini/antigravity-cli")).unwrap();
    home.write(
        ".t3/userdata/settings.json",
        r#"{"providerInstances":{"antigravity":{"driver":"antigravity","enabled":true}}}"#,
    );
    let entries = format!(r#"{{"entries":[{{"path":{:?}}}]}}"#, home.path(path));
    home.write(
        ".t3/userdata/providers/antigravity/ac0a3dfd6dddb20962cecff6ee5fe65e19d3923be20e52c5ab52ff877f7e4c32/config/skills.json",
        &entries,
    );
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        home.path(".gemini/config/skills"),
        home.path(".t3/userdata/providers/antigravity/ac0a3dfd6dddb20962cecff6ee5fe65e19d3923be20e52c5ab52ff877f7e4c32/config/skills"),
    )
    .unwrap();
    home
}

fn who_has(app: &App, skill: &str) -> Vec<String> {
    let overview = app.overview().unwrap();
    let skills = overview.skills.iter();
    let agents = skills.filter(|one| one.name == name(skill));
    let keys = agents.flat_map(|one| one.agents.keys());
    keys.map(|key| key.0.to_string())
        .filter(|key| key.contains("antigravity"))
        .collect()
}

#[test]
fn antigravity_and_its_t3_profile_are_given_skills_apart() {
    let home = with_t3_antigravity(".agents/skills");
    let app = home.app();
    add(&app, &home, "pdf");
    let (native, t3) = (key("antigravity"), key("t3:antigravity"));

    app.give(&[name("pdf")], std::slice::from_ref(&native))
        .unwrap();
    assert_eq!(who_has(&app, "pdf"), ["antigravity"]);
    app.give(&[name("pdf")], std::slice::from_ref(&t3)).unwrap();
    assert_eq!(who_has(&app, "pdf"), ["antigravity", "t3:antigravity"]);
    app.take(&[name("pdf")], std::slice::from_ref(&native))
        .unwrap();
    assert_eq!(who_has(&app, "pdf"), ["t3:antigravity"]);
    app.take(&[name("pdf")], &[t3]).unwrap();
    assert!(who_has(&app, "pdf").is_empty());
}

#[test]
fn agents_that_write_to_one_folder_say_so() {
    let home = with_t3_antigravity(".gemini/config/skills");
    let app = home.app();
    let overview = app.overview().unwrap();
    let shares_with = |agent: &str| {
        let agents = overview.agents.iter();
        let mut found = agents.filter(|one| one.key == key(agent));
        found.next().unwrap().shares_with.clone()
    };
    assert_eq!(shares_with("antigravity"), [key("t3:antigravity")]);
    assert_eq!(shares_with("t3:antigravity"), [key("antigravity")]);
    assert!(shares_with("cursor").is_empty());
}

#[cfg(unix)]
#[test]
fn an_import_that_fails_in_one_folder_can_still_be_undone_in_the_others() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    home.write(".claude/skills/pdf/SKILL.md", "same");
    home.write(".cursor/skills/pdf/SKILL.md", "same");
    let app = home.app();
    let locked = home.path(".cursor/skills");
    let entries = [".claude/skills/pdf", ".cursor/skills/pdf"].map(|path| home.path(path));
    let survey = app.survey(None).unwrap();
    let allow = |mode| fs::set_permissions(&locked, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o555);
    let adopted = app.adopt(&survey, &entries);
    allow(0o755);
    let adopted = adopted.unwrap();
    assert!(entries[0].is_symlink() && !entries[1].is_symlink());
    app.undo(adopted.action.unwrap()).unwrap();
    assert!(!entries[0].is_symlink());
    assert_eq!(home.read(".claude/skills/pdf/SKILL.md"), "same");
}
