use am_library::SkillName;
use std::io;

/// An operation that failed. A failed push leaves local history intact.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Git could not start or a filesystem operation failed.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The library refused the change.
    #[error(transparent)]
    Library(#[from] am_library::Error),
    /// A file could not be safely stored.
    #[error(transparent)]
    Storage(#[from] am_storage::Error),
    /// A document could not be read.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// Git's diagnostic, with URL credentials removed.
    #[error("Git failed: {0}")]
    Git(String),
    /// Another writer updated the remote during a push.
    #[error("The remote changed during the push. {0}")]
    PushRace(String),
    /// Git did not finish the network operation in time.
    #[error("Git timed out")]
    Timeout,
    /// The output was not in the requested Git format.
    #[error("Unexpected output from Git")]
    InvalidOutput,
    /// A path cannot safely enter this library.
    #[error("Invalid backup path: {0}")]
    InvalidTree(String),
    /// Credential helpers and SSH must supply credentials.
    #[error(
        "Remove credentials and query parameters from the URL. Use a Git credential helper or SSH."
    )]
    Credentials,
    /// The remote cannot be used as a Git URL.
    #[error("Invalid Git remote")]
    InvalidRemote,
    /// No remote has been configured.
    #[error("Connect a remote before syncing")]
    Disconnected,
    /// No pending version remains for this skill.
    #[error("No pending version for {0}")]
    NoConflict(SkillName),
}

pub(crate) type Result<T> = std::result::Result<T, Error>;
