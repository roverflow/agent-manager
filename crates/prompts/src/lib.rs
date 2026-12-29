//! One global prompt for every agent, written to each agent's own instruction file.
//!
//! - [`Prompts`] holds what the user wrote and what this machine did with it.
//! - [`render`] is the exact text an agent gets.
//! - [`Prompts::state`] compares that with what is on disk, and [`Prompts::sync`] writes it.
//!
//! These are files people write by hand. A file whose content did not come from here is
//! replaced only when the caller names the digest of that content, which proves the user saw
//! it. Every write and deletion is preceded by a [`Snapshot`] and comes with an [`Undo`].

#![forbid(unsafe_code)]

mod disk;
mod error;
mod history;
mod project;
mod prompt;
mod state;
mod sync;
mod undo;

#[cfg(test)]
mod tests;

pub use am_storage::{Digest, Timestamp};
pub use disk::{Disk, Unreadable};
pub use error::{Error, Result};
pub use history::Snapshot;
pub use project::{AgentLayers, Layer, ProjectFile};
pub use prompt::{Addition, Block, Mode, Part, Prompt, estimate_tokens, render};
pub use state::{AgentState, FileState, State, Status};
pub use sync::{Failure, Outcome, Prompts, SyncRequest, Take};
pub use undo::Undo;
