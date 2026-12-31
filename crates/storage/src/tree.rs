use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::{Context, Result};

const IGNORED: &[&str] = &[".git", ".DS_Store", "Thumbs.db", "__pycache__"];
/// Some file systems store times in steps of two seconds.
const SETTLE: Duration = Duration::from_secs(2);

/// Changes whenever a file in a folder does, and is made without reading any.
///
/// It means nothing on another machine or for a copy of the folder. Use [`Digest`] for that.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Stamp(String);

impl Stamp {
    /// The stamp of one file, or `None` when it changed so recently that a further change might
    /// leave the same times behind. `meta` must be its own, not that of what it links to.
    #[must_use]
    pub fn of_file(meta: &Metadata) -> Option<Self> {
        let modified = modified_ns(meta);
        if modified > settled_ns() {
            return None;
        }
        let mut hasher = blake3::Hasher::new();
        hasher.update(&meta.len().to_le_bytes());
        hasher.update(&modified.to_le_bytes());
        hasher.update(&changed_ns(meta).to_le_bytes());
        Some(Self(hasher.finalize().to_hex().to_string()))
    }
}

/// Identifies the content of a folder: equal digests mean equal files, wherever they are.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Digest(String);

impl Digest {
    /// The digest of some bytes.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self(blake3::hash(bytes).to_hex().to_string())
    }

    /// The digest in hexadecimal.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What a tree entry is. Folders are not entries, so empty ones do not count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryKind {
    /// A regular file.
    File {
        /// Whether anyone may run it. Always false on Windows.
        executable: bool,
    },
    /// A symbolic link, with the path it holds. Links are never followed.
    Link(PathBuf),
}

/// One file or link in a [`Tree`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Relative to the folder, with `/` on every platform.
    pub path: String,
    /// File or link.
    pub kind: EntryKind,
    /// Size in bytes.
    pub len: u64,
    modified: u128,
    changed: i128,
}

/// The files of a folder, sorted by path. Version control data, compiled Python and
/// desktop clutter are left out, because tools create them without the user's doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    /// Every file and link.
    pub entries: Vec<Entry>,
}

impl Tree {
    /// Lists a folder without reading its files.
    ///
    /// # Errors
    /// When any part cannot be listed, so that unreadable is never taken for absent.
    pub fn read(dir: &Path) -> Result<Self> {
        let mut entries = Vec::new();
        let mut pending = vec![(dir.to_path_buf(), String::new())];
        while let Some((dir, prefix)) = pending.pop() {
            for item in fs::read_dir(&dir).context("list", &dir)? {
                let item = item.context("list", &dir)?;
                let name = item.file_name();
                let name = name.to_string_lossy();
                if IGNORED.contains(&name.as_ref()) || name.ends_with(".pyc") {
                    continue;
                }
                let path = format!("{prefix}{name}");
                let file = item.path();
                let meta = item.metadata().context("inspect", &file)?;
                if meta.is_dir() {
                    pending.push((file, format!("{path}/")));
                    continue;
                }
                let kind = if meta.is_symlink() {
                    EntryKind::Link(fs::read_link(&file).context("read", &file)?)
                } else {
                    EntryKind::File {
                        executable: is_executable(&meta),
                    }
                };
                entries.push(Entry {
                    path,
                    kind,
                    len: meta.len(),
                    modified: modified_ns(&meta),
                    changed: changed_ns(&meta),
                });
            }
        }
        entries.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        Ok(Self { entries })
    }

    /// The stamp of this state, or `None` when a file changed so recently that a further
    /// change might leave the same times behind.
    #[must_use]
    pub fn stamp(&self) -> Option<Stamp> {
        let newest = self.entries.iter().map(|entry| entry.modified).max();
        if newest.is_some_and(|newest| newest > settled_ns()) {
            return None;
        }
        let mut hasher = blake3::Hasher::new();
        for entry in &self.entries {
            hash_name(&mut hasher, entry);
            hasher.update(&entry.len.to_le_bytes());
            hasher.update(&entry.modified.to_le_bytes());
            hasher.update(&entry.changed.to_le_bytes());
        }
        Some(Stamp(hasher.finalize().to_hex().to_string()))
    }

    /// Reads every file. `dir` is the folder this tree was read from.
    ///
    /// # Errors
    /// When a file cannot be read, including one that is gone since.
    pub fn digest(&self, dir: &Path) -> Result<Digest> {
        self.digest_with(|entry| {
            let path = dir.join(&entry.path);
            fs::read(&path).context("read", &path)
        })
    }

    /// The digest, with `content` to get the bytes of each file.
    pub(crate) fn digest_with(
        &self,
        mut content: impl FnMut(&Entry) -> Result<Vec<u8>>,
    ) -> Result<Digest> {
        let mut hasher = blake3::Hasher::new();
        for entry in &self.entries {
            hash_name(&mut hasher, entry);
            if matches!(entry.kind, EntryKind::File { .. }) {
                hasher.update(blake3::hash(&content(entry)?).as_bytes());
            }
        }
        Ok(Digest(hasher.finalize().to_hex().to_string()))
    }

    /// The size of all files together.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.entries.iter().map(|entry| entry.len).sum()
    }
}

fn hash_name(hasher: &mut blake3::Hasher, entry: &Entry) {
    let (tag, detail) = match &entry.kind {
        EntryKind::File { executable: false } => (0_u8, None),
        EntryKind::File { executable: true } => (1, None),
        EntryKind::Link(target) => (2, Some(target.to_string_lossy())),
    };
    for text in [Some(entry.path.as_str()), detail.as_deref()]
        .into_iter()
        .flatten()
    {
        hasher.update(text.as_bytes());
        hasher.update(&[0]);
    }
    hasher.update(&[tag]);
}

/// Files modified after this may change again without that showing in their times.
fn settled_ns() -> u128 {
    SystemTime::now()
        .checked_sub(SETTLE)
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |time| time.as_nanos())
}

fn modified_ns(meta: &Metadata) -> u128 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |time| time.as_nanos())
}

#[cfg(unix)]
fn changed_ns(meta: &Metadata) -> i128 {
    use std::os::unix::fs::MetadataExt;
    i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec())
}

/// Windows has no time of the last change that a program cannot set, but a file that was
/// replaced has a new creation time.
#[cfg(windows)]
fn changed_ns(meta: &Metadata) -> i128 {
    use std::os::windows::fs::MetadataExt;
    i128::from(meta.creation_time())
}

#[cfg(not(any(unix, windows)))]
fn changed_ns(_: &Metadata) -> i128 {
    0
}

#[cfg(unix)]
fn is_executable(meta: &Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_: &Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    fn age(path: &Path, seconds: u64) {
        let time = SystemTime::now() - Duration::from_secs(seconds);
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    #[test]
    fn a_stamp_notices_a_same_size_edit_and_a_fresh_file_has_none() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("SKILL.md");
        fs::write(&file, "one").unwrap();
        assert_eq!(Tree::read(dir.path()).unwrap().stamp(), None);

        age(&file, 60);
        let before = Tree::read(dir.path()).unwrap().stamp().unwrap();
        assert_eq!(
            Tree::read(dir.path()).unwrap().stamp(),
            Some(before.clone())
        );

        fs::write(&file, "two").unwrap();
        age(&file, 30);
        assert_ne!(Tree::read(dir.path()).unwrap().stamp(), Some(before));
    }

    #[test]
    fn a_digest_depends_on_content_and_names_but_not_on_place_or_clutter() {
        let make = |name: &str, text: &str| {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir(dir.path().join("sub")).unwrap();
            fs::write(dir.path().join("sub").join(name), text).unwrap();
            dir
        };
        let digest = |dir: &Path| Tree::read(dir).unwrap().digest(dir).unwrap();
        let first = make("a", "text");
        let same = make("a", "text");
        fs::create_dir(same.path().join(".git")).unwrap();
        fs::write(same.path().join(".git/HEAD"), "x").unwrap();

        assert_eq!(digest(first.path()), digest(same.path()));
        assert_ne!(digest(first.path()), digest(make("b", "text").path()));
        assert_ne!(digest(first.path()), digest(make("a", "other").path()));
    }
}
