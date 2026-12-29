//! What each agent's file looks like next to the prompt. Worked out, never stored.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use am_agents::{Agent, AgentKey, NoPrompt, PromptFile};
use am_storage::{Digest, Timestamp, par_map};

use crate::disk::{Disk, fingerprint, real_path};
use crate::prompt::{Part, Prompt, changed_part, render};
use crate::sync::SyncState;

/// The prompt and every agent.
#[derive(Debug, Clone)]
pub struct State {
    /// What the user wrote.
    pub prompt: Arc<Prompt>,
    /// One for each agent passed in, in the same order.
    pub agents: Vec<AgentState>,
}

/// Where one agent stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentState {
    /// Which agent.
    pub key: AgentKey,
    /// Whether the user asked for it to be synced on this machine.
    pub enabled: bool,
    /// Its file, or why it has none.
    pub file: Result<FileState, NoPrompt>,
}

/// An agent's instruction file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileState {
    /// Where the prompt goes.
    pub path: PathBuf,
    /// How the file compares with the prompt.
    pub status: Status,
    /// What it holds.
    pub disk: Disk,
    /// When it was last written or taken over here.
    pub synced_at: Option<Timestamp>,
    /// The one part that taking the edits back would change. Only when drifted.
    pub changed_part: Option<Part>,
    /// The agent ignores what is longer, in characters.
    pub char_limit: Option<usize>,
    /// Whether what a sync would write is longer than that.
    pub over_limit: bool,
    /// The file the agent reads instead, when there is one with text in it.
    pub overridden_by: Option<PathBuf>,
    /// Other agents in use with the very same file.
    pub same_file_as: Vec<AgentKey>,
    /// Other synced agents whose file this agent reads as well.
    pub also_reads: Vec<AgentKey>,
}

/// How a file compares with what this agent should get.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// It says what the prompt says.
    Synced,
    /// It was edited after it was last written.
    Drifted,
    /// Off, never written, or the prompt changed since. A sync loses nothing.
    NotSynced,
    /// It has content that never came from here.
    External,
}

/// `written` is the fingerprint of what was last put in this file, `wanted` of what the
/// agent should get now.
pub(crate) fn status(
    enabled: bool,
    written: Option<&Digest>,
    wanted: &Digest,
    disk: &Disk,
) -> Status {
    let now = disk.fingerprint();
    let readable = !matches!(disk, Disk::Unreadable(_));
    let never_written = !enabled || written.is_none();
    if enabled && now.as_ref() == Some(wanted) {
        Status::Synced
    } else if (readable && now.as_ref() == written) || (never_written && disk.is_blank()) {
        Status::NotSynced
    } else if never_written {
        Status::External
    } else {
        Status::Drifted
    }
}

struct Seen {
    state: AgentState,
    in_use: bool,
    real: Option<PathBuf>,
    also: Vec<PathBuf>,
}

pub(crate) fn describe(prompt: Arc<Prompt>, sync: &SyncState, agents: &[Agent]) -> State {
    let mut seen = par_map(agents, |agent| {
        let enabled = sync.enabled.contains(&agent.key);
        let (file, real, also) = match &agent.prompt {
            Err(reason) => (Err(*reason), None, Vec::new()),
            Ok(file) => {
                let real = real_path(&file.path);
                let state = file_state(&prompt, sync, &agent.key, file, &real);
                let also = file.also_reads.iter().map(|path| real_path(path)).collect();
                (Ok(state), Some(real), also)
            }
        };
        Seen {
            state: AgentState {
                key: agent.key.clone(),
                enabled,
                file,
            },
            in_use: agent.installed && agent.enabled,
            real,
            also,
        }
    });

    let relations: Vec<(Vec<AgentKey>, Vec<AgentKey>)> = seen
        .iter()
        .map(|one| {
            let Some(real) = &one.real else {
                return (Vec::new(), Vec::new());
            };
            let (mut same_file_as, mut also_reads) = (Vec::new(), Vec::new());
            for other in seen
                .iter()
                .filter(|other| other.in_use && other.state.key != one.state.key)
            {
                let Some(other_real) = &other.real else {
                    continue;
                };
                if other_real == real {
                    same_file_as.push(other.state.key.clone());
                }
                if other.state.enabled && one.also.contains(other_real) {
                    also_reads.push(other.state.key.clone());
                }
            }
            (same_file_as, also_reads)
        })
        .collect();
    for (one, (same_file_as, also_reads)) in seen.iter_mut().zip(relations) {
        if let Ok(file) = &mut one.state.file {
            file.same_file_as = same_file_as;
            file.also_reads = also_reads;
        }
    }

    State {
        agents: seen.into_iter().map(|one| one.state).collect(),
        prompt,
    }
}

fn file_state(
    prompt: &Prompt,
    sync: &SyncState,
    key: &AgentKey,
    file: &PromptFile,
    real: &Path,
) -> FileState {
    let disk = Disk::read(&file.path);
    let wanted = render(prompt, key);
    let written = sync.files.get(real);
    let status = status(
        sync.enabled.contains(key),
        written.map(|written| &written.digest),
        &fingerprint(&wanted),
        &disk,
    );
    let changed_part = disk
        .text()
        .filter(|_| status == Status::Drifted)
        .and_then(|text| changed_part(prompt, key, text))
        .map(|(part, _)| part);
    FileState {
        path: file.path.clone(),
        status,
        synced_at: written.map(|written| written.at),
        changed_part,
        char_limit: file.char_limit,
        over_limit: file
            .char_limit
            .is_some_and(|limit| wanted.chars().count() > limit),
        overridden_by: file
            .override_path
            .clone()
            .filter(|path| !Disk::read(path).is_blank()),
        disk,
        same_file_as: Vec::new(),
        also_reads: Vec::new(),
    }
}
