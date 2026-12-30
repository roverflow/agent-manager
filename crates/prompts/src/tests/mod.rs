//! A temporary home with two agents, and helpers to look at it.

mod project;
mod render;
mod speed;
mod sync;
mod take;
mod undo;

use std::fs;
use std::path::{Path, PathBuf};

use am_agents::{Agent, AgentKey, Category, PromptFile};
use tempfile::TempDir;

use crate::{Digest, FileState, Outcome, Prompts, Status, SyncRequest};

const CODEX: &str = "codex";
const CLAUDE: &str = "claude_code";

struct Setup {
    home: TempDir,
    prompts: Prompts,
    agents: Vec<Agent>,
}

fn key(key: &str) -> AgentKey {
    AgentKey(key.into())
}

fn agent(name: &str, path: PathBuf) -> Agent {
    Agent {
        key: key(name),
        name: name.into(),
        category: Category::Coding,
        installed: true,
        enabled: true,
        custom: false,
        icon: key(name),
        badge: None,
        skills_dir: PathBuf::new(),
        project_skills_dir: None,
        also_reads: Vec::new(),
        nested: false,
        prompt: Ok(PromptFile {
            path,
            char_limit: None,
            override_path: None,
            also_reads: Vec::new(),
        }),
    }
}

fn setup() -> Setup {
    let home = tempfile::tempdir().unwrap();
    let prompts = Prompts::open(&home.path().join("backup"), &home.path().join("device")).unwrap();
    let agents = vec![
        agent(CLAUDE, home.path().join(".claude/CLAUDE.md")),
        agent(CODEX, home.path().join(".codex/AGENTS.md")),
    ];
    Setup {
        home,
        prompts,
        agents,
    }
}

impl Setup {
    fn agent(&self, name: &str) -> &Agent {
        self.agents.iter().find(|a| a.key.0 == name).unwrap()
    }

    fn file_of(&mut self, name: &str) -> &mut PromptFile {
        let agent = self.agents.iter_mut().find(|a| a.key.0 == name).unwrap();
        agent.prompt.as_mut().unwrap()
    }

    fn path(&self, name: &str) -> PathBuf {
        self.agent(name).prompt.as_ref().unwrap().path.clone()
    }

    fn put(&self, name: &str, text: impl AsRef<[u8]>) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn text(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.path(name)).ok()
    }

    fn base(&self) -> String {
        self.prompts.state(&[]).unwrap().prompt.base.clone()
    }

    fn set_base(&self, text: &str) {
        self.prompts
            .edit(|prompt| prompt.base = text.into())
            .unwrap();
    }

    fn request(&self, name: &str, replace: Option<Digest>) -> SyncRequest {
        SyncRequest {
            agent: key(name),
            replace,
        }
    }

    fn sync_all(&self, requests: &[SyncRequest]) -> Outcome {
        self.prompts.sync(&self.agents, requests).unwrap()
    }

    fn sync(&self, name: &str) -> Outcome {
        self.sync_all(&[self.request(name, None)])
    }

    fn state_of(&self, name: &str) -> (bool, FileState) {
        let agents = self.prompts.state(&self.agents).unwrap().agents;
        let agent = agents.into_iter().find(|a| a.key.0 == name).unwrap();
        (agent.enabled, agent.file.unwrap())
    }

    fn status(&self, name: &str) -> Status {
        self.state_of(name).1.status
    }

    fn enabled(&self, name: &str) -> bool {
        self.state_of(name).0
    }

    fn digest(&self, name: &str) -> Digest {
        self.state_of(name).1.disk.digest().unwrap().clone()
    }

    fn kept(&self, name: &str) -> Vec<String> {
        let snapshots = self.prompts.snapshots(&self.path(name)).unwrap();
        snapshots
            .iter()
            .map(|s| self.prompts.read_snapshot(s).unwrap())
            .collect()
    }
}

fn failed(outcome: &Outcome) -> Vec<&str> {
    outcome.failed.iter().map(|f| f.agent.0.as_str()).collect()
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .map(|entry| entry.unwrap().path())
        .flat_map(|path| {
            if path.is_dir() {
                files_under(&path)
            } else {
                vec![path]
            }
        })
        .collect()
}
