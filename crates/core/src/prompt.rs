use std::path::{Path, PathBuf};
use std::sync::Arc;

use am_agents::{Agent, AgentKey, NoPrompt};
use am_prompts::{
    Digest, Error as PromptsError, FileState, Outcome as PromptOutcome, Prompt, Snapshot,
    SyncRequest, Take, Undo as PromptUndo,
};

use crate::app::App;
use crate::error::Result;

/// The global prompt and where every known agent stands with it.
#[derive(Debug, Clone)]
pub struct PromptOverview {
    /// What the user wrote.
    pub prompt: Arc<Prompt>,
    /// Every known agent, in the user's order.
    pub agents: Vec<PromptAgent>,
    /// The user's home folder, for shortening file paths.
    pub home: PathBuf,
}

/// One agent's global instruction file and sync state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptAgent {
    /// Which agent.
    pub key: AgentKey,
    /// What people call it.
    pub name: String,
    /// The agent whose logo it shows.
    pub icon: AgentKey,
    /// Small harness mark drawn over the icon, if any.
    pub badge: Option<AgentKey>,
    /// Installed and enabled in settings.
    pub active: bool,
    /// Whether the user asked for it to be synced on this machine.
    pub enabled: bool,
    /// Its instruction file, or why it has none.
    pub file: Result<FileState, NoPrompt>,
}

impl App {
    /// Reads the global prompt and every agent's instruction file as they are on disk.
    ///
    /// # Errors
    /// When the settings or prompt documents cannot be read. An unreadable agent file is
    /// reported inside [`PromptAgent::file`] instead.
    pub fn prompt_overview(&self) -> Result<PromptOverview> {
        let agents = self.agents()?;
        let state = self.prompts().state(&agents)?;
        let agents = agents
            .into_iter()
            .zip(state.agents)
            .map(|(agent, one)| PromptAgent {
                key: agent.key,
                name: agent.name,
                icon: agent.icon,
                badge: agent.badge,
                active: agent.installed && agent.enabled,
                enabled: one.enabled,
                file: one.file,
            })
            .collect();
        Ok(PromptOverview {
            prompt: state.prompt,
            agents,
            home: self.home().to_path_buf(),
        })
    }

    /// Saves `prompt` without touching any agent's instruction file.
    ///
    /// # Errors
    /// When the prompt document cannot be saved.
    pub fn save_prompt(&self, prompt: Prompt) -> Result<()> {
        self.prompts().edit(|current| *current = prompt)?;
        Ok(())
    }

    /// Saves `prompt` when given, then writes the rendered prompt into each requested agent's
    /// instruction file.
    ///
    /// # Errors
    /// When the settings, documents or snapshots cannot be saved. Per-agent errors are in
    /// [`PromptOutcome::failed`].
    pub fn sync_prompts(
        &self,
        prompt: Option<Prompt>,
        requests: &[SyncRequest],
    ) -> Result<PromptOutcome> {
        if let Some(prompt) = prompt {
            self.save_prompt(prompt)?;
        }
        let agents = self.agents()?;
        Ok(self.prompts().sync(&agents, requests)?)
    }

    /// Stops syncing `agent`. Its instruction file stays as it is.
    ///
    /// # Errors
    /// When the change cannot be saved.
    pub fn disable_prompt(&self, agent: &AgentKey) -> Result<()> {
        Ok(self.prompts().disable(agent)?)
    }

    /// Saves `prompt` when given, then brings `agent`'s instruction file into the prompt and
    /// syncs that agent.
    ///
    /// # Errors
    /// When the agent is unknown, the file changed since `seen`, or the edits cannot be placed.
    pub fn take_prompt(
        &self,
        prompt: Option<Prompt>,
        agent: &AgentKey,
        how: Take,
        seen: &Digest,
    ) -> Result<PromptUndo> {
        if let Some(prompt) = prompt {
            self.save_prompt(prompt)?;
        }
        let found = self.find_agent(agent)?;
        Ok(self.prompts().take(&found, how, seen)?)
    }

    /// The kept versions of an instruction file, newest first.
    ///
    /// # Errors
    /// When the snapshot journal cannot be read.
    pub fn prompt_snapshots(&self, path: &Path) -> Result<Vec<Snapshot>> {
        Ok(self.prompts().snapshots(path)?)
    }

    /// The text of a kept snapshot.
    ///
    /// # Errors
    /// When the snapshot is gone or cannot be read.
    pub fn read_prompt_snapshot(&self, snapshot: &Snapshot) -> Result<String> {
        Ok(self.prompts().read_snapshot(snapshot)?)
    }

    /// Puts a file back as `snapshot` has it.
    ///
    /// # Errors
    /// When the file changed since `seen` or the snapshot is gone.
    pub fn restore_prompt_snapshot(
        &self,
        snapshot: &Snapshot,
        seen: Option<&Digest>,
    ) -> Result<PromptUndo> {
        Ok(self.prompts().restore(snapshot, seen)?)
    }

    /// Takes a prompt sync, import or restore back.
    ///
    /// # Errors
    /// When something left behind by the operation changed since.
    pub fn undo_prompt(&self, undo: PromptUndo) -> Result<()> {
        Ok(self.prompts().undo(undo)?)
    }

    fn find_agent(&self, key: &AgentKey) -> Result<Agent> {
        self.agents()?
            .into_iter()
            .find(|agent| agent.key == *key)
            .ok_or_else(|| PromptsError::UnknownAgent(key.clone()).into())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use am_agents::Environment;
    use am_prompts::Status;
    use tempfile::TempDir;

    use super::*;

    fn test_app() -> (TempDir, App) {
        let dir = TempDir::new().unwrap();
        let home = dir.path().join("home");
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::create_dir_all(home.join(".codex")).unwrap();
        let env = Environment {
            home,
            ..Environment::default()
        };
        let app = App::open(&dir.path().join("app"), env).unwrap();
        (dir, app)
    }

    #[test]
    fn sync_saves_pending_prompt_and_undo_restores_disk() {
        let (_dir, app) = test_app();
        let claude = AgentKey("claude_code".into());
        let mut prompt = (*app.prompt_overview().unwrap().prompt).clone();
        prompt.base = "Be brief and write tests.".into();
        let outcome = app
            .sync_prompts(
                Some(prompt),
                &[SyncRequest {
                    agent: claude.clone(),
                    replace: None,
                }],
            )
            .unwrap();
        assert_eq!(outcome.synced, vec![claude.clone()]);
        assert!(outcome.failed.is_empty());

        let overview = app.prompt_overview().unwrap();
        let agent = overview.agents.iter().find(|a| a.key == claude).unwrap();
        let file = agent.file.as_ref().unwrap();
        assert!(agent.enabled);
        assert_eq!(file.status, Status::Synced);
        assert_eq!(file.disk.text(), Some("Be brief and write tests.\n"));

        app.undo_prompt(outcome.undo).unwrap();
        let after = app.prompt_overview().unwrap();
        let agent = after.agents.iter().find(|a| a.key == claude).unwrap();
        assert!(!agent.enabled);
        assert_eq!(agent.file.as_ref().unwrap().disk, am_prompts::Disk::Missing);
    }

    #[test]
    fn take_and_snapshot_restore_work_through_app() {
        let (_dir, app) = test_app();
        let claude = AgentKey("claude_code".into());
        let path = app.home().join(".claude/CLAUDE.md");
        fs::write(&path, "Existing user rule.\n").unwrap();

        let overview = app.prompt_overview().unwrap();
        let agent = overview.agents.iter().find(|a| a.key == claude).unwrap();
        let file = agent.file.as_ref().unwrap();
        assert_eq!(file.status, Status::External);
        let seen = file.disk.digest().unwrap().clone();

        let undo = app.take_prompt(None, &claude, Take::Global, &seen).unwrap();
        let after = app.prompt_overview().unwrap();
        assert_eq!(after.prompt.base, "Existing user rule.");
        let agent = after.agents.iter().find(|a| a.key == claude).unwrap();
        assert_eq!(agent.file.as_ref().unwrap().status, Status::Synced);

        fs::write(&path, "Edited by hand.\n").unwrap();
        let drifted = app.prompt_overview().unwrap();
        let file = drifted
            .agents
            .iter()
            .find(|a| a.key == claude)
            .unwrap()
            .file
            .as_ref()
            .unwrap();
        assert_eq!(file.status, Status::Drifted);
        let current_seen = file.disk.digest().unwrap().clone();
        let _ = undo;

        let mut updated = (*drifted.prompt).clone();
        updated.base = "Second version.".into();
        app.sync_prompts(
            Some(updated),
            &[SyncRequest {
                agent: claude.clone(),
                replace: Some(current_seen),
            }],
        )
        .unwrap();

        let snaps = app.prompt_snapshots(&path).unwrap();
        assert!(!snaps.is_empty());
        assert_eq!(
            app.read_prompt_snapshot(&snaps[0]).unwrap(),
            "Edited by hand.\n"
        );

        let now = app.prompt_overview().unwrap();
        let file = now
            .agents
            .iter()
            .find(|a| a.key == claude)
            .unwrap()
            .file
            .as_ref()
            .unwrap();
        app.restore_prompt_snapshot(&snaps[0], file.disk.digest())
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "Edited by hand.\n");
    }
}
