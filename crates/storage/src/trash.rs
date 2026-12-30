use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{Context, Error, Result};
use crate::place::{
    Occupant, copy_tree, occupant, parent_of, remove_link, sibling, symlink_any, unique_name,
};
use crate::time::Timestamp;

/// Names one item in the trash.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TrashId(String);

impl TrashId {
    /// Creates an identifier, for tests and UI fixtures.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The raw identifier string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A removed file or folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trashed {
    /// Its name in the trash.
    pub id: TrashId,
    /// Where it was.
    pub origin: PathBuf,
    /// When it was removed.
    pub at: Timestamp,
}

/// A folder that keeps what was removed, so it can be brought back.
#[derive(Debug, Clone)]
pub struct Trash {
    dir: PathBuf,
}

const ITEM: &str = "item";
const LABEL: &str = "origin.json";

impl Trash {
    /// Uses `dir` as the trash. It is created when first needed.
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Moves a file, folder or link into the trash.
    ///
    /// # Errors
    /// When it cannot be kept. It is then still where it was, or, when it could neither be
    /// deleted nor put back, whole in the trash.
    pub fn take(&self, path: &Path) -> Result<Trashed> {
        let trashed = Trashed {
            id: TrashId(unique_name()),
            origin: path.to_path_buf(),
            at: Timestamp::now(),
        };
        let slot = self.dir.join(&trashed.id.0);
        fs::create_dir_all(&slot).context("create", &slot)?;
        let label = slot.join(LABEL);
        let json = serde_json::to_vec(&trashed).map_err(|source| Error::Damaged {
            path: label.clone(),
            source,
        })?;
        let result = fs::write(&label, &json)
            .context("write", &label)
            .and_then(|()| relocate(path, &slot.join(ITEM)));
        if let Err(error) = result {
            if occupant(path)? == Occupant::Absent
                && occupant(&slot.join(ITEM))? != Occupant::Absent
            {
                return Err(error);
            }
            fs::remove_dir_all(&slot).context("remove", &slot)?;
            return Err(error);
        }
        Ok(trashed)
    }

    /// Puts an item back where it was.
    ///
    /// # Errors
    /// [`Error::Occupied`] when something else is there now. The item stays in the trash.
    pub fn restore(&self, id: &TrashId) -> Result<Trashed> {
        let slot = self.dir.join(&id.0);
        let trashed = read_label(&slot)?.ok_or_else(|| Error::NotInTrash(id.0.clone()))?;
        if occupant(&trashed.origin)? != Occupant::Absent {
            return Err(Error::Occupied(trashed.origin));
        }
        let parent = parent_of(&trashed.origin)?;
        fs::create_dir_all(parent).context("create", parent)?;
        relocate(&slot.join(ITEM), &trashed.origin)?;
        fs::remove_dir_all(&slot).context("remove", &slot)?;
        Ok(trashed)
    }

    /// Whether an item is still here to be put back.
    #[must_use]
    pub fn has(&self, id: &TrashId) -> bool {
        self.dir.join(&id.0).join(LABEL).is_file()
    }

    /// Everything in the trash, newest first.
    ///
    /// # Errors
    /// When the trash cannot be read.
    pub fn list(&self) -> Result<Vec<Trashed>> {
        let slots = match fs::read_dir(&self.dir) {
            Ok(slots) => slots,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error).context("list", &self.dir),
        };
        let mut items = Vec::new();
        for slot in slots {
            let slot = slot.context("list", &self.dir)?;
            items.extend(read_label(&slot.path())?);
        }
        items.sort_unstable_by(|a, b| (b.at, &b.id).cmp(&(a.at, &a.id)));
        Ok(items)
    }

    /// Deletes for good what was removed longer than `age` ago.
    ///
    /// # Errors
    /// When an item cannot be deleted.
    pub fn prune(&self, age: Duration) -> Result<()> {
        let limit = Timestamp::now().minus(age);
        for item in self.list()?.iter().filter(|item| item.at < limit) {
            let slot = self.dir.join(&item.id.0);
            fs::remove_dir_all(&slot).context("remove", &slot)?;
        }
        Ok(())
    }

    /// Deletes every item currently in the trash and returns how many were removed.
    ///
    /// # Errors
    /// When an item cannot be deleted.
    pub fn empty(&self) -> Result<usize> {
        let items = self.list()?;
        for item in &items {
            let slot = self.dir.join(&item.id.0);
            fs::remove_dir_all(&slot).context("remove", &slot)?;
        }
        Ok(items.len())
    }
}

fn read_label(slot: &Path) -> Result<Option<Trashed>> {
    let path = slot.join(LABEL);
    match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|source| Error::Damaged { path, source }),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(None)
        }
        Err(error) => Err(error).context("read", &path),
    }
}

/// Moves something to a free path, also to another disk.
///
/// On failure it is still at `from`, whole. In the one case where that is impossible, because
/// putting it back failed too, it is whole at `to`.
fn relocate(from: &Path, to: &Path) -> Result<()> {
    match fs::rename(from, to) {
        Err(error) if error.kind() == ErrorKind::CrossesDevices => move_by_copy(from, to),
        result => result.context("move", from),
    }
}

/// Something is deleted only once it is whole at `to` and no longer at `from`, so a deletion
/// that stops halfway loses nothing.
fn move_by_copy(from: &Path, to: &Path) -> Result<()> {
    copy_in_one_step(from, to)?;
    let aside = sibling(from)?;
    if let Err(error) = fs::rename(from, &aside).context("move", from) {
        delete(to)?;
        return Err(error);
    }
    if let Err(error) = delete(&aside) {
        copy_in_one_step(to, from)?;
        delete(to)?;
        return Err(error);
    }
    Ok(())
}

fn copy_in_one_step(from: &Path, to: &Path) -> Result<()> {
    let draft = sibling(to)?;
    let result = copy_as_is(from, &draft)
        .and_then(|()| fs::rename(&draft, to).context("move into place", to));
    if result.is_err() && occupant(&draft)? != Occupant::Absent {
        delete(&draft)?;
    }
    result
}

fn delete(path: &Path) -> Result<()> {
    match occupant(path)? {
        Occupant::Dir => fs::remove_dir_all(path).context("remove", path),
        Occupant::Link(_) => remove_link(path),
        _ => fs::remove_file(path).context("remove", path),
    }
}

/// Copies a folder, file or link. Of a link, the link itself and not what it leads to.
fn copy_as_is(from: &Path, to: &Path) -> Result<()> {
    match occupant(from)? {
        Occupant::Dir => copy_everything(from, to),
        Occupant::Link(_) => {
            let pointee = fs::read_link(from).context("read", from)?;
            symlink_any(&pointee, from, to).context("link", to)
        }
        _ => fs::copy(from, to).map(drop).context("copy", from),
    }
}

/// Unlike [`copy_tree`], also what a [`crate::Tree`] leaves out: the original is deleted next.
fn copy_everything(from: &Path, to: &Path) -> Result<()> {
    copy_tree(from, to)?;
    let mut pending = vec![(from.to_path_buf(), to.to_path_buf())];
    while let Some((from, to)) = pending.pop() {
        fs::create_dir_all(&to).context("create", &to)?;
        for item in fs::read_dir(&from).context("list", &from)? {
            let item = item.context("list", &from)?;
            let target = to.join(item.file_name());
            match occupant(&item.path())? {
                Occupant::Dir => pending.push((item.path(), target)),
                Occupant::File if !target.exists() => {
                    fs::copy(item.path(), &target).context("copy", &item.path())?;
                }
                Occupant::Link(_) if occupant(&target)? == Occupant::Absent => {
                    copy_as_is(&item.path(), &target)?;
                }
                _ => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_taken_comes_back_whole_but_never_over_something_new() {
        let dir = tempfile::tempdir().unwrap();
        let trash = Trash::new(dir.path().join("trash"));
        let path = dir.path().join("skill");
        fs::create_dir_all(path.join(".git")).unwrap();
        fs::write(path.join(".git/HEAD"), "ref").unwrap();

        let taken = trash.take(&path).unwrap();
        assert!(!path.exists());
        assert_eq!(trash.list().unwrap(), vec![taken.clone()]);

        fs::write(&path, "new").unwrap();
        assert!(matches!(trash.restore(&taken.id), Err(Error::Occupied(_))));
        fs::remove_file(&path).unwrap();

        trash.restore(&taken.id).unwrap();
        assert_eq!(fs::read_to_string(path.join(".git/HEAD")).unwrap(), "ref");
        assert!(trash.list().unwrap().is_empty());
    }

    #[test]
    fn copying_across_disks_keeps_ignored_files_too() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from");
        fs::create_dir_all(from.join(".git/empty")).unwrap();
        fs::write(from.join(".git/HEAD"), "ref").unwrap();
        fs::write(from.join("SKILL.md"), "text").unwrap();
        let to = dir.path().join("to");
        copy_everything(&from, &to).unwrap();
        assert_eq!(fs::read_to_string(to.join(".git/HEAD")).unwrap(), "ref");
        assert_eq!(fs::read_to_string(to.join("SKILL.md")).unwrap(), "text");
        assert!(to.join(".git/empty").is_dir());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_folder_that_cannot_be_deleted_from_another_disk_stays_whole() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let (here, there) = (
            tempfile::tempdir().unwrap(),
            tempfile::tempdir_in("/dev/shm").unwrap(),
        );
        assert_ne!(
            here.path().metadata().unwrap().dev(),
            there.path().metadata().unwrap().dev(),
            "this test needs two file systems"
        );
        let path = there.path().join("skill");
        let locked = path.join("locked");
        fs::create_dir_all(path.join(".git")).unwrap();
        fs::create_dir(&locked).unwrap();
        for file in ["SKILL.md", "a", "z", "locked/kept"] {
            fs::write(path.join(file), file).unwrap();
        }
        std::os::unix::fs::symlink("HEAD", path.join(".git/link")).unwrap();
        let mode = |mode| fs::set_permissions(&locked, fs::Permissions::from_mode(mode)).unwrap();
        let trash = Trash::new(here.path().join("trash"));

        mode(0o555);
        trash.take(&path).unwrap_err();
        for file in ["SKILL.md", "a", "z", "locked/kept"] {
            assert_eq!(fs::read_to_string(path.join(file)).unwrap(), file);
        }
        assert!(trash.list().unwrap().is_empty());

        mode(0o755);
        let taken = trash.take(&path).unwrap();
        assert!(!path.exists());
        trash.restore(&taken.id).unwrap();
        assert_eq!(
            fs::read_to_string(path.join("locked/kept")).unwrap(),
            "locked/kept"
        );
        assert!(path.join(".git/link").is_symlink());

        for leftover in fs::read_dir(there.path()).unwrap() {
            let locked = leftover.unwrap().path().join("locked");
            if locked.is_dir() {
                fs::set_permissions(locked, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn copying_a_link_across_disks_keeps_it_a_link() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("real"), "text").unwrap();
        for (name, pointee) in [("alive", "real"), ("dangling", "nowhere")] {
            let from = dir.path().join(name);
            std::os::unix::fs::symlink(pointee, &from).unwrap();
            let to = dir.path().join(format!("{name}-copy"));
            copy_as_is(&from, &to).unwrap();
            assert_eq!(fs::read_link(to).unwrap(), Path::new(pointee));
        }
    }

    /// [`crate::link`] makes symbolic links where it may, so this makes the junctions itself.
    #[cfg(windows)]
    #[test]
    fn no_way_of_moving_or_deleting_a_junction_touches_what_it_leads_to() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        fs::create_dir(&real).unwrap();
        fs::write(real.join("SKILL.md"), "text").unwrap();
        let holder = dir.path().join("holder");
        fs::create_dir(&holder).unwrap();
        let path = holder.join("skill");
        let trash = Trash::new(dir.path().join("trash"));
        let make = || am_junction::create(&real, &path).unwrap();
        let is_link = |path: &Path| occupant(path).unwrap() == Occupant::Link(real.clone());
        let intact = || fs::read_to_string(real.join("SKILL.md")).unwrap() == "text";

        make();
        assert!(is_link(&path));
        assert!(matches!(crate::link(&real, &path), Err(Error::Occupied(_))));
        assert!(matches!(
            crate::place(&real, &path),
            Err(Error::Occupied(_))
        ));
        let entries = crate::Tree::read(&holder).unwrap().entries;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].kind, crate::EntryKind::Link(real.clone()));

        let taken = trash.take(&path).unwrap();
        trash.restore(&taken.id).unwrap();
        assert!(is_link(&path) && intact());

        let elsewhere = dir.path().join("elsewhere");
        move_by_copy(&path, &elsewhere).unwrap();
        assert!(is_link(&elsewhere) && intact());
        assert_eq!(occupant(&path).unwrap(), Occupant::Absent);

        remove_link(&elsewhere).unwrap();
        assert!(intact());
        make();
        trash.take(&path).unwrap();
        trash.empty().unwrap();
        assert!(intact());
        make();
        trash.take(&holder).unwrap();
        trash.empty().unwrap();
        assert!(intact());

        fs::create_dir(&holder).unwrap();
        let missing = dir.path().join("missing");
        let dangling = holder.join("dangling");
        let dangling_copy = dir.path().join("dangling-copy");
        am_junction::create(&missing, &dangling).unwrap();
        move_by_copy(&dangling, &dangling_copy).unwrap();
        assert_eq!(occupant(&dangling_copy).unwrap(), Occupant::Link(missing));
        assert_eq!(occupant(&dangling).unwrap(), Occupant::Absent);
        remove_link(&dangling_copy).unwrap();
        assert_eq!(occupant(&dangling_copy).unwrap(), Occupant::Absent);
    }

    #[test]
    fn prune_deletes_only_what_is_old() {
        let dir = tempfile::tempdir().unwrap();
        let trash = Trash::new(dir.path().join("trash"));
        let path = dir.path().join("file");
        fs::write(&path, "x").unwrap();
        trash.take(&path).unwrap();
        trash.prune(Duration::from_secs(60)).unwrap();
        assert_eq!(trash.list().unwrap().len(), 1);
    }
}
