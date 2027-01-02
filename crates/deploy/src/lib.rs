//! Survey agent folders, preview a batch with [`plan`], then apply it.
//! Only copies need records. A link identifies its source on disk.

#![forbid(unsafe_code)]

mod apply;
mod digests;
mod places;
mod plan;
mod survey;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use am_library::{Library, SkillName};
use am_storage::{Digest, Document, Trash, Tree};
use digests::Digests;
use serde::{Deserialize, Serialize};

pub use apply::{Item, Report, Withdrawn};
pub use places::Place;
pub use plan::{Action, Conflict, How, Plan, Reason, Request, Step, Want, plan, withdraw};
pub use survey::{Folder, State, Survey, Unreadable};

/// Deployments of one library on this machine.
#[derive(Debug)]
pub struct Deployer {
    skills: PathBuf,
    ledger: Document<Ledger>,
    trash: Trash,
    digests: Digests,
}

type Ledger = BTreeMap<PathBuf, Record>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    skill: SkillName,
    digest: Digest,
    #[serde(default)]
    fallback: bool,
}

impl Deployer {
    /// Opens the device's copy records. No agent folders are touched.
    ///
    /// # Errors
    /// When the ledger cannot be read or the library path cannot be resolved.
    pub fn new(library: &Library) -> Result<Self> {
        Ok(Self {
            skills: places::resolve(&library.skills_dir())?,
            ledger: Document::open(library.device_dir().join("copies.json"))?,
            trash: library.trash(),
            digests: Digests::default(),
        })
    }
}

fn digest(path: &Path) -> Result<Digest> {
    Ok(Tree::read(path)?.digest(path)?)
}

fn io(path: &Path, source: std::io::Error) -> Error {
    am_storage::Error::Io {
        action: "inspect",
        path: path.into(),
        source,
    }
    .into()
}

/// A failure for one path or for the batch as a whole.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A filesystem operation or ledger read failed.
    #[error(transparent)]
    Storage(#[from] am_storage::Error),
    /// A deployment would write inside the library or move the library itself.
    #[error("the destination overlaps the library at {}", .0.display())]
    Overlap(PathBuf),
    /// A path or its copy record changed since the survey.
    #[error("{} changed since the survey", .0.display())]
    Changed(PathBuf),
    /// Resolve these conflicts before applying any part of the batch.
    #[error("deployment blocked by {} conflicts", .0.len())]
    Conflicts(Vec<Conflict>),
    /// The source is missing or has no manifest.
    #[error("the library has no skill called {0}")]
    Missing(SkillName),
    /// Refresh left a locally edited copy untouched.
    #[error("{} has local edits", .0.display())]
    Edited(PathBuf),
    /// Files may have moved. The report includes any items that can be restored.
    #[error("could not save copy records: {source}")]
    Save {
        /// The failed ledger operation.
        source: am_storage::Error,
        /// Changes made before the save failed.
        report: Report,
    },
}

/// The result of a deployment operation.
pub type Result<T> = std::result::Result<T, Error>;
