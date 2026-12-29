//! The operations that change something. Each holds the lock of the sync document, so no
//! two of them, in this process or another, touch files at the same time.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use am_agents::{Agent, AgentKey, PromptFile};
use am_storage::{Digest, Document, Timestamp};
use serde::{Deserialize, Serialize};

use crate::disk::{Disk, fingerprint, real_path};
use crate::error::{Error, Result};
use crate::history::{History, Snapshot, Writes};
use crate::prompt::{Addition, Mode, Prompt, changed_part, merge, normalize, render, set_part};
use crate::state::{State, Status, describe, status};
use crate::undo::Undo;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SyncState {
    pub(crate) enabled: BTreeSet<AgentKey>,
    /// By file, not by agent: agents may share one.
    pub(crate) files: BTreeMap<PathBuf, Written>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Written {
    /// The fingerprint of the content.
    pub(crate) digest: Digest,
    pub(crate) at: Timestamp,
}

/// One agent to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncRequest {
    /// Which agent.
    pub agent: AgentKey,
    /// The digest of the content the user agreed to replace, when the file has content that
    /// did not come from here.
    pub replace: Option<Digest>,
}

/// What a sync did, agent by agent.
#[derive(Debug, Default)]
pub struct Outcome {
    /// The agents that now have the prompt.
    pub synced: Vec<AgentKey>,
    /// The ones that do not. Their files are as they were.
    pub failed: Vec<Failure>,
    /// Takes back what was done for the synced ones.
    pub undo: Undo,
}

/// An agent that could not be synced.
#[derive(Debug)]
pub struct Failure {
    /// Which agent.
    pub agent: AgentKey,
    /// Why.
    pub error: Error,
}

/// What to do with the content of an agent's file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Take {
    /// Put the edits back into the part of the prompt they were made in.
    Changes,
    /// Make it the global prompt, or add it to the one there is.
    Global,
    /// Keep it for this agent alone, instead of the global prompt.
    Agent,
}

/// The stored prompt and everything done with it on this machine.
#[derive(Debug)]
pub struct Prompts {
    prompt: Document<Prompt>,
    sync: Document<SyncState>,
    pub(crate) history: History,
}

impl Prompts {
    /// `backup_dir` holds what the user wrote, which machines share. `device_dir` holds what
    /// was done with it here, and the snapshots. Nothing is created until something changes.
    ///
    /// # Errors
    /// When one of the documents exists but cannot be read.
    pub fn open(backup_dir: &Path, device_dir: &Path) -> Result<Self> {
        Ok(Self {
            prompt: Document::open(backup_dir.join("prompts.json"))?,
            sync: Document::open(device_dir.join("prompts-sync.json"))?,
            history: History::open(device_dir.join("prompt-snapshots"))?,
        })
    }

    /// The prompt, and where each of `agents` stands. A file that cannot be read shows as
    /// such and does not fail the rest.
    ///
    /// # Errors
    /// When one of the documents cannot be read.
    pub fn state(&self, agents: &[Agent]) -> Result<State> {
        let prompt = self.prompt.read()?;
        let sync = self.sync.read()?;
        Ok(describe(prompt, &sync, agents))
    }

    /// Changes what the user wrote. No agent's file is touched.
    ///
    /// # Errors
    /// When the prompt cannot be read or saved.
    pub fn edit(&self, change: impl FnOnce(&mut Prompt)) -> Result<()> {
        self.prompt.update(|prompt| {
            change(prompt);
            Ok(())
        })
    }

    /// Writes the prompt into each requested agent's file and turns its sync on. A file that
    /// already says it is not written.
    ///
    /// # Errors
    /// When the documents or snapshots cannot be saved. What goes wrong for one agent is in
    /// [`Outcome::failed`].
    pub fn sync(&self, agents: &[Agent], requests: &[SyncRequest]) -> Result<Outcome> {
        self.transaction(|sync, prompt| {
            let mut outcome = Outcome::default();
            let mut known = Vec::new();
            for request in requests {
                match agents.iter().find(|agent| agent.key == request.agent) {
                    Some(agent) => known.push((agent, request.replace.as_ref())),
                    None => outcome.failed.push(Failure {
                        agent: request.agent.clone(),
                        error: Error::UnknownAgent(request.agent.clone()),
                    }),
                }
            }
            for (key, result) in self.write(sync, prompt, &known, &mut outcome.undo)? {
                match result {
                    Ok(()) => outcome.synced.push(key),
                    Err(error) => outcome.failed.push(Failure { agent: key, error }),
                }
            }
            Ok(outcome)
        })
    }

    /// Stops syncing an agent. Its file stays as it is.
    ///
    /// # Errors
    /// When the change cannot be saved.
    pub fn disable(&self, agent: &AgentKey) -> Result<()> {
        self.sync.update(|sync| {
            sync.enabled.remove(agent);
            Ok(())
        })
    }

    /// Takes the content of an agent's file into the prompt, and syncs that agent. `seen` is
    /// the digest of the content the user was shown.
    ///
    /// # Errors
    /// When the file is not what was seen, holds no text, or the edits cannot be placed.
    /// Nothing is changed then.
    pub fn take(&self, agent: &Agent, how: Take, seen: &Digest) -> Result<Undo> {
        let key = &agent.key;
        let file = prompt_file(agent)?;
        self.transaction(|sync, prompt| {
            let disk = Disk::read(&file.path);
            disk.expect(Some(seen), &file.path)?;
            let text = disk
                .text()
                .map(normalize)
                .ok_or_else(|| Error::NotText(file.path.clone()))?;
            if text.is_empty() {
                return Err(Error::EmptyFile(file.path.clone()));
            }
            let before = prompt.clone();
            match how {
                Take::Changes => {
                    let (part, edited) =
                        changed_part(prompt, key, &text).ok_or(Error::ManyParts)?;
                    set_part(prompt, key, &part, edited);
                }
                Take::Global => prompt.base = merge(&prompt.base, &text),
                Take::Agent => {
                    let mode = Mode::Replace;
                    prompt
                        .additions
                        .insert(key.clone(), Addition { mode, text });
                }
            }
            let mut undo = Undo::default();
            undo.changed_prompt(before, prompt.clone());
            for (_, result) in self.write(sync, prompt, &[(agent, Some(seen))], &mut undo)? {
                result?;
            }
            Ok(undo)
        })
    }

    /// The versions kept of a file, newest first.
    ///
    /// # Errors
    /// When the journal cannot be read.
    pub fn snapshots(&self, path: &Path) -> Result<Vec<Snapshot>> {
        self.history.of(path)
    }

    /// The text of a version, with what is not UTF-8 replaced. Empty when there was no file.
    ///
    /// # Errors
    /// [`Error::SnapshotGone`] when newer versions have taken its place.
    pub fn read_snapshot(&self, snapshot: &Snapshot) -> Result<String> {
        let Some(digest) = snapshot.digest() else {
            return Ok(String::new());
        };
        let bytes = self.history.content(snapshot.path(), digest)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Puts a file back as a snapshot has it, which may mean removing it. `seen` is the
    /// digest of what the file holds now, or `None` when there is none.
    ///
    /// # Errors
    /// When the file is not what was seen, or the version is gone.
    pub fn restore(&self, snapshot: &Snapshot, seen: Option<&Digest>) -> Result<Undo> {
        let path = snapshot.path();
        self.transaction(|_, _| {
            Disk::read(path).expect(seen, path)?;
            let content = snapshot
                .digest()
                .map(|digest| self.history.content(path, digest))
                .transpose()?;
            self.write_one(path.to_path_buf(), content)
        })
    }

    pub(crate) fn write_one(&self, path: PathBuf, content: Option<Vec<u8>>) -> Result<Undo> {
        let mut undo = Undo::default();
        for (path, result) in self.history.apply(&Writes::from([(path, content)]))? {
            if let Some(change) = result? {
                undo.wrote(path, change);
            }
        }
        Ok(undo)
    }

    /// Runs `change` with both documents locked, and saves them if it succeeds. The sync
    /// document is always locked first.
    pub(crate) fn transaction<R>(
        &self,
        change: impl FnOnce(&mut SyncState, &mut Prompt) -> Result<R>,
    ) -> Result<R> {
        self.sync
            .update(|sync| self.prompt.update(|prompt| change(sync, prompt)))
    }

    /// Writes what each agent should get, unless its file already says it, and records it.
    /// A file that did not come from here needs the digest given with the agent.
    fn write(
        &self,
        sync: &mut SyncState,
        prompt: &Prompt,
        agents: &[(&Agent, Option<&Digest>)],
        undo: &mut Undo,
    ) -> Result<Vec<(AgentKey, Result<()>)>> {
        let mut writes = Writes::new();
        let mut writers = BTreeMap::new();
        let planned: Vec<_> = agents
            .iter()
            .map(|&(agent, replace)| {
                let file = match prompt_file(agent) {
                    Ok(file) => file,
                    Err(error) => return (agent, Err(error)),
                };
                let text = render(prompt, &agent.key);
                if text.is_empty() {
                    return (agent, Err(Error::EmptyPrompt));
                }
                let target = real_path(&file.path);
                let disk = Disk::read(&target);
                let digest = fingerprint(&text);
                if disk.fingerprint().as_ref() != Some(&digest) && !writes.contains_key(&target) {
                    let written = sync.files.get(&target).map(|written| &written.digest);
                    let enabled = sync.enabled.contains(&agent.key);
                    if status(enabled, written, &digest, &disk) != Status::NotSynced
                        && let Err(error) = disk.expect(replace, &file.path)
                    {
                        return (agent, Err(error));
                    }
                    writes.insert(target.clone(), Some(text.clone().into_bytes()));
                    writers.insert(target.clone(), agent.key.clone());
                }
                (agent, Ok((target, text, digest)))
            })
            .collect();

        let mut failures = BTreeMap::new();
        for (path, result) in self.history.apply(&writes)? {
            match result {
                Ok(Some(change)) => {
                    undo.wrote(path, change);
                }
                Ok(None) => {}
                Err(error) => {
                    failures.insert(path, Some(error));
                }
            }
        }

        let at = Timestamp::now();
        let results = planned.into_iter().map(|(agent, plan)| {
            let key = &agent.key;
            let result = plan.and_then(|(target, text, digest)| {
                if let Some(Some(bytes)) = writes.get(&target)
                    && bytes != text.as_bytes()
                {
                    return Err(Error::SharedFile {
                        with: writers[&target].clone(),
                        path: target,
                    });
                }
                if let Some(error) = failures.get_mut(&target) {
                    return Err(error.take().unwrap_or(Error::NotWritten(target)));
                }
                undo.record(sync, key, target, Written { digest, at });
                Ok(())
            });
            (key.clone(), result)
        });
        Ok(results.collect())
    }
}

fn prompt_file(agent: &Agent) -> Result<&PromptFile> {
    agent
        .prompt
        .as_ref()
        .map_err(|reason| Error::NoPromptFile(agent.key.clone(), *reason))
}
