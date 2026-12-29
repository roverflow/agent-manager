use std::io;
use std::path::{Path, PathBuf};

/// What went wrong with a file, and which one.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The operating system refused.
    #[error("cannot {action} {}: {source}", path.display())]
    Io {
        /// What was attempted, such as "read".
        action: &'static str,
        /// The file or folder concerned.
        path: PathBuf,
        /// The reason given by the system.
        source: io::Error,
    },
    /// A document exists but cannot be understood. It is never overwritten.
    #[error("{} is damaged: {source}", path.display())]
    Damaged {
        /// The document.
        path: PathBuf,
        /// Where parsing stopped.
        source: serde_json::Error,
    },
    /// Something is already at the destination.
    #[error("{} already exists", .0.display())]
    Occupied(PathBuf),
    /// The path has no parent folder or no name, such as `/`.
    #[error("{} cannot be used as a destination", .0.display())]
    NotAPlace(PathBuf),
    /// One of the two folders contains the other, so copying would never end.
    #[error("{} and {} are inside each other", .0.display(), .1.display())]
    Overlap(PathBuf, PathBuf),
    /// No such item in the trash.
    #[error("nothing in the trash is called {0}")]
    NotInTrash(String),
}

/// The result of a file operation.
pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    /// Whether the cause is that the file does not exist.
    #[must_use]
    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::Io { source, .. } if source.kind() == io::ErrorKind::NotFound)
    }
}

pub(crate) trait Context<T> {
    fn context(self, action: &'static str, path: &Path) -> Result<T>;
}

impl<T> Context<T> for io::Result<T> {
    fn context(self, action: &'static str, path: &Path) -> Result<T> {
        self.map_err(|source| Error::Io {
            action,
            path: path.to_path_buf(),
            source,
        })
    }
}
