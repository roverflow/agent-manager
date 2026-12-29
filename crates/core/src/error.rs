use std::path::PathBuf;

use crate::remove::Removal;

/// Why something could not be done.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file could not be read or changed.
    #[error(transparent)]
    Storage(#[from] am_storage::Error),
    /// The library refused or failed.
    #[error(transparent)]
    Library(#[from] am_library::Error),
    /// The settings about agents cannot be used.
    #[error(transparent)]
    Agents(#[from] am_agents::Error),
    /// Skills could not be put in or taken out of an agent's folder.
    #[error(transparent)]
    Deploy(#[from] am_deploy::Error),
    /// Skills could not be fetched from their source.
    #[error(transparent)]
    Sources(#[from] am_sources::Error),
    /// The global prompt could not be read.
    #[error(transparent)]
    Prompts(#[from] am_prompts::Error),
    /// Backup or sync failed.
    #[error(transparent)]
    Backup(#[from] am_backup::Error),
    /// A project must be an absolute path, and listed once.
    #[error("{} cannot be added as a project", .0.display())]
    Project(PathBuf),
    /// Removing skills stopped halfway.
    #[error("the skills are still in the library, but some agents lost theirs: {source}")]
    Incomplete {
        /// Why it stopped.
        source: Box<Error>,
        /// What was done, for [`crate::App::undo_remove`].
        done: Box<Removal>,
    },
    /// Everything the action did was undone or replaced since.
    #[error("there is nothing left to undo")]
    NothingToUndo,
    /// There is nothing at this path to bring into the library.
    #[error("{} is not a skill waiting to be adopted", .0.display())]
    NotForeign(PathBuf),
}

/// The result of an operation.
pub type Result<T, E = Error> = std::result::Result<T, E>;
