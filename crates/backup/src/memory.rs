use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use am_storage::{Stamp, Tree};

use crate::{Result, Status};

/// The files in `.git` that say what is committed, staged, fetched and connected.
const GIT_FILES: [&str; 4] = ["HEAD", "index", "config", "packed-refs"];
const GIT_FOLDERS: [&str; 2] = ["refs", "info"];

/// The last [`Status`] of one library and what the files looked like then. Starting git takes
/// long on Windows and macOS, and most of the time nothing changed.
#[derive(Debug, Default)]
pub struct Memory(Mutex<Option<Remembered>>);

#[derive(Debug)]
struct Remembered {
    evidence: Option<Evidence>,
    status: Status,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Evidence(Vec<Option<Stamp>>);

impl Memory {
    pub(crate) fn last(&self) -> Option<Status> {
        self.lock().as_ref().map(|known| known.status.clone())
    }

    pub(crate) fn status_for(&self, evidence: Option<&Evidence>) -> Option<Status> {
        let known = self.lock();
        let known = known.as_ref()?;
        (evidence.is_some() && known.evidence.as_ref() == evidence).then(|| known.status.clone())
    }

    pub(crate) fn keep(&self, evidence: Option<Evidence>, status: &Status) {
        *self.lock() = Some(Remembered {
            evidence,
            status: status.clone(),
        });
    }

    fn lock(&self) -> MutexGuard<'_, Option<Remembered>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What a status depends on, without reading any file. `None` when something changed so
/// recently that a further change might not show.
pub(crate) fn evidence(dir: &Path) -> Result<Option<Evidence>> {
    let git = dir.join(".git");
    let mut stamps = Vec::new();
    let content = crate::CONTENT[1..].iter().map(|name| dir.join(name));
    for file in GIT_FILES.iter().map(|name| git.join(name)).chain(content) {
        let Some(meta) = present(fs::symlink_metadata(&file))? else {
            stamps.push(None);
            continue;
        };
        let Some(stamp) = Stamp::of_file(&meta) else {
            return Ok(None);
        };
        stamps.push(Some(stamp));
    }
    let skills = dir.join(crate::CONTENT[0]);
    for folder in GIT_FOLDERS
        .iter()
        .map(|name| git.join(name))
        .chain([skills])
    {
        let Some(tree) = present(fs::symlink_metadata(&folder))?
            .map(|_| Tree::read(&folder))
            .transpose()?
        else {
            stamps.push(None);
            continue;
        };
        let Some(stamp) = tree.stamp() else {
            return Ok(None);
        };
        stamps.push(Some(stamp));
    }
    Ok(Some(Evidence(stamps)))
}

fn present<T>(result: std::io::Result<T>) -> Result<Option<T>> {
    match result {
        Ok(found) => Ok(Some(found)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}
