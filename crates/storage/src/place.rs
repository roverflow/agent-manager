use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::error::{Context, Error, Result};
use crate::time::Timestamp;
use crate::tree::{Digest, EntryKind, Tree};

/// What is at a path, without following a link there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Occupant {
    /// Nothing.
    Absent,
    /// A symbolic link, with the path it holds, made absolute. It may lead nowhere.
    Link(PathBuf),
    /// A real folder.
    Dir,
    /// A real file.
    File,
}

/// Looks at a path without following a link there.
///
/// # Errors
/// When the path cannot be inspected. Only a missing one is [`Occupant::Absent`].
pub fn occupant(path: &Path) -> Result<Occupant> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Occupant::Absent),
        Err(error) => return Err(error).context("inspect", path),
    };
    Ok(if meta.is_symlink() {
        let target = fs::read_link(path).context("read", path)?;
        Occupant::Link(match path.parent() {
            Some(parent) => parent.join(target),
            None => target,
        })
    } else if meta.is_dir() {
        Occupant::Dir
    } else {
        Occupant::File
    })
}

/// Copies a folder to a free path and returns the digest of what was copied. Nobody sees a
/// half-finished copy there.
///
/// # Errors
/// [`Error::Occupied`] when something is there already, even a dangling link.
pub fn place(from: &Path, to: &Path) -> Result<Digest> {
    if occupant(to)? != Occupant::Absent {
        return Err(Error::Occupied(to.to_path_buf()));
    }
    let parent = parent_of(to)?;
    fs::create_dir_all(parent).context("create", parent)?;
    let real_from = fs::canonicalize(from).context("read", from)?;
    let real_to = fs::canonicalize(parent)
        .context("read", parent)?
        .join(name_of(to)?);
    if real_to.starts_with(&real_from) || real_from.starts_with(&real_to) {
        return Err(Error::Overlap(from.to_path_buf(), to.to_path_buf()));
    }

    let draft = sibling(to)?;
    let result = copy_tree(&real_from, &draft).and_then(|digest| {
        fs::rename(&draft, to).context("move into place", to)?;
        Ok(digest)
    });
    if result.is_err() && draft.exists() {
        fs::remove_dir_all(&draft).context("remove", &draft)?;
    }
    result
}

/// Makes a link at a free path. `to` leads to the folder `from`.
///
/// On Windows, symbolic links need a permission many users lack. They get a junction, which
/// is an [`Occupant::Link`] as well.
///
/// # Errors
/// [`Error::Occupied`] when something is there already. Copy instead when the system refuses
/// links, such as to a folder on another computer.
pub fn link(from: &Path, to: &Path) -> Result<()> {
    let result = match symlink_dir(from, to) {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let parent = parent_of(to)?;
            fs::create_dir_all(parent).context("create", parent)?;
            symlink_dir(from, to)
        }
        result => result,
    };
    match result {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            Err(Error::Occupied(to.to_path_buf()))
        }
        result => result.context("link", to),
    }
}

/// Removes a symbolic link, and never what it leads to.
///
/// # Errors
/// [`Error::Occupied`] when something other than a link is there.
pub fn remove_link(path: &Path) -> Result<()> {
    if !matches!(occupant(path)?, Occupant::Link(_)) {
        return Err(Error::Occupied(path.to_path_buf()));
    }
    #[cfg(windows)]
    let result = fs::remove_dir(path);
    #[cfg(not(windows))]
    let result = fs::remove_file(path);
    result.context("remove", path)
}

/// Replaces a file in one step, keeping its permissions. Through a symbolic link, the file
/// it leads to is replaced and the link stays.
///
/// # Errors
/// When writing fails. The old content is then still there.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let real = match fs::canonicalize(path) {
        Ok(real) => real,
        Err(_) => match occupant(path)? {
            Occupant::Link(target) => target,
            _ => path.to_path_buf(),
        },
    };
    let parent = parent_of(&real)?;
    fs::create_dir_all(parent).context("create", parent)?;
    let draft = sibling(&real)?;
    let write = || -> Result<()> {
        let mut file = File::create_new(&draft).context("create", &draft)?;
        file.write_all(bytes).context("write", &draft)?;
        if let Ok(meta) = fs::metadata(&real) {
            file.set_permissions(meta.permissions())
                .context("write", &draft)?;
        }
        file.sync_data().context("write", &draft)?;
        fs::rename(&draft, &real).context("replace", &real)
    };
    let result = write();
    if result.is_err() && draft.exists() {
        fs::remove_file(&draft).context("remove", &draft)?;
    }
    result
}

/// Creates a new empty folder in `parent`, for work that is moved into place later.
///
/// # Errors
/// When the folder cannot be created.
pub fn staging_dir(parent: &Path) -> Result<PathBuf> {
    let dir = parent.join(unique_name());
    fs::create_dir_all(&dir).context("create", &dir)?;
    Ok(dir)
}

/// Copies a folder into a new folder in `parent`, for work that is moved into place later.
/// Returns the new folder and the digest of what was copied.
///
/// # Errors
/// When a file cannot be copied. Nothing is left behind then.
pub fn stage(from: &Path, parent: &Path) -> Result<(PathBuf, Digest)> {
    fs::create_dir_all(parent).context("create", parent)?;
    let dir = parent.join(unique_name());
    match copy_tree(from, &dir) {
        Ok(digest) => Ok((dir, digest)),
        Err(error) => {
            if dir.exists() {
                fs::remove_dir_all(&dir).context("remove", &dir)?;
            }
            Err(error)
        }
    }
}

pub(crate) fn copy_tree(from: &Path, to: &Path) -> Result<Digest> {
    let tree = Tree::read(from)?;
    fs::create_dir(to).context("create", to)?;
    let mut last_parent = to.to_path_buf();
    let mut target_of = |path: &str| -> Result<PathBuf> {
        let target = to.join(path);
        let parent = parent_of(&target)?;
        if parent != last_parent {
            fs::create_dir_all(parent).context("create", parent)?;
            last_parent = parent.to_path_buf();
        }
        Ok(target)
    };
    for entry in &tree.entries {
        if let EntryKind::Link(pointee) = &entry.kind {
            let target = target_of(&entry.path)?;
            symlink_any(pointee, &from.join(&entry.path), &target).context("link", &target)?;
        }
    }
    tree.digest_with(|entry| copy_file(&from.join(&entry.path), &target_of(&entry.path)?))
}

/// Copies one file and returns its content, so that it need not be read again.
fn copy_file(from: &Path, to: &Path) -> Result<Vec<u8>> {
    let mut source = File::open(from).context("open", from)?;
    let permissions = source.metadata().context("inspect", from)?.permissions();
    let mut bytes = Vec::new();
    source.read_to_end(&mut bytes).context("read", from)?;
    let mut target = File::create_new(to).context("create", to)?;
    target.write_all(&bytes).context("write", to)?;
    if target.metadata().context("inspect", to)?.permissions() != permissions {
        target.set_permissions(permissions).context("write", to)?;
    }
    Ok(bytes)
}

pub(crate) fn unique_name() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "{:x}-{:x}-{:x}",
        Timestamp::now().0,
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

pub(crate) fn sibling(path: &Path) -> Result<PathBuf> {
    let mut name = OsString::from(".");
    name.push(name_of(path)?);
    name.push(format!(".{}.tmp", unique_name()));
    Ok(path.with_file_name(name))
}

pub(crate) fn parent_of(path: &Path) -> Result<&Path> {
    path.parent()
        .ok_or_else(|| Error::NotAPlace(path.to_path_buf()))
}

fn name_of(path: &Path) -> Result<&std::ffi::OsStr> {
    path.file_name()
        .ok_or_else(|| Error::NotAPlace(path.to_path_buf()))
}

#[cfg(unix)]
fn symlink_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(from, to)
}

#[cfg(windows)]
fn symlink_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    const PRIVILEGE_NOT_HELD: i32 = 1314;
    match std::os::windows::fs::symlink_dir(from, to) {
        Err(refused) if refused.raw_os_error() == Some(PRIVILEGE_NOT_HELD) => junction(from, to)
            .map_err(|error| match error.kind() {
                ErrorKind::NotFound
                | ErrorKind::AlreadyExists
                | ErrorKind::PermissionDenied
                | ErrorKind::StorageFull
                | ErrorKind::ReadOnlyFilesystem => error,
                _ => refused,
            }),
        result => result,
    }
}

/// Moves a finished junction into place, because making one takes two steps.
#[cfg(windows)]
fn junction(from: &Path, to: &Path) -> std::io::Result<()> {
    if fs::symlink_metadata(to).is_ok() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    let draft = sibling(to).map_err(std::io::Error::other)?;
    am_junction::create(from, &draft)?;
    let result = if from.is_dir() && !draft.is_dir() {
        Err(ErrorKind::Unsupported.into())
    } else {
        fs::rename(&draft, to)
    };
    if result.is_err() {
        fs::remove_dir(&draft)?;
    }
    result
}

#[cfg(unix)]
pub(crate) fn symlink_any(pointee: &Path, _: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(pointee, to)
}

#[cfg(windows)]
pub(crate) fn symlink_any(pointee: &Path, source: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    if fs::symlink_metadata(source)?.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0 {
        symlink_dir(pointee, to)
    } else {
        std::os::windows::fs::symlink_file(pointee, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_copies_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from");
        fs::create_dir_all(from.join("sub")).unwrap();
        fs::write(from.join("sub/file"), "new").unwrap();
        let to = dir.path().join("deep/to");

        let digest = place(&from, &to).unwrap();
        assert_eq!(fs::read_to_string(to.join("sub/file")).unwrap(), "new");
        assert_eq!(digest, Tree::read(&to).unwrap().digest(&to).unwrap());

        fs::write(to.join("sub/file"), "edited").unwrap();
        assert!(matches!(place(&from, &to), Err(Error::Occupied(_))));
        assert_eq!(fs::read_to_string(to.join("sub/file")).unwrap(), "edited");
        assert_eq!(fs::read_dir(dir.path().join("deep")).unwrap().count(), 1);
    }

    #[test]
    fn place_refuses_a_folder_inside_itself() {
        let dir = tempfile::tempdir().unwrap();
        let inside = dir.path().join("a/b");
        assert!(matches!(
            place(dir.path(), &inside),
            Err(Error::Overlap(..))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_keeps_permissions_and_links() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from");
        fs::create_dir(&from).unwrap();
        for (name, mode) in [("private", 0o600), ("script", 0o755)] {
            fs::write(from.join(name), name).unwrap();
            fs::set_permissions(from.join(name), fs::Permissions::from_mode(mode)).unwrap();
        }
        std::os::unix::fs::symlink("script", from.join("alias")).unwrap();

        let (copy, _) = stage(&from, dir.path()).unwrap();
        for (name, mode) in [("private", 0o600), ("script", 0o755)] {
            let actual = fs::metadata(copy.join(name)).unwrap().permissions().mode();
            assert_eq!(actual & 0o777, mode, "{name}");
        }
        assert_eq!(
            fs::read_link(copy.join("alias")).unwrap(),
            Path::new("script")
        );
    }

    #[cfg(unix)]
    #[test]
    fn writing_through_a_link_keeps_the_link_and_the_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("dotfiles.md");
        let path = dir.path().join("CLAUDE.md");
        fs::write(&real, "old").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink("dotfiles.md", &path).unwrap();

        write_atomic(&path, b"new").unwrap();

        assert_eq!(occupant(&path).unwrap(), Occupant::Link(real.clone()));
        assert_eq!(fs::read_to_string(&real).unwrap(), "new");
        let mode = fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn remove_link_leaves_the_target_and_refuses_real_folders() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from");
        fs::create_dir(&from).unwrap();
        let to = dir.path().join("new/link");
        link(&from, &to).unwrap();
        assert!(matches!(link(&from, &to), Err(Error::Occupied(_))));

        remove_link(&to).unwrap();
        assert!(from.is_dir());
        assert!(matches!(remove_link(&from), Err(Error::Occupied(_))));
        assert!(from.is_dir());
    }
}
