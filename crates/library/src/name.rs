use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::Error;

const MAX_BYTES: usize = 128;
const RESERVED: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// The name of a skill's folder, which identifies the skill everywhere.
///
/// It is one plain path component on every platform, so joining it to a folder never leads
/// out of that folder.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SkillName(String);

impl SkillName {
    /// Accepts a name as it is.
    ///
    /// # Errors
    /// [`Error::BadName`] when some platform could not store a folder of that name.
    pub fn new(name: impl Into<String>) -> Result<Self, Error> {
        let name = name.into();
        let stem = name.split('.').next().unwrap_or_default();
        let bad = name.is_empty()
            || name.len() > MAX_BYTES
            || name.starts_with(['.', ' '])
            || name.ends_with(['.', ' '])
            || name.contains(|c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c))
            || RESERVED.iter().any(|word| stem.eq_ignore_ascii_case(word));
        if bad {
            Err(Error::BadName(name))
        } else {
            Ok(Self(name))
        }
    }

    /// Makes a name out of a title, replacing what a folder name cannot have.
    ///
    /// # Errors
    /// [`Error::BadName`] when nothing usable is left.
    pub fn from_title(title: &str) -> Result<Self, Error> {
        let name: String = title
            .trim()
            .chars()
            .map(|c| {
                if c.is_control() || c.is_whitespace() || r#"/\:*?"<>|"#.contains(c) {
                    '-'
                } else {
                    c
                }
            })
            .collect();
        Self::new(name.trim_matches(['.', '-']))
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Equal for names that some file systems cannot tell apart.
    #[must_use]
    pub fn folded(&self) -> String {
        self.0.to_lowercase()
    }
}

impl TryFrom<String> for SkillName {
    type Error = Error;

    fn try_from(name: String) -> Result<Self, Error> {
        Self::new(name)
    }
}

impl From<SkillName> for String {
    fn from(name: SkillName) -> Self {
        name.0
    }
}

impl fmt::Display for SkillName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<std::path::Path> for SkillName {
    fn as_ref(&self) -> &std::path::Path {
        self.0.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_never_leads_out_of_a_folder() {
        for bad in [
            "", ".", "..", "a/b", r"a\b", "C:", ".git", "nul", "NUL.txt", "a.",
        ] {
            assert!(SkillName::new(bad).is_err(), "{bad:?}");
        }
        assert!(serde_json::from_str::<SkillName>("\"../x\"").is_err());
        for good in ["pdf", "web-design_2", "技能", "a.b"] {
            assert!(SkillName::new(good).is_ok(), "{good:?}");
        }
    }

    #[test]
    fn a_title_becomes_a_name() {
        let name = |title| SkillName::from_title(title).unwrap().to_string();
        assert_eq!(name(" My Skill: v2 "), "My-Skill--v2");
        assert_eq!(name("../../etc"), "etc");
        assert!(SkillName::from_title("...").is_err());
    }
}
