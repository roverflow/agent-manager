//! The only way this crate writes or removes a user's file, so that there is always a version
//! to go back to.
//!
//! Contents are stored once per digest; a journal says which file held which, and when.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use am_storage::{Digest, Document, Timestamp, write_atomic};
use serde::{Deserialize, Serialize};

use crate::disk::{Disk, real_path};
use crate::error::{Error, Result};

const KEPT_PER_FILE: usize = 50;

/// What a file held before it was written or removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    path: PathBuf,
    version: Version,
}

impl Snapshot {
    /// The file, with links followed.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Of what it held. `None` when there was no file.
    #[must_use]
    pub fn digest(&self) -> Option<&Digest> {
        self.version.digest.as_ref()
    }

    /// When it was replaced.
    #[must_use]
    pub fn at(&self) -> Timestamp {
        self.version.at
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Version {
    digest: Option<Digest>,
    at: Timestamp,
}

/// Oldest first.
type Journal = BTreeMap<PathBuf, Vec<Version>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Change<T> {
    pub(crate) before: T,
    pub(crate) after: T,
}

/// Digests of file contents, before and after a write. `None` is no file.
pub(crate) type FileChange = Change<Option<Digest>>;

/// New content by file, where `None` removes it.
pub(crate) type Writes = BTreeMap<PathBuf, Option<Vec<u8>>>;

/// Callers must not call [`History::apply`] from two threads or processes at once: they hold
/// the lock of the sync document meanwhile.
#[derive(Debug)]
pub(crate) struct History {
    dir: PathBuf,
    journal: Document<Journal>,
}

impl History {
    pub(crate) fn open(dir: PathBuf) -> Result<Self> {
        let journal = Document::open(dir.join("journal.json"))?;
        Ok(Self { dir, journal })
    }

    /// Latest first.
    pub(crate) fn of(&self, path: &Path) -> Result<Vec<Snapshot>> {
        let path = real_path(path);
        let journal = self.journal.read()?;
        let versions = journal.get(&path).map_or(&[][..], Vec::as_slice);
        Ok(versions
            .iter()
            .rev()
            .map(|version| Snapshot {
                path: path.clone(),
                version: version.clone(),
            })
            .collect())
    }

    pub(crate) fn content(&self, path: &Path, digest: &Digest) -> Result<Vec<u8>> {
        let blob = self.dir.join(digest.as_str());
        fs::read(&blob).map_err(|source| match source.kind() {
            ErrorKind::NotFound => Error::SnapshotGone(path.to_path_buf()),
            _ => crate::error::io("read", &blob, source).into(),
        })
    }

    /// Writes or removes each file, after saving what is there. A file that already is as
    /// wanted is left alone and has no change. The outer error means nothing was written.
    pub(crate) fn apply(
        &self,
        writes: &Writes,
    ) -> Result<BTreeMap<PathBuf, Result<Option<FileChange>>>> {
        let mut results = BTreeMap::new();
        let mut pending = Vec::new();
        for (path, content) in writes {
            match current(path, content.as_deref()) {
                Ok(Some(now)) => pending.push((path, content.as_deref(), now)),
                Ok(None) => {
                    results.insert(path.clone(), Ok(None));
                }
                Err(error) => {
                    results.insert(path.clone(), Err(error));
                }
            }
        }
        if pending.is_empty() {
            return Ok(results);
        }

        self.create_private_dir()?;
        let at = Timestamp::now();
        let mut saved = Vec::with_capacity(pending.len());
        for (path, content, now) in pending {
            let before = now.map(|bytes| self.keep(&bytes)).transpose()?;
            saved.push((path, content, before));
        }
        self.journal.update(|journal| {
            for (path, _, before) in &saved {
                let version = Version {
                    digest: before.clone(),
                    at,
                };
                journal.entry((*path).clone()).or_default().push(version);
            }
            Ok::<_, Error>(())
        })?;

        let mut failed = Vec::new();
        for (path, content, before) in saved {
            let written = match content {
                Some(bytes) => write_atomic(path, bytes),
                None => {
                    fs::remove_file(path).map_err(|source| crate::error::io("remove", path, source))
                }
            };
            let result = match written {
                Ok(()) => Ok(Some(Change {
                    before,
                    after: content.map(Digest::of),
                })),
                Err(error) => {
                    failed.push(path.clone());
                    Err(error.into())
                }
            };
            results.insert(path.clone(), result);
        }
        self.tidy(writes, &failed)?;
        Ok(results)
    }

    /// Puts files back as they were before `changes`: all of them, or none.
    pub(crate) fn revert(&self, changes: &BTreeMap<PathBuf, FileChange>) -> Result<()> {
        let mut writes = Writes::new();
        for (path, change) in changes {
            let disk = Disk::read(path);
            if matches!(disk, Disk::Unreadable(_)) || disk.digest() != change.after.as_ref() {
                return Err(Error::ChangedSince);
            }
            writes.insert(path.clone(), self.before(path, change)?);
        }

        let mut done = Writes::new();
        let mut first_error = None;
        for (path, result) in self.apply(&writes)? {
            match result {
                Ok(Some(change)) => {
                    let content = self.before(&path, &change)?;
                    done.insert(path, content);
                }
                Ok(None) => {}
                Err(error) => first_error = first_error.or(Some(error)),
            }
        }
        let Some(error) = first_error else {
            return Ok(());
        };
        for result in self.apply(&done)?.into_values() {
            result?;
        }
        Err(error)
    }

    fn before(&self, path: &Path, change: &FileChange) -> Result<Option<Vec<u8>>> {
        let digest = change.before.as_ref();
        digest.map(|digest| self.content(path, digest)).transpose()
    }

    fn keep(&self, bytes: &[u8]) -> Result<Digest> {
        let digest = Digest::of(bytes);
        let blob = self.dir.join(digest.as_str());
        if !blob.exists() {
            write_atomic(&blob, bytes)?;
        }
        Ok(digest)
    }

    /// Forgets the versions of writes that did not happen, and the ones past the limit.
    fn tidy(&self, writes: &Writes, failed: &[PathBuf]) -> Result<()> {
        let journal = self.journal.read()?;
        let too_long = writes
            .keys()
            .any(|path| journal.get(path).is_some_and(|v| v.len() > KEPT_PER_FILE));
        if failed.is_empty() && !too_long {
            return Ok(());
        }
        let unused = self.journal.update(|journal| {
            let mut dropped = BTreeSet::new();
            for path in failed {
                let version = journal.get_mut(path).and_then(Vec::pop);
                dropped.extend(version.and_then(|version| version.digest));
            }
            for path in writes.keys() {
                if let Some(versions) = journal.get_mut(path) {
                    let extra = versions.len().saturating_sub(KEPT_PER_FILE);
                    dropped.extend(versions.drain(..extra).filter_map(|version| version.digest));
                }
            }
            for version in journal.values().flatten() {
                if let Some(digest) = &version.digest {
                    dropped.remove(digest);
                }
            }
            Ok::<_, Error>(dropped)
        })?;
        for digest in unused {
            let blob = self.dir.join(digest.as_str());
            if let Err(source) = fs::remove_file(&blob)
                && source.kind() != ErrorKind::NotFound
            {
                return Err(crate::error::io("remove", &blob, source).into());
            }
        }
        Ok(())
    }

    /// Prompts are private: agents keep theirs in folders only the user can read.
    fn create_private_dir(&self) -> Result<()> {
        fs::create_dir_all(&self.dir)
            .map_err(|source| crate::error::io("create", &self.dir, source))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))
                .map_err(|source| crate::error::io("protect", &self.dir, source))?;
        }
        Ok(())
    }
}

/// What to save before writing `wanted`, or `None` when there is nothing to do.
fn current(path: &Path, wanted: Option<&[u8]>) -> Result<Option<Option<Vec<u8>>>> {
    let now = match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(source) => return Err(crate::error::io("read", path, source).into()),
    };
    if now.as_deref() == wanted {
        return Ok(None);
    }
    if now.is_some() {
        let meta =
            fs::metadata(path).map_err(|source| crate::error::io("inspect", path, source))?;
        if meta.permissions().readonly() {
            return Err(Error::ReadOnly(path.to_path_buf()));
        }
    }
    Ok(Some(now))
}
