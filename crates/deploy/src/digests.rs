use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use am_storage::{Digest, Stamp, Tree};

use crate::Result;

/// The digests of folders that were read before, for as long as their files keep the same times.
/// Opening every file of every copy is most of the time a survey takes, above all on Windows.
///
/// Good enough to show what is there. Read the files again before replacing them.
#[derive(Debug, Default)]
pub(crate) struct Digests(Mutex<HashMap<PathBuf, (Stamp, Digest)>>);

impl Digests {
    pub(crate) fn of(&self, dir: &Path) -> Result<Digest> {
        let tree = Tree::read(dir)?;
        let stamp = tree.stamp();
        if let Some((known, digest)) = self.lock().get(dir)
            && Some(known) == stamp.as_ref()
        {
            return Ok(digest.clone());
        }
        let digest = tree.digest(dir)?;
        if let Some(stamp) = stamp {
            self.lock()
                .insert(dir.to_path_buf(), (stamp, digest.clone()));
        }
        Ok(digest)
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<PathBuf, (Stamp, Digest)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
