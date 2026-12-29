//! What an instruction file holds right now.

use std::fmt;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use am_storage::Digest;

use crate::error::{Error, Result};
use crate::prompt::normalize;

/// Instruction files are text people type. Anything larger is something else.
pub(crate) const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// The content of a file, or why there is none to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disk {
    /// There is no file.
    Missing,
    /// A text file.
    Text {
        /// All of it.
        text: String,
        /// Of exactly these bytes. Passing it back says the user saw them.
        digest: Digest,
    },
    /// A file that is not UTF-8. It can be replaced, and restored byte for byte.
    NotText {
        /// Of its bytes.
        digest: Digest,
        /// In bytes.
        size: u64,
    },
    /// Something is there that cannot be read. It is never written over.
    Unreadable(Unreadable),
}

/// Why a file cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unreadable {
    /// A folder or a device.
    NotAFile,
    /// Over 2 MB, with its size in bytes.
    TooBig(u64),
    /// A symbolic link that leads nowhere.
    BrokenLink,
    /// The system refused.
    Io(ErrorKind),
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAFile => f.write_str("not a file"),
            Self::TooBig(_) => f.write_str("the file is over 2 MB"),
            Self::BrokenLink => f.write_str("the link is broken"),
            Self::Io(kind) => fmt::Display::fmt(&io::Error::from(*kind), f),
        }
    }
}

impl Disk {
    /// The digest of the file's bytes, when there is a readable file.
    #[must_use]
    pub fn digest(&self) -> Option<&Digest> {
        match self {
            Self::Text { digest, .. } | Self::NotText { digest, .. } => Some(digest),
            Self::Missing | Self::Unreadable(_) => None,
        }
    }

    /// The text, when the file is one.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text { text, .. } => Some(text),
            _ => None,
        }
    }

    /// The size in bytes, when there is a file.
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        match self {
            Self::Text { text, .. } => u64::try_from(text.len()).ok(),
            Self::NotText { size, .. } | Self::Unreadable(Unreadable::TooBig(size)) => Some(*size),
            Self::Missing | Self::Unreadable(_) => None,
        }
    }

    pub(crate) fn read(path: &Path) -> Self {
        let failed = |error: io::Error| Self::Unreadable(Unreadable::Io(error.kind()));
        match fs::metadata(path) {
            Ok(meta) if !meta.is_file() => return Self::Unreadable(Unreadable::NotAFile),
            Ok(meta) if meta.len() > MAX_BYTES => {
                return Self::Unreadable(Unreadable::TooBig(meta.len()));
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return match fs::symlink_metadata(path) {
                    Ok(_) => Self::Unreadable(Unreadable::BrokenLink),
                    Err(error) if error.kind() == ErrorKind::NotFound => Self::Missing,
                    Err(error) => failed(error),
                };
            }
            Err(error) => return failed(error),
        }
        match fs::read(path).map(String::from_utf8) {
            Ok(Ok(text)) => Self::Text {
                digest: Digest::of(text.as_bytes()),
                text,
            },
            Ok(Err(error)) => Self::NotText {
                digest: Digest::of(error.as_bytes()),
                size: u64::try_from(error.as_bytes().len()).unwrap_or(u64::MAX),
            },
            Err(error) => failed(error),
        }
    }

    /// The digest that decides whether two states say the same: of the normalized text.
    pub(crate) fn fingerprint(&self) -> Option<Digest> {
        match self {
            Self::Text { text, .. } => Some(fingerprint(text)),
            other => other.digest().cloned(),
        }
    }

    /// No file, or one with only white space. Replacing it loses nothing.
    pub(crate) fn is_blank(&self) -> bool {
        match self {
            Self::Missing => true,
            Self::Text { text, .. } => text.trim().is_empty(),
            Self::NotText { .. } | Self::Unreadable(_) => false,
        }
    }

    /// Fails unless the file still holds what the user was shown.
    pub(crate) fn expect(&self, seen: Option<&Digest>, path: &Path) -> Result<()> {
        match self {
            Self::Unreadable(why) => Err(Error::Unreadable(path.to_path_buf(), *why)),
            _ if self.digest() == seen => Ok(()),
            _ => Err(Error::Changed(path.to_path_buf())),
        }
    }

    /// `text` comes from a text field, which turns every line ending into `\n`. Gives it the
    /// endings most lines of the file have.
    pub(crate) fn with_its_line_endings(&self, text: &str) -> String {
        let text = text.replace("\r\n", "\n");
        let current = self.text().unwrap_or_default();
        if current.matches("\r\n").count() * 2 > current.matches('\n').count() {
            text.replace('\n', "\r\n")
        } else {
            text
        }
    }
}

pub(crate) fn fingerprint(text: &str) -> Digest {
    Digest::of(normalize(text).as_bytes())
}

/// The one name of a file, however it is reached: links are followed as far as the path
/// exists, so it stays the same when the file is created or removed.
pub(crate) fn real_path(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut at = path;
    loop {
        if let Ok(mut real) = fs::canonicalize(at) {
            real.extend(rest.iter().rev());
            return real;
        }
        let (Some(parent), Some(name)) = (at.parent(), at.file_name()) else {
            return path.to_path_buf();
        };
        rest.push(name);
        at = parent;
    }
}
