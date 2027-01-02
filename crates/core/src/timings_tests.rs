//! How long the app takes to do what users wait for, with a library of a realistic size.
//!
//! `cargo test --release -p am-core timings -- --ignored --nocapture`

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use am_agents::{Agent, AgentKey, Environment};
use am_deploy::{Action, How, Request, Want, plan};
use am_library::{Library, NewSkill, SkillName, Source};
use am_storage::Tree;
use tempfile::TempDir;

use crate::App;

const SKILLS: usize = 60;
const AGENTS: usize = 8;
const PROJECTS: usize = 3;
const FILES: [&str; 6] = [
    "SKILL.md",
    "LICENSE.txt",
    "reference/api.md",
    "reference/examples.md",
    "scripts/run.py",
    "scripts/check.py",
];
const READS: usize = 7;
const WRITES: usize = 3;

struct Bench {
    dir: TempDir,
    env: Environment,
    agents: Vec<AgentKey>,
    names: Vec<SkillName>,
}

impl Bench {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap().join("home");
        fs::create_dir(&home).unwrap();
        let env = Environment {
            home,
            ..Environment::default()
        };
        let names = (0..SKILLS)
            .map(|n| SkillName::new(format!("skill-{n:03}")).unwrap())
            .collect();
        let mut bench = Self {
            dir,
            env,
            agents: Vec::new(),
            names,
        };
        let app = bench.app();
        let mut agents = app.agents().unwrap();
        let mut seen = BTreeSet::new();
        agents.retain(|agent| seen.insert(agent.skills_dir.clone()));
        for agent in agents.into_iter().take(AGENTS) {
            fs::create_dir_all(agent.skills_dir).unwrap();
        }
        let installed = bench.installed(&app);
        bench.agents = installed.into_iter().map(|agent| agent.key).collect();
        bench.fill(&app);
        let projects: Vec<PathBuf> = (0..PROJECTS)
            .map(|n| bench.env.home.join(format!("project-{n}")))
            .collect();
        for project in &projects {
            fs::create_dir(project).unwrap();
        }
        app.edit_settings(|settings| settings.projects = projects)
            .unwrap();
        bench
    }

    fn fill(&self, app: &App) {
        let new = self
            .names
            .iter()
            .map(|name| {
                let from = self.dir.path().join("made").join(name);
                for file in FILES {
                    let path = from.join(file);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    let head = format!("---\nname: {name}\ndescription: Does {name}\n---\n");
                    fs::write(path, head + &format!("{name} {file}\n").repeat(200)).unwrap();
                }
                NewSkill {
                    name: name.clone(),
                    staged: app.library().stage(&from).unwrap(),
                    source: Source::Local,
                }
            })
            .collect();
        for added in app.library().add(new).unwrap() {
            added.unwrap();
        }
        settle(&app.library().skills_dir());
    }

    fn root(&self) -> PathBuf {
        self.env.home.join(".agent-manager")
    }

    fn app(&self) -> App {
        App::open(&self.root(), self.env.clone()).unwrap()
    }

    fn installed(&self, app: &App) -> Vec<Agent> {
        let mut agents = app.agents().unwrap();
        agents.retain(|agent| agent.installed);
        agents
    }

    /// Puts every skill in every agent's folder, or takes them all away.
    fn give(&self, app: &App, want: Want, how: How) -> usize {
        let request = Request {
            skills: self.names.clone(),
            agents: self.agents.clone(),
            want,
            how,
            replace: false,
            shared: true,
        };
        let done = app
            .deployer()
            .apply(plan(&app.survey(None).unwrap(), &request))
            .unwrap();
        done.items
            .into_iter()
            .filter(|item| matches!(item.result.as_ref().unwrap(), Action::Install(How::Copy)))
            .count()
    }

    fn give_and_take(&self, app: &App, label: &str, how: How) {
        let (mut gave, mut took) = (Vec::new(), Vec::new());
        let mut copies = 0;
        for _ in 0..WRITES {
            let start = Instant::now();
            copies = self.give(app, Want::Present, how);
            gave.push(start.elapsed());
            let start = Instant::now();
            self.give(app, Want::Absent, how);
            took.push(start.elapsed());
            app.library().trash().empty().unwrap();
        }
        report(&format!("deploy, {label} ({copies} copies)"), gave);
        report(&format!("undeploy, {label}"), took);
    }

    fn read(&self, app: &App, label: &str) {
        measure(&format!("survey of agents, {label}"), READS, || {
            app.survey(None).unwrap()
        });
        measure(&format!("refresh on focus, {label}"), READS, || {
            app.overview().unwrap()
        });
    }
}

/// Makes files look old enough for their times to be trusted, as they are in daily use.
fn settle(dir: &Path) {
    let old = SystemTime::now() - Duration::from_secs(60);
    for entry in Tree::read(dir).unwrap().entries {
        File::options()
            .write(true)
            .open(dir.join(entry.path))
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
}

/// Waits until nothing in the folder is so new that its times cannot be trusted yet.
fn grow_old(dir: &Path) {
    while Tree::read(dir).unwrap().stamp().is_none() {
        std::thread::yield_now();
    }
}

fn measure<T>(label: &str, times: usize, mut work: impl FnMut() -> T) {
    let times = (0..times)
        .map(|_| {
            let start = Instant::now();
            let result = work();
            let elapsed = start.elapsed();
            drop(result);
            elapsed
        })
        .collect();
    report(label, times);
}

fn report(label: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;
    eprintln!(
        "{:>9.1} ms  {label}  [{:.1} to {:.1}]",
        ms(times[times.len() / 2]),
        ms(times[0]),
        ms(times[times.len() - 1])
    );
}

#[test]
#[ignore = "release timings, printed for a person to compare"]
fn timings() {
    let bench = Bench::new();
    let index = bench.root().join("device/index.json");
    measure("open, nothing indexed", READS, || {
        fs::remove_file(&index).unwrap();
        Library::open(&bench.root()).unwrap()
    });
    measure("open", READS, || bench.app());
    let app = bench.app();
    measure("library, unchanged", READS, || {
        app.library().refresh().unwrap()
    });
    measure("agents", READS, || app.agents().unwrap());
    let agents = bench.installed(&app);
    measure("prompts", READS, || app.prompts().state(&agents).unwrap());

    bench.give_and_take(&app, "links", How::Link);
    bench.give_and_take(&app, "copies", How::Copy);
    bench.give(&app, Want::Present, How::Link);
    bench.read(&app, "links");
    bench.give(&app, Want::Absent, How::Link);
    bench.give(&app, Want::Present, How::Copy);
    grow_old(&bench.env.home);
    bench.read(&app, "copies");

    let file = app.library().skill_dir(&bench.names[0]).join("SKILL.md");
    let mut edits = 0;
    let mut edit = || {
        edits += 1;
        fs::write(&file, format!("edit {edits}")).unwrap();
    };
    let backup = app.backup();
    measure("first save", 1, || backup.save("first").unwrap());
    measure("backup status, local", READS, || backup.status().unwrap());
    measure("save one edit", READS, || {
        edit();
        backup.save("edit").unwrap()
    });
    let remote = bench.dir.path().join("remote.git");
    let made = std::process::Command::new("git")
        .args(["init", "--quiet", "--bare", "-b", "main"])
        .arg(&remote)
        .status()
        .unwrap();
    assert!(made.success());
    measure("connect", 1, || {
        backup.connect(remote.to_str().unwrap()).unwrap()
    });
    measure("backup status, connected", READS, || {
        backup.status().unwrap()
    });
    grow_old(&app.library().backup_dir().join(".git"));
    grow_old(&app.library().backup_dir());
    measure("backup status, connected and unchanged", READS, || {
        backup.status().unwrap()
    });
    measure("sync, nothing new", READS, || backup.sync().unwrap());
    measure("sync one edit", READS, || {
        edit();
        backup.sync().unwrap()
    });
    measure("refresh on focus, connected", READS, || {
        app.overview().unwrap()
    });
    grow_old(&app.library().backup_dir().join(".git"));
    grow_old(&app.library().backup_dir());
    measure("refresh on focus, connected and unchanged", READS, || {
        app.overview().unwrap()
    });
    measure("start of git", READS, || {
        std::process::Command::new("git")
            .arg("--version")
            .output()
            .unwrap()
    });
}
