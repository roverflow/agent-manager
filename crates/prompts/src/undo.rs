//! What it takes to take an operation back, and doing so.

use std::collections::BTreeMap;
use std::path::PathBuf;

use am_agents::AgentKey;

use crate::error::{Error, Result};
use crate::history::{Change, FileChange};
use crate::prompt::Prompt;
use crate::sync::{Prompts, SyncState, Written};

/// Takes one operation back. It knows what the operation left behind, and
/// [`Prompts::undo`] refuses when anything of that has changed since.
#[derive(Debug, Clone, Default)]
pub struct Undo {
    prompt: Option<Change<Prompt>>,
    enabled: BTreeMap<AgentKey, Change<bool>>,
    written: BTreeMap<PathBuf, Change<Option<Written>>>,
    files: BTreeMap<PathBuf, FileChange>,
}

impl Undo {
    pub(crate) fn changed_prompt(&mut self, before: Prompt, after: Prompt) {
        self.prompt = Some(Change { before, after });
    }

    pub(crate) fn wrote(&mut self, path: PathBuf, change: FileChange) {
        self.files.insert(path, change);
    }

    /// Notes in `sync` that an agent now has what is in `target`. The first `before` of a
    /// file or agent stays when several agents in one operation share it.
    pub(crate) fn record(
        &mut self,
        sync: &mut SyncState,
        agent: &AgentKey,
        target: PathBuf,
        now: Written,
    ) {
        let enabled = Change {
            before: !sync.enabled.insert(agent.clone()),
            after: true,
        };
        self.enabled.entry(agent.clone()).or_insert(enabled);
        let previous = sync.files.insert(target.clone(), now.clone());
        let change = self.written.entry(target).or_insert(Change {
            before: previous,
            after: None,
        });
        change.after = Some(now);
    }

    fn is_as_left(&self, sync: &SyncState, prompt: &Prompt) -> bool {
        let prompt_is = self.prompt.as_ref().is_none_or(|c| *prompt == c.after);
        let mut enabled = self.enabled.iter();
        let mut written = self.written.iter();
        prompt_is
            && enabled.all(|(key, c)| sync.enabled.contains(key) == c.after)
            && written.all(|(path, c)| sync.files.get(path) == c.after.as_ref())
    }
}

impl Prompts {
    /// Takes an operation back: all of it, or nothing.
    ///
    /// # Errors
    /// [`Error::ChangedSince`] when something it left behind has changed.
    pub fn undo(&self, undo: Undo) -> Result<()> {
        self.transaction(|sync, prompt| {
            if !undo.is_as_left(sync, prompt) {
                return Err(Error::ChangedSince);
            }
            self.history.revert(&undo.files)?;
            if let Some(change) = undo.prompt {
                *prompt = change.before;
            }
            for (key, change) in undo.enabled {
                if change.before {
                    sync.enabled.insert(key);
                } else {
                    sync.enabled.remove(&key);
                }
            }
            for (path, change) in undo.written {
                match change.before {
                    Some(written) => sync.files.insert(path, written),
                    None => sync.files.remove(&path),
                };
            }
            Ok(())
        })
    }
}
