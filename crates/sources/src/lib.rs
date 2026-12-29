//! Where skills come from: folders, git repositories and the skills.sh directory.
//!
//! - [`Origin::parse`] understands what a user types or picks.
//! - [`Fetcher::fetch`] finds the skills there and holds them ready to stage into the
//!   library, with the [`am_library::Source`] to record for each.
//! - [`Fetcher::updates`] tells which installed skills changed at their source, and
//!   [`Fetcher::latest`] gets their newest version.
//! - [`SkillsSh`] searches skills.sh.
//!
//! Git work uses the user's `git` program, which never prompts and can be stopped at any
//! moment with a [`Cancel`].

#![forbid(unsafe_code)]

mod batch;
mod cancel;
mod discover;
mod error;
mod fetch;
mod git;
mod latest;
mod origin;
mod repo;
mod skills_sh;
mod skills_sh_pages;
#[cfg(test)]
mod testing;
mod updates;

pub use cancel::Cancel;
pub use error::{Error, ParseError, Result};
pub use fetch::{Fetched, Fetcher, Found, Refused};
pub use latest::Latest;
pub use origin::{Origin, Remote, Within};
pub use skills_sh::{Listing, SkillsSh, Topic};
pub use updates::Update;
