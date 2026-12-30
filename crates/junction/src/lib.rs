//! Windows directory junctions: links to folders that any user may make. The standard library
//! reads and removes them, but cannot make one yet. Empty on other systems.

#![cfg(windows)]
#![allow(
    unsafe_code,
    reason = "the standard library has no stable call that makes one"
)]

use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, RawHandle};
use std::path::{Component, Path, PathBuf, Prefix};
use std::ptr;

const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;

// SAFETY: this is how `ioapiset.h` declares it.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn DeviceIoControl(
        device: RawHandle,
        code: u32,
        input: *const c_void,
        input_len: u32,
        output: *mut c_void,
        output_len: u32,
        returned: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
}

/// Makes a junction at the free path `junction` that leads to the folder `target`, which need
/// not exist. When it fails, nothing is left at `junction`.
///
/// # Errors
/// [`ErrorKind::Unsupported`] when `target` is not an absolute path on a drive, and what the
/// system says, such as when the file system has no junctions.
pub fn create(target: &Path, junction: &Path) -> io::Result<()> {
    let data = reparse_data(&on_drive(target)?)?;
    fs::create_dir(junction)?;
    let result = OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(junction)
        .and_then(|dir| set_reparse_point(&dir, &data));
    if result.is_err() {
        fs::remove_dir(junction)?;
    }
    result
}

/// The path as `C:\folder`. Junctions hold it as it is, so it may have no `..` or `/`.
fn on_drive(target: &Path) -> io::Result<PathBuf> {
    let unsupported = || io::Error::from(ErrorKind::Unsupported);
    if !target.is_absolute() {
        return Err(unsupported());
    }
    let mut parts = target.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err(unsupported());
    };
    let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix.kind() else {
        return Err(unsupported());
    };
    let mut plain = PathBuf::from(format!("{}:", char::from(drive)));
    plain.extend(parts);
    let mut path = PathBuf::from(format!(r"{}:\", char::from(drive)));
    for part in plain.components() {
        match part {
            Component::Prefix(_) | Component::RootDir | Component::CurDir => {}
            Component::ParentDir => {
                path.pop();
            }
            Component::Normal(name) => path.push(name),
        }
    }
    Ok(path)
}

/// A `REPARSE_DATA_BUFFER` for a mount point: the path for the system, then the one to show.
fn reparse_data(target: &Path) -> io::Result<Vec<u8>> {
    let shown: Vec<u16> = target.as_os_str().encode_wide().collect();
    let real: Vec<u16> = r"\??\"
        .encode_utf16()
        .chain(shown.iter().copied())
        .collect();
    let bytes = |units: usize| {
        u16::try_from(units * 2).map_err(|_| io::Error::from(ErrorKind::InvalidFilename))
    };
    let (real_len, shown_len) = (bytes(real.len())?, bytes(shown.len())?);
    let names = [0, real_len, bytes(real.len() + 1)?, shown_len];
    let units: Vec<u16> = names
        .into_iter()
        .chain(real)
        .chain([0])
        .chain(shown)
        .chain([0])
        .collect();
    let mut data = IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes().to_vec();
    for unit in [bytes(units.len())?, 0].into_iter().chain(units) {
        data.extend(unit.to_le_bytes());
    }
    Ok(data)
}

fn set_reparse_point(dir: &File, data: &[u8]) -> io::Result<()> {
    let len = u32::try_from(data.len()).map_err(io::Error::other)?;
    let mut returned = 0;
    // SAFETY: the handle and both buffers outlive the call, and `len` is the size of `data`.
    let done = unsafe {
        DeviceIoControl(
            dir.as_raw_handle(),
            FSCTL_SET_REPARSE_POINT,
            data.as_ptr().cast(),
            len,
            ptr::null_mut(),
            0,
            &raw mut returned,
            ptr::null_mut(),
        )
    };
    if done == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_junction_is_a_link_to_a_folder_that_may_be_missing() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("größe 1");
        let junction = dir.path().join("junction");
        let verbatim = dir.path().canonicalize().unwrap().join("größe 1");
        let verbatim_dotdot = dir.path().canonicalize().unwrap().join(r"x\..\größe 1");
        for given in [
            target.clone(),
            dir.path().join("x/../größe 1"),
            verbatim,
            verbatim_dotdot,
        ] {
            create(&given, &junction).unwrap();
            assert!(junction.is_symlink());
            assert!(!junction.exists());
            fs::create_dir(&target).unwrap();
            fs::write(target.join("file"), "text").unwrap();
            assert_eq!(fs::read(junction.join("file")).unwrap(), b"text");

            fs::remove_dir(&junction).unwrap();
            assert!(target.join("file").is_file());
            fs::remove_dir_all(&target).unwrap();
        }
    }

    #[test]
    fn what_a_junction_cannot_do_is_refused_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let junction = dir.path().join("junction");
        for target in ["relative", r"\\server\share\folder", r"\rooted"] {
            let error = create(Path::new(target), &junction).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::Unsupported, "{target}");
            assert!(!junction.is_symlink() && !junction.exists());
        }
    }
}
