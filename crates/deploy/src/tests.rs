mod discovery;
mod timings;
mod withdraw;

use std::fs;
use std::path::{Path, PathBuf};

use am_agents::{Agent, AgentKey, Category, NoPrompt};
use am_library::{Library, SkillName};
use am_storage::{Occupant, link, occupant, remove_link};

use crate::{Action, Deployer, Error, How, Plan, Reason, Request, State, Want, plan};

fn agent(key: &str, dir: &Path) -> Agent {
    Agent {
        key: AgentKey(key.into()),
        name: key.into(),
        category: Category::Coding,
        installed: true,
        enabled: true,
        custom: true,
        icon: AgentKey(key.into()),
        badge: None,
        skills_dir: dir.into(),
        project_skills_dir: None,
        also_reads: Vec::new(),
        nested: false,
        prompt: Err(NoPrompt::Custom),
    }
}

fn name(s: &str) -> SkillName {
    SkillName::new(s).unwrap()
}

/// Where a link leads, written the way a resolved path is.
fn pointee(link: &Path) -> PathBuf {
    let path = fs::read_link(link).unwrap();
    if cfg!(windows) && !path.to_string_lossy().starts_with(r"\\?\") {
        return format!(r"\\?\{}", path.display()).into();
    }
    path
}

fn write(dir: &Path, body: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("SKILL.md"), body).unwrap();
}

struct Home {
    library: Library,
    deploy: Deployer,
    dir: PathBuf,
    _home: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().canonicalize().unwrap();
        let library = Library::open(&root.join("manager")).unwrap();
        write(&library.skill_dir(&name("pdf")), "original");
        let deploy = Deployer::new(&library).unwrap();
        Self {
            library,
            deploy,
            dir: root.join("agent"),
            _home: home,
        }
    }

    fn target(&self) -> PathBuf {
        self.dir.join("pdf")
    }

    fn survey(&self) -> crate::Survey {
        self.deploy.survey(&[agent("a", &self.dir)], None).unwrap()
    }

    fn plan(&self, request: &Request) -> Plan {
        plan(&self.survey(), request)
    }

    fn install(&self, how: How) {
        let report = self
            .deploy
            .apply(self.plan(&request(Want::Present, how)))
            .unwrap();
        assert_eq!(report.items.len(), 1);
        assert_eq!(
            report.items[0].result.as_ref().unwrap(),
            &Action::Install(how)
        );
    }
}

fn request(want: Want, how: How) -> Request {
    Request {
        skills: vec![name("pdf")],
        agents: vec![AgentKey("a".into())],
        want,
        how,
        replace: false,
        shared: false,
    }
}

#[test]
fn one_link_for_three_agents_and_removing_it_needs_their_consent() {
    let home = Home::new();
    let alias = home.dir.with_file_name("alias");
    fs::create_dir(&home.dir).unwrap();
    link(&home.dir, &alias).unwrap();
    let agents = [
        agent("a", &alias),
        agent("b", &home.dir),
        agent("c", &home.dir.join(".")),
    ];
    let mut add = request(Want::Present, How::Link);
    add.agents = agents.iter().map(|a| a.key.clone()).collect();
    let report = home
        .deploy
        .apply(plan(&home.deploy.survey(&agents, None).unwrap(), &add))
        .unwrap();
    assert_eq!(report.items.len(), 1);
    assert_eq!(
        home.target().canonicalize().unwrap(),
        home.library.skill_dir(&name("pdf")).canonicalize().unwrap()
    );
    let survey = home.deploy.survey(&agents, None).unwrap();
    let mut remove = request(Want::Absent, How::Link);
    remove.replace = true;
    let refused = plan(&survey, &remove);
    assert_eq!(
        refused.conflicts()[0].reason,
        Reason::Shared(add.agents[1..].to_vec())
    );
    assert!(home.deploy.apply(refused).is_err());
    assert!(home.target().is_symlink());
    remove.shared = true;
    home.deploy.apply(plan(&survey, &remove)).unwrap();
    assert_eq!(occupant(&home.target()).unwrap(), Occupant::Absent);
}

#[test]
fn a_dangling_foreign_link_blocks_the_whole_batch_and_can_be_restored() {
    let home = Home::new();
    let missing = home.dir.with_file_name("gone");
    link(&missing, &home.target()).unwrap();
    write(&home.library.skill_dir(&name("more")), "other");
    let mut add = request(Want::Present, How::Link);
    add.skills.insert(0, name("more"));
    let refused = home.plan(&add);
    assert_eq!(refused.conflicts()[0].reason, Reason::Foreign);
    assert!(home.deploy.apply(refused).is_err());
    assert!(!home.dir.join("more").is_symlink());
    assert_eq!(pointee(&home.target()), missing);

    add.replace = true;
    let report = home.deploy.apply(home.plan(&add)).unwrap();
    assert!(home.dir.join("more").is_symlink());
    assert_eq!(
        fs::read_to_string(home.target().join("SKILL.md")).unwrap(),
        "original"
    );
    remove_link(&home.target()).unwrap();
    home.library
        .trash()
        .restore(&report.items[1].trashed.as_ref().unwrap().id)
        .unwrap();
    assert_eq!(pointee(&home.target()), missing);
}

#[test]
fn a_folder_that_replaces_a_link_survives_even_a_confirmed_plan() {
    let home = Home::new();
    home.install(How::Link);
    let mut remove = request(Want::Absent, How::Link);
    remove.replace = true;
    let old = home.plan(&remove);
    remove_link(&home.target()).unwrap();
    write(&home.target(), "mine");
    let report = home.deploy.apply(old).unwrap();
    assert!(matches!(report.items[0].result, Err(Error::Changed(_))));
    assert_eq!(
        fs::read_to_string(home.target().join("SKILL.md")).unwrap(),
        "mine"
    );
}

#[test]
fn the_library_cannot_be_a_destination_even_through_a_redirected_parent() {
    let home = Home::new();
    let library = home.library.skills_dir();
    let deploy = &home.deploy;
    let agents = [agent("a", &library)];
    let survey = deploy.survey(&agents, None).unwrap();
    assert!(matches!(
        survey.unreadable()[0].error.as_ref(),
        Error::Overlap(_)
    ));
    assert!(survey.folders().is_empty());
    let old = home.plan(&request(Want::Present, How::Link));
    link(&library.join("pdf"), &home.dir).unwrap();
    let report = deploy.apply(old).unwrap();
    assert!(report.items[0].result.is_err());
    assert!(!library.join("pdf/pdf").is_symlink());
    let agents = [agent("a", &home.dir.join("missing"))];
    let survey = deploy.survey(&agents, None).unwrap();
    assert!(matches!(
        survey.unreadable()[0].error.as_ref(),
        Error::Overlap(_)
    ));
    assert!(survey.folders().is_empty());
}

#[test]
fn a_copy_record_never_authorizes_removing_a_replacement_or_late_edit() {
    let home = Home::new();
    home.install(How::Copy);
    let remove = request(Want::Absent, How::Copy);
    let old = home.plan(&remove);
    fs::rename(home.target(), home.dir.join("saved")).unwrap();
    write(&home.target(), "mine");
    let report = home.deploy.apply(old).unwrap();
    assert!(matches!(report.items[0].result, Err(Error::Changed(_))));
    let reopened = Deployer::new(&home.library).unwrap();
    let refused = home.plan(&remove);
    assert_eq!(refused.conflicts()[0].reason, Reason::Edited);
    assert!(reopened.apply(refused).is_err());
    assert_eq!(
        fs::read_to_string(home.target().join("SKILL.md")).unwrap(),
        "mine"
    );
}

#[test]
fn refresh_only_updates_unedited_copies_and_saves_the_new_digest() {
    let home = Home::new();
    let other = home.dir.with_file_name("other");
    let agents = [agent("a", &home.dir), agent("b", &other)];
    let mut add = request(Want::Present, How::Copy);
    add.agents.push(AgentKey("b".into()));
    let deploy = &home.deploy;
    deploy
        .apply(plan(&deploy.survey(&agents, None).unwrap(), &add))
        .unwrap();
    fs::write(other.join("pdf/.gitignore"), "my edits").unwrap();
    write(&home.library.skill_dir(&name("pdf")), "updated");
    let report = deploy
        .refresh_copies(&deploy.survey(&agents, None).unwrap())
        .unwrap();
    assert_eq!(report.items.len(), 2);
    assert!(
        report
            .items
            .iter()
            .any(|i| matches!(i.result, Err(Error::Edited(_))))
    );
    assert_eq!(
        fs::read_to_string(other.join("pdf/.gitignore")).unwrap(),
        "my edits"
    );
    assert_eq!(
        fs::read_to_string(home.target().join("SKILL.md")).unwrap(),
        "updated"
    );
    let survey = Deployer::new(&home.library)
        .unwrap()
        .survey(&agents, None)
        .unwrap();
    let again = deploy.refresh_copies(&survey).unwrap();
    assert!(
        again
            .items
            .iter()
            .any(|i| matches!(i.result, Ok(Action::Keep)))
    );
    assert!(again.items.iter().all(|i| i.trashed.is_none()));
}

#[test]
fn missing_sources_do_not_displace_the_previous_occupant() {
    let home = Home::new();
    home.install(How::Link);
    fs::remove_dir_all(home.library.skill_dir(&name("pdf"))).unwrap();
    assert_eq!(
        home.survey().folders()[0].get(Path::new("pdf")),
        Some(&State::Broken(name("pdf")))
    );
    let report = home
        .deploy
        .apply(home.plan(&request(Want::Present, How::Copy)))
        .unwrap();
    assert!(matches!(report.items[0].result, Err(Error::Missing(_))));
    assert!(home.target().is_symlink());
    home.deploy
        .apply(home.plan(&request(Want::Absent, How::Link)))
        .unwrap();
    assert_eq!(occupant(&home.target()).unwrap(), Occupant::Absent);
}

#[test]
fn a_retargeted_alias_cannot_remove_from_the_old_or_new_folder() {
    let home = Home::new();
    home.install(How::Copy);
    let alias = home.dir.with_file_name("alias");
    link(&home.dir, &alias).unwrap();
    let agents = [agent("a", &alias)];
    let survey = home.deploy.survey(&agents, None).unwrap();
    let remove = plan(&survey, &request(Want::Absent, How::Copy));
    remove_link(&alias).unwrap();
    link(&home.library.skills_dir(), &alias).unwrap();
    let report = home.deploy.apply(remove).unwrap();
    assert!(matches!(report.items[0].result, Err(Error::Changed(_))));
    assert!(home.target().join("SKILL.md").is_file());
    assert!(alias.join("pdf/SKILL.md").is_file());
}

#[test]
fn the_source_of_a_library_symlink_is_not_a_disposable_copy() {
    let home = Home::new();
    home.install(How::Copy);
    let source = home.library.skill_dir(&name("pdf"));
    fs::remove_dir_all(&source).unwrap();
    link(&home.target(), &source).unwrap();
    let report = home
        .deploy
        .apply(home.plan(&request(Want::Absent, How::Copy)))
        .unwrap();
    assert!(matches!(report.items[0].result, Err(Error::Overlap(_))));
    assert_eq!(
        fs::read_to_string(source.join("SKILL.md")).unwrap(),
        "original"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_replaced_foreign_link_on_another_device_returns_as_a_link() {
    use std::os::unix::fs::MetadataExt;

    let home = Home::new();
    let Ok(other) = tempfile::tempdir_in("/dev/shm") else {
        return;
    };
    if other.path().metadata().unwrap().dev() == home._home.path().metadata().unwrap().dev() {
        return;
    }
    let file = other.path().join("notes");
    fs::write(&file, "only a reference").unwrap();
    let target = other.path().join("pdf");
    link(&file, &target).unwrap();
    let agents = [agent("a", other.path())];
    let survey = home.deploy.survey(&agents, None).unwrap();
    let mut add = request(Want::Present, How::Link);
    add.replace = true;
    let report = home.deploy.apply(plan(&survey, &add)).unwrap();
    let item = &report.items[0];
    assert_eq!(item.result.as_ref().unwrap(), &Action::Install(How::Link));
    assert_eq!(
        fs::read_to_string(target.join("SKILL.md")).unwrap(),
        "original"
    );
    remove_link(&target).unwrap();
    home.library
        .trash()
        .restore(&item.trashed.as_ref().unwrap().id)
        .unwrap();
    assert_eq!(occupant(&target).unwrap(), Occupant::Link(file));
}

#[test]
fn switching_modes_preserves_edits_in_trash_and_forgets_the_old_copy() {
    let home = Home::new();
    home.install(How::Link);
    home.install(How::Copy);
    let target = home.target();
    assert_eq!(occupant(&target).unwrap(), Occupant::Dir);
    fs::write(target.join("notes"), "manual edit").unwrap();
    let mut add = request(Want::Present, How::Link);
    assert_eq!(home.plan(&add).conflicts()[0].reason, Reason::Edited);
    add.replace = true;
    let report = home.deploy.apply(home.plan(&add)).unwrap();
    let previous = report.items[0].trashed.as_ref().unwrap();
    assert_eq!(
        home.survey().folders()[0].get(Path::new("pdf")),
        Some(&State::Linked(name("pdf")))
    );
    remove_link(&target).unwrap();
    home.library.trash().restore(&previous.id).unwrap();
    assert_eq!(
        fs::read_to_string(target.join("notes")).unwrap(),
        "manual edit"
    );
    assert!(matches!(
        home.survey().folders()[0].get(Path::new("pdf")),
        Some(State::Foreign { .. })
    ));
}

#[test]
fn a_link_remains_broken_when_the_library_skills_folder_is_missing() {
    let home = Home::new();
    fs::create_dir_all(&home.dir).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("../manager/library/skills/pdf", home.target()).unwrap();
    #[cfg(windows)]
    am_junction::create(&home.library.skill_dir(&name("pdf")), &home.target()).unwrap();

    fs::remove_dir_all(home.library.skills_dir()).unwrap();
    assert_eq!(
        home.survey().folders()[0].get(Path::new("pdf")),
        Some(&State::Broken(name("pdf")))
    );
}
