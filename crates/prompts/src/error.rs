use std::path::{Path, PathBuf};

use am_agents::{AgentKey, NoPrompt};

use crate::disk::Unreadable;

/// Why a prompt or an instruction file was not changed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file could not be read or written, or one of the app's own documents is damaged.
    #[error(transparent)]
    Storage(#[from] am_storage::Error),
    /// The request names an agent that was not passed in.
    #[error("{0} is not a known agent")]
    UnknownAgent(AgentKey),
    /// The agent cannot be given a global prompt.
    #[error("{0} has no global instruction file")]
    NoPromptFile(AgentKey, NoPrompt),
    /// The prompt has nothing for this agent, and a file is never emptied.
    #[error("the prompt is empty")]
    EmptyPrompt,
    /// The file is not what the caller says the user saw.
    #[error("{} changed since you last looked at it", .0.display())]
    Changed(PathBuf),
    /// Something is there that cannot be read, so it is never written over.
    #[error("{path}: {why}", path = .0.display(), why = .1)]
    Unreadable(PathBuf, Unreadable),
    /// The user protected the file.
    #[error("{} is read-only", .0.display())]
    ReadOnly(PathBuf),
    /// There is nothing to take from the file.
    #[error("{} is empty", .0.display())]
    EmptyFile(PathBuf),
    /// There is no text to take from the file.
    #[error("{} is not UTF-8 text", .0.display())]
    NotText(PathBuf),
    /// The edits cannot be put back into one part of the prompt.
    #[error("the edits touch more than one part of the prompt")]
    ManyParts,
    /// Another agent in the same request writes something else to the same file.
    #[error("{} gets a different text for {with}", .path.display())]
    SharedFile {
        /// The file both use.
        path: PathBuf,
        /// The agent whose text went in.
        with: AgentKey,
    },
    /// The file is shared with an agent for which writing it failed.
    #[error("{} could not be written", .0.display())]
    NotWritten(PathBuf),
    /// Something happened after the change that was to be undone.
    #[error("this was changed again since, so it cannot be undone any more")]
    ChangedSince,
    /// Only the latest versions of a file are kept.
    #[error("that version of {} is no longer kept", .0.display())]
    SnapshotGone(PathBuf),
    /// Not one of the project's instruction files, or it leads outside the project.
    #[error("\"{0}\" is not an instruction file of this project")]
    NotInProject(String),
}

/// The result of a prompt operation.
pub type Result<T, E = Error> = std::result::Result<T, E>;

pub(crate) fn io(action: &'static str, path: &Path, source: std::io::Error) -> am_storage::Error {
    am_storage::Error::Io {
        action,
        path: path.to_path_buf(),
        source,
    }
}
