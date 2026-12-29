use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use am_storage::Error;
use serde::Deserialize;

/// The file that makes a folder a skill.
pub const MANIFEST: &str = "SKILL.md";
/// Written by old tools, and still found on case-sensitive disks.
const OLD_MANIFEST: &str = "skill.md";

/// What a skill says about itself at the top of its `SKILL.md`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Manifest {
    /// The `name` field.
    #[serde(default)]
    pub name: Option<String>,
    /// The `description` field.
    #[serde(default)]
    pub description: Option<String>,
}

impl Manifest {
    /// Reads the manifest of a skill folder, or `None` when the folder is not a skill.
    ///
    /// # Errors
    /// When the file is there and cannot be read.
    pub fn read(dir: &Path) -> am_storage::Result<Option<Self>> {
        for name in [MANIFEST, OLD_MANIFEST] {
            let path = dir.join(name);
            match fs::read(&path) {
                Ok(bytes) => return Ok(Some(Self::parse(&String::from_utf8_lossy(&bytes)))),
                Err(error)
                    if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
                Err(source) => {
                    return Err(Error::Io {
                        action: "read",
                        path,
                        source,
                    });
                }
            }
        }
        Ok(None)
    }

    /// Reads the fields from the text of a `SKILL.md`. Agents accept front matter that is not
    /// quite YAML, such as an unquoted colon in a description, so this does as well.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let Some(front) = front_matter(text) else {
            return Self::default();
        };
        let parsed = serde_yaml_ng::from_str(front).unwrap_or_else(|_| Self {
            name: field(front, "name"),
            description: field(front, "description"),
        });
        let tidy = |text: Option<String>| {
            text.map(|text| text.trim().to_owned())
                .filter(|text| !text.is_empty())
        };
        Self {
            name: tidy(parsed.name),
            description: tidy(parsed.description),
        }
    }
}

/// Whether a folder is a skill.
#[must_use]
pub fn is_skill_dir(dir: &Path) -> bool {
    [MANIFEST, OLD_MANIFEST]
        .iter()
        .any(|name| dir.join(name).is_file())
}

fn front_matter(text: &str) -> Option<&str> {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    let rest = text.strip_prefix("---")?;
    let rest = &rest[rest.find('\n')? + 1..];
    let mut end = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return Some(&rest[..end]);
        }
        end += line.len();
    }
    None
}

fn field(front: &str, key: &str) -> Option<String> {
    front.lines().find_map(|line| {
        let value = line.strip_prefix(key)?.strip_prefix(':')?.trim();
        Some(value.trim_matches(['"', '\'']).to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> (Option<String>, Option<String>) {
        let manifest = Manifest::parse(text);
        (manifest.name, manifest.description)
    }

    #[test]
    fn reads_yaml_and_almost_yaml() {
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(
            parse("---\nname: pdf\ndescription: >\n  Reads\n  files\n---\nbody"),
            (some("pdf"), some("Reads files"))
        );
        assert_eq!(
            parse("---\r\nname: pdf\r\ndescription: Use when: always\r\n---\r\n"),
            (some("pdf"), some("Use when: always"))
        );
        assert_eq!(
            parse("# No front matter\n---\nname: x\n---\n"),
            (None, None)
        );
        assert_eq!(parse("---\nname: never closed\n"), (None, None));
    }
}
