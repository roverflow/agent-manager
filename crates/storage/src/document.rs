use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::{Context, Error, Result};
use crate::place::{parent_of, write_atomic};

/// A JSON file that several processes read and change.
///
/// Reading costs one file inspection when nothing changed. Changes are made under a lock on
/// the newest content and replace the file in one step, so none is lost or half seen. A file
/// that cannot be parsed is an error, never an empty document.
#[derive(Debug)]
pub struct Document<T> {
    path: PathBuf,
    loaded: Mutex<Loaded<T>>,
}

#[derive(Debug)]
struct Loaded<T> {
    version: Option<Version>,
    value: Arc<T>,
}

/// Tells one state of the file from another. Every write makes a new file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Version {
    modified: SystemTime,
    len: u64,
    file: u64,
}

impl<T: Default + Clone + PartialEq + Serialize + DeserializeOwned> Document<T> {
    /// Opens a document. A missing file is the default value until the first change.
    ///
    /// # Errors
    /// [`Error::Damaged`] when the file cannot be parsed.
    pub fn open(path: PathBuf) -> Result<Self> {
        let document = Self {
            path,
            loaded: Mutex::new(Loaded {
                version: None,
                value: Arc::default(),
            }),
        };
        document.read()?;
        Ok(document)
    }

    /// The current value, including changes by other processes.
    ///
    /// # Errors
    /// When the file changed and cannot be read or parsed.
    pub fn read(&self) -> Result<Arc<T>> {
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        self.reload(&mut loaded)?;
        Ok(Arc::clone(&loaded.value))
    }

    /// Changes the value, unless `change` fails. Other processes and threads wait meanwhile,
    /// so files that belong to the document can be moved inside `change`.
    ///
    /// # Errors
    /// What `change` returns, or the failure to save. Nothing is saved then.
    pub fn update<R, E: From<Error>>(
        &self,
        change: impl FnOnce(&mut T) -> Result<R, E>,
    ) -> Result<R, E> {
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        let _lock = self.lock()?;
        self.reload(&mut loaded)?;

        let mut value = T::clone(&loaded.value);
        let result = change(&mut value)?;
        if value != *loaded.value {
            let mut json = serde_json::to_vec_pretty(&value).map_err(|source| Error::Damaged {
                path: self.path.clone(),
                source,
            })?;
            json.push(b'\n');
            write_atomic(&self.path, &json)?;
            loaded.value = Arc::new(value);
            loaded.version = version_of(&self.path)?;
        }
        Ok(result)
    }

    /// Where the document is stored.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn reload(&self, loaded: &mut Loaded<T>) -> Result<()> {
        let version = version_of(&self.path)?;
        if version == loaded.version {
            return Ok(());
        }
        loaded.value = match fs::read(&self.path) {
            Ok(bytes) => {
                Arc::new(
                    serde_json::from_slice(&bytes).map_err(|source| Error::Damaged {
                        path: self.path.clone(),
                        source,
                    })?,
                )
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Arc::default(),
            Err(error) => return Err(error).context("read", &self.path),
        };
        loaded.version = version;
        Ok(())
    }

    /// Released when the returned file is closed, also if the process dies.
    fn lock(&self) -> Result<File> {
        let path = self.path.with_extension("lock");
        let parent = parent_of(&path)?;
        fs::create_dir_all(parent).context("create", parent)?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .context("open", &path)?;
        file.lock().context("lock", &path)?;
        Ok(file)
    }
}

fn version_of(path: &Path) -> Result<Option<Version>> {
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).context("inspect", path),
    };
    #[cfg(unix)]
    let file = std::os::unix::fs::MetadataExt::ino(&meta);
    #[cfg(not(unix))]
    let file = 0;
    Ok(Some(Version {
        modified: meta.modified().context("inspect", path)?,
        len: meta.len(),
        file,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    type Numbers = Document<Vec<u32>>;

    fn push(document: &Numbers, number: u32) {
        document
            .update(|numbers| {
                numbers.push(number);
                Ok::<_, Error>(())
            })
            .unwrap();
    }

    #[test]
    fn concurrent_changes_through_separate_handles_are_all_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("numbers.json");
        std::thread::scope(|scope| {
            for thread in 0..4 {
                let path = path.clone();
                scope.spawn(move || {
                    let document = Numbers::open(path).unwrap();
                    (0..25).for_each(|n| push(&document, thread * 100 + n));
                });
            }
        });
        assert_eq!(Numbers::open(path).unwrap().read().unwrap().len(), 100);
    }

    #[test]
    fn a_failed_change_saves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let document = Numbers::open(dir.path().join("numbers.json")).unwrap();
        push(&document, 1);
        let failed: Result<()> = document.update(|numbers| {
            numbers.clear();
            Err(Error::NotInTrash("x".into()))
        });
        assert!(failed.is_err());
        assert_eq!(*document.read().unwrap(), [1]);
    }

    #[test]
    fn a_damaged_file_is_an_error_and_stays_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("numbers.json");
        fs::write(&path, "[1, 2").unwrap();
        assert!(matches!(
            Numbers::open(path.clone()),
            Err(Error::Damaged { .. })
        ));
        assert_eq!(fs::read_to_string(path).unwrap(), "[1, 2");
    }
}
