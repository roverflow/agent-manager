//! The skills library: the folders of skills the user owns, and what they said about them.
//!
//! The folders on disk decide which skills exist. [`Catalog`] adds sources, tags, notes and
//! presets. Nothing else is stored, except an index of what each folder held when last read,
//! which can be deleted at any time.

#![forbid(unsafe_code)]

mod catalog;
mod error;
mod library;
mod manifest;
mod name;
#[cfg(test)]
mod tests;

pub use catalog::{Catalog, GitSource, Preset, Record, Source};
pub use error::{Error, Result};
pub use library::{Content, Library, NewSkill, Removed, Skill, Snapshot, Staged};
pub use manifest::{MANIFEST, Manifest, is_skill_dir};
pub use name::SkillName;
