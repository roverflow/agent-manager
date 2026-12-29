use std::collections::{BTreeMap, BTreeSet};

use am_storage::Timestamp;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::name::SkillName;

/// What the user said about their skills. It is part of the backup, so it holds nothing that
/// is only true on one machine.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Catalog {
    /// By skill. A skill without a record has the default one, and a record whose folder is
    /// missing is kept.
    pub skills: BTreeMap<SkillName, Record>,
    /// In the user's order.
    pub presets: Vec<Preset>,
}

/// What is recorded about one skill.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    /// Where it came from.
    pub source: Source,
    /// The user's tags.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub tags: BTreeSet<String>,
    /// The user's note, or empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// When it came into the library.
    pub added_at: Timestamp,
    /// When its files were last replaced from the source.
    pub updated_at: Timestamp,
}

/// Where a skill came from, and so where updates come from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Source {
    /// A folder on some machine. There is nothing to update from.
    #[default]
    Local,
    /// A folder in a git repository.
    Git(GitSource),
}

/// A folder in a git repository, at the commit that is installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitSource {
    /// What `git clone` takes, without credentials.
    pub url: String,
    /// The skill's folder with `/`, or empty for the whole repository.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subpath: String,
    /// The branch or tag to follow, or the default branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The installed commit.
    pub revision: String,
}

/// A named group of skills.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    /// Unique among the presets.
    pub name: String,
    /// In the user's order.
    pub skills: Vec<SkillName>,
}

impl Catalog {
    /// The preset of that name.
    #[must_use]
    pub fn preset(&self, name: &str) -> Option<&Preset> {
        self.presets.iter().find(|preset| preset.name == name)
    }

    /// Renames a tag on every skill. Skills that have both keep one.
    pub fn rename_tag(&mut self, from: &str, to: &str) {
        for record in self.skills.values_mut() {
            if record.tags.remove(from) {
                record.tags.insert(to.to_owned());
            }
        }
    }

    /// Takes a tag off every skill.
    pub fn delete_tag(&mut self, tag: &str) {
        for record in self.skills.values_mut() {
            record.tags.remove(tag);
        }
    }

    pub(crate) fn check(&self) -> Result<()> {
        let mut seen = BTreeSet::new();
        for preset in &self.presets {
            if preset.name.trim().is_empty() || !seen.insert(&preset.name) {
                return Err(Error::PresetName(preset.name.clone()));
            }
        }
        Ok(())
    }
}
