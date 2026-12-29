use std::path::PathBuf;

use crate::name::SkillName;

/// Why the library refused or failed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file could not be read or changed.
    #[error(transparent)]
    Storage(#[from] am_storage::Error),
    /// The text cannot be a folder name on every platform.
    #[error("\"{0}\" cannot be the name of a skill")]
    BadName(String),
    /// The library has a skill of that name, perhaps in other upper and lower case.
    #[error("the library already has a skill called {0}")]
    Exists(SkillName),
    /// The library has no such skill.
    #[error("the library has no skill called {0}")]
    NoSkill(SkillName),
    /// The folder has no `SKILL.md`.
    #[error("{} has no SKILL.md", .0.display())]
    NotASkill(PathBuf),
    /// Preset names must be there and differ from each other.
    #[error("there can be only one preset called \"{0}\", and it needs a name")]
    PresetName(String),
}

/// The result of a library operation.
pub type Result<T, E = Error> = std::result::Result<T, E>;
