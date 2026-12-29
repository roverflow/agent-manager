use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Why some text cannot be used as a place to get skills from.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    /// Nothing was given.
    #[error("enter a folder, a git URL or owner/repo")]
    Empty,
    /// It starts with `-`, so git would take it for an option.
    #[error("\"{0}\" starts with a dash, which git would take for an option")]
    OptionLike(String),
    /// The URL holds a user name with a password or a token. It is not repeated here.
    #[error("the URL holds a password or token; use a credential helper instead")]
    Credentials,
    /// A kind of URL that is never fetched, such as `ext::` or `ftp://`.
    #[error("\"{0}\" URLs are not supported")]
    Scheme(String),
    /// A local path that is not a folder.
    #[error("{} is not a folder", .0.display())]
    NotAFolder(PathBuf),
    /// A folder path that is neither absolute nor under `~`.
    #[error("\"{0}\" is not a full path; start it with / or ~")]
    NotAbsolute(String),
    /// A skill that a website publishes itself, at `skills.sh/site/…`.
    #[error("skills that websites publish themselves cannot be installed yet: {0}")]
    Website(String),
    /// A folder inside a repository that could lead out of it, such as one with `..`.
    #[error("\"{0}\" is not a folder inside the repository")]
    BadPath(String),
    /// None of the forms this understands.
    #[error("\"{0}\" is not a folder, a git URL or owner/repo")]
    Unrecognised(String),
}

/// Why fetching or checking skills failed.
#[derive(Debug, Clone, thiserror::Error)]
pub enum Error {
    /// The source cannot be used.
    #[error(transparent)]
    Origin(#[from] ParseError),
    /// A file could not be read or written.
    #[error(transparent)]
    Storage(Arc<am_storage::Error>),
    /// The `git` program could not be started.
    #[error("git is not installed or cannot be started: {0}")]
    NoGit(String),
    /// Git ran and failed. The message is git's own, without credentials.
    #[error("git {command} failed: {message}")]
    Git {
        /// The git command, such as `fetch`.
        command: String,
        /// What git said.
        message: String,
    },
    /// The remote has no such branch or tag.
    #[error("the repository has no branch or tag called \"{0}\"")]
    NoRef(String),
    /// The revision has no such folder.
    #[error("the repository has no folder \"{0}\"")]
    NoPath(String),
    /// The origin named a skill that is not there.
    #[error("no skill called \"{0}\" was found there")]
    NoSkill(String),
    /// Nothing there is a skill.
    #[error("no skills were found there")]
    NoSkills,
    /// A link in a skill leads out of the skill's folder, so its files are not all in it.
    #[error("the skill \"{skill}\" has a link, {link}, that leads out of it")]
    EscapingLink {
        /// The skill's folder, relative to where it was found.
        skill: String,
        /// The link, relative to the skill's folder.
        link: String,
    },
    /// The work was cancelled.
    #[error("cancelled")]
    Cancelled,
    /// A step took longer than it may.
    #[error("gave up after {} seconds", .0.as_secs())]
    TimedOut(Duration),
    /// A web request failed.
    #[error("cannot reach {url}: {message}")]
    Http {
        /// What was requested.
        url: String,
        /// Why it failed.
        message: String,
    },
    /// A web service answered with something this does not understand.
    #[error("{url} answered with something unexpected: {message}")]
    Response {
        /// What was requested.
        url: String,
        /// What is wrong with the answer.
        message: String,
    },
}

impl From<am_storage::Error> for Error {
    fn from(error: am_storage::Error) -> Self {
        Self::Storage(Arc::new(error))
    }
}

/// The result of fetching or checking skills.
pub type Result<T, E = Error> = std::result::Result<T, E>;

pub(crate) fn io_error(action: &'static str, path: PathBuf, source: std::io::Error) -> Error {
    am_storage::Error::Io {
        action,
        path,
        source,
    }
    .into()
}
