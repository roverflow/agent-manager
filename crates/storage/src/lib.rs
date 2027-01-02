//! Files that survive crashes, other processes and mistakes.
//!
//! - [`Tree`] lists a folder, and tells cheaply whether it changed.
//! - [`Document`] is a JSON file shared by every process of the app.
//! - [`Trash`] removes things so that they can be brought back.
//! - [`place`], [`link`] and [`write_atomic`] put things in place all at once or not at all.

#![forbid(unsafe_code)]

mod document;
mod error;
mod parallel;
mod place;
mod time;
mod trash;
mod tree;

pub use document::Document;
pub use error::{Error, Result};
pub use parallel::{par_map, par_map_large};
pub use place::{Occupant, link, occupant, place, remove_link, stage, staging_dir, write_atomic};
pub use time::Timestamp;
pub use trash::{Trash, TrashId, Trashed};
pub use tree::{Digest, Entry, EntryKind, Stamp, Tree};
