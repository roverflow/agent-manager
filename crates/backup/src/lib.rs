//! Local Git history and optional synchronization of a skills library.
//! Operations block. Run them on a worker thread.
#![forbid(unsafe_code)]

mod error;
mod git;
mod memory;
mod merge;
#[cfg(test)]
mod tests;
mod transaction;

use am_library::{Library, SkillName};
use am_storage::{Timestamp, par_map_large, write_atomic};
use git::{Git, check_url};
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use transaction::{Action, PENDING_QUERY, UNTRACKED_QUERY};

pub use error::Error;
use error::Result;
pub use memory::Memory;

const BRANCHES_QUERY: [&str; 3] = [
    "for-each-ref",
    "--format=%(refname:strip=3) %(objectname)",
    "refs/remotes/origin/",
];
const CONTENT: [&str; 3] = ["skills", "library.json", "prompts.json"];

/// One commit returned by this library's history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionId(String);

impl VersionId {
    /// Creates an identifier from a commit hash, for tests and UI fixtures.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The first seven characters of the commit hash.
    #[must_use]
    pub fn short(&self) -> &str {
        let end = self
            .0
            .char_indices()
            .nth(7)
            .map_or(self.0.len(), |(at, _)| at);
        &self.0[..end]
    }
}

/// A restorable point in history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// Pass this to [`Backup::restore`].
    pub id: VersionId,
    /// The commit subject.
    pub message: String,
    /// Commit time, to the nearest second.
    pub at: Timestamp,
}

/// Where backups go.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum Connection {
    /// The library has no repository.
    #[default]
    NotSetUp,
    /// History stays on this machine.
    Local,
    /// The configured remote URL.
    Connected(String),
}

/// Local information, including the last observed remote state.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Status {
    /// Where this library keeps backups.
    pub connection: Connection,
    /// Files have changed since the last commit.
    pub uncommitted: bool,
    /// Local commits missing from the last fetch.
    pub ahead: usize,
    /// Fetched commits missing locally.
    pub behind: usize,
    /// When a sync last succeeded with this remote.
    pub last_sync: Option<Timestamp>,
    /// Skills with pending versions on this machine.
    pub conflicts: Vec<SkillName>,
}

/// Changes relative to each machine before sync, including removals.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Synced {
    /// Skills changed on the remote.
    pub sent: Vec<SkillName>,
    /// Skills changed locally.
    pub received: Vec<SkillName>,
    /// Skills still awaiting a choice.
    pub conflicts: Vec<SkillName>,
}

/// How to handle a pending skill folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Keep the local folder.
    Ours,
    /// Replace it with the pending folder.
    Theirs,
    /// Place the pending version under a free name.
    Both,
}

/// A blocking handle to a library's Git history.
pub struct Backup<'a> {
    library: &'a Library,
    git: Git,
    memory: Option<&'a Memory>,
}

fn open_lock(path: &Path) -> Result<File> {
    Ok(File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?)
}

fn lock_file(path: &Path) -> Result<File> {
    let lock = open_lock(path)?;
    lock.lock()?;
    Ok(lock)
}

impl<'a> Backup<'a> {
    /// Opens no files until the first operation.
    #[must_use]
    pub fn new(library: &'a Library) -> Self {
        Self {
            library,
            git: Git::new(library.backup_dir()),
            memory: None,
        }
    }

    /// Like [`Backup::new`], but [`Backup::status`] starts git only when a file changed since
    /// `memory` was last used, and does not wait for a sync that is going on.
    #[must_use]
    pub fn remembering(library: &'a Library, memory: &'a Memory) -> Self {
        Self {
            memory: Some(memory),
            ..Self::new(library)
        }
    }

    fn lock_path(&self) -> Result<PathBuf> {
        let device = self.library.device_dir();
        fs::create_dir_all(&device)?;
        Ok(device.join("backup.lock"))
    }

    fn lock(&self) -> Result<File> {
        lock_file(&self.lock_path()?)
    }

    /// Readers do not wait for each other, only for an operation that changes something.
    fn read_lock(&self) -> Result<File> {
        let lock = open_lock(&self.lock_path()?)?;
        lock.lock_shared()?;
        Ok(lock)
    }

    fn initialized(&self) -> Result<bool> {
        Ok(self.git.dir.join(".git/HEAD").try_exists()?)
    }

    fn prepare(&self) -> Result<File> {
        let lock = self.lock()?;
        if !self.initialized()? {
            fs::create_dir_all(&self.git.dir)?;
            self.git.run(&["init", "--template=", "-b", "main"])?;
        }
        let info = self.git.dir.join(".git/info");
        for (file, content) in [
            (
                "exclude",
                "/library.lock\n/prompts.lock\n/.library.json.*.tmp\n/.prompts.json.*.tmp\n",
            ),
            (
                "attributes",
                "* -text -ident -filter -working-tree-encoding\n",
            ),
        ] {
            let path = info.join(file);
            let mut existing = match fs::read_to_string(&path) {
                Ok(text) if text.contains(content) => continue,
                Ok(text) => text + "\n",
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
                Err(error) => return Err(error.into()),
            };
            existing.push_str(content);
            write_atomic(&path, existing.as_bytes())?;
        }
        self.recover()?;
        Ok(lock)
    }

    fn remote(&self) -> Result<Option<String>> {
        let url = self
            .git
            .optional(&["config", "--local", "--get", "remote.origin.url"])?;
        if let Some(url) = &url {
            check_url(url)?;
        }
        Ok(url)
    }

    /// Reports local status without contacting the remote.
    pub fn status(&self) -> Result<Status> {
        let Some(memory) = self.memory else {
            let _lock = self.read_lock()?;
            return self.ask_status();
        };
        let lock = open_lock(&self.lock_path()?)?;
        match (lock.try_lock_shared(), memory.last()) {
            (Ok(()), _) => {}
            (Err(TryLockError::WouldBlock), Some(status)) => return Ok(status),
            (Err(TryLockError::WouldBlock), None) => lock.lock_shared()?,
            (Err(TryLockError::Error(error)), _) => return Err(error.into()),
        }
        let evidence = memory::evidence(&self.git.dir)?;
        if let Some(status) = memory.status_for(evidence.as_ref()) {
            return Ok(status);
        }
        let status = self.ask_status()?;
        memory.keep(evidence, &status);
        Ok(status)
    }

    fn ask_status(&self) -> Result<Status> {
        if !self.initialized()? {
            return Ok(Status::default());
        }
        let mut unstaged = vec!["diff", "--quiet", "--no-ext-diff", "--"];
        unstaged.extend(CONTENT);
        let queries: [&[&str]; 7] = [
            &UNTRACKED_QUERY,
            &unstaged,
            &["diff", "--cached", "--quiet", "--no-ext-diff"],
            &PENDING_QUERY,
            &[
                "config",
                "--local",
                "-z",
                "--get-regexp",
                r"^remote\.origin\.(url|lastsync)$",
            ],
            &["rev-parse", "-q", "--verify", "HEAD"],
            &BRANCHES_QUERY,
        ];
        let [untracked, unstaged, staged, pending, config, head, branches] =
            <[_; 7]>::try_from(par_map_large(&queries, |args| self.git.optional(args)))
                .map_err(|_| Error::InvalidOutput)?;
        let untracked = untracked?.unwrap_or_default();
        let unstaged = unstaged?.is_none();
        let staged = staged?.is_none();
        let pending = pending?.unwrap_or_default();
        let config = config?.unwrap_or_default();
        let head = head?;
        let branches = branches?.unwrap_or_default();
        let mut status = Status {
            connection: Connection::Local,
            uncommitted: !self.listed(&untracked)?.is_empty() || unstaged || staged,
            conflicts: Self::parse_pending(&pending)?.into_keys().collect(),
            ..Status::default()
        };
        let setting = |key: &str| {
            config.split_terminator('\0').rev().find_map(|entry| {
                let rest = entry.strip_prefix(key)?;
                match rest {
                    "" => Some(""),
                    _ => rest.strip_prefix('\n'),
                }
            })
        };
        if let Some(url) = setting("remote.origin.url") {
            check_url(url)?;
            status.connection = Connection::Connected(url.to_owned());
            let (_, remote) = self.pick_branch(&branches)?;
            let count = |rev: &str| -> Result<usize> {
                self.git
                    .run(&["rev-list", "--count", rev])?
                    .parse()
                    .map_err(|_| Error::InvalidOutput)
            };
            match (head, remote) {
                (Some(head), Some(remote)) if head != remote => {
                    let counts = self.git.run(&[
                        "rev-list",
                        "--count",
                        "--left-right",
                        &format!("{head}...{remote}"),
                    ])?;
                    let (ahead, behind) = counts.split_once('\t').ok_or(Error::InvalidOutput)?;
                    status.ahead = ahead.parse().map_err(|_| Error::InvalidOutput)?;
                    status.behind = behind.parse().map_err(|_| Error::InvalidOutput)?;
                }
                (Some(head), None) => status.ahead = count(&head)?,
                (None, Some(remote)) => status.behind = count(&remote)?,
                _ => {}
            }
            status.last_sync = setting("remote.origin.lastsync")
                .map(|t| t.parse().map(Timestamp).map_err(|_| Error::InvalidOutput))
                .transpose()?;
        }
        Ok(status)
    }

    /// Creates local history on demand and returns only a new commit.
    pub fn save(&self, message: &str) -> Result<Option<Version>> {
        let _lock = self.prepare()?;
        self.library.exclusively(|_| {
            if self.save_locked(message)?.is_none() {
                return Ok(None);
            }
            Ok(self.history(1)?.pop())
        })
    }

    /// Connects and syncs the backup branch, including unrelated histories.
    /// Uses main for new remotes. An existing main or sole branch takes
    /// precedence over the remote default.
    pub fn connect(&self, url: &str) -> Result<Synced> {
        check_url(url)?;
        let _lock = self.prepare()?;
        let current = self.remote()?;
        if current.as_deref() != Some(url) {
            if current.is_some() {
                self.git.run(&["remote", "remove", "origin"])?;
            }
            self.git.run(&["remote", "add", "origin", url])?;
        }
        self.sync_locked()
    }

    /// Removes the remote but keeps all local versions and conflicts.
    pub fn disconnect(&self) -> Result<()> {
        let _lock = self.lock()?;
        if self.initialized()? && self.remote()?.is_some() {
            self.git.run(&["remote", "remove", "origin"])?;
        }
        Ok(())
    }

    /// Saves local changes, merges the fetched backup branch, and pushes.
    /// Divergent skill folders stay local until resolved. If both sides changed
    /// the same note, preset or prompt file, the local edit wins. The other
    /// version stays in Git history.
    pub fn sync(&self) -> Result<Synced> {
        let _lock = self.prepare()?;
        if self.remote()?.is_none() {
            return Err(Error::Disconnected);
        }
        self.sync_locked()
    }

    /// The backup branch of the remote, and its commit unless the remote is empty.
    fn branch(&self) -> Result<(String, Option<String>)> {
        self.pick_branch(&self.git.run(&BRANCHES_QUERY)?)
    }

    fn pick_branch(&self, refs: &str) -> Result<(String, Option<String>)> {
        let branches: Vec<_> = refs
            .lines()
            .filter_map(|line| line.rsplit_once(' '))
            .filter(|(name, _)| *name != "HEAD")
            .collect();
        let main = branches.iter().find(|(name, _)| *name == "main");
        let named = |(name, id): &(&str, &str)| (name.to_string(), Some(id.to_string()));
        match (main, branches.as_slice()) {
            (Some(main), _) => Ok(named(main)),
            (None, []) => Ok(("main".into(), None)),
            (None, [only]) => Ok(named(only)),
            (None, _) => self
                .git
                .optional(&["symbolic-ref", "-q", "refs/remotes/origin/HEAD"])?
                .and_then(|head| {
                    let name = head.strip_prefix("refs/remotes/origin/")?;
                    branches.iter().find(|branch| branch.0 == name).map(named)
                })
                .ok_or(Error::InvalidRemote),
        }
    }

    fn sync_locked(&self) -> Result<Synced> {
        self.library
            .exclusively(|_| self.save_locked("Save library"))?;
        let mut result = Synced::default();
        match self.exchange(&mut result) {
            Err(Error::PushRace(_)) => self.exchange(&mut result)?,
            outcome => outcome?,
        }
        self.git.run(&[
            "config",
            "--local",
            "remote.origin.lastsync",
            &Timestamp::now().0.to_string(),
        ])?;
        result.conflicts = self.pending()?.into_keys().collect();
        result.received.sort();
        result.received.dedup();
        Ok(result)
    }

    fn exchange(&self, result: &mut Synced) -> Result<()> {
        self.git.network(&[
            "fetch",
            "--progress",
            "--prune",
            "--no-tags",
            "--no-recurse-submodules",
            "origin",
        ])?;
        let (branch, remote) = self.branch()?;
        if remote == self.revision("HEAD")? {
            return Ok(());
        }
        let round = self.apply(Action::Merge, remote.as_deref())?;
        result.received.extend(round.received);
        result.sent = round.sent;
        if remote != self.revision("HEAD")? {
            self.git.network(&[
                "push",
                "--progress",
                "--porcelain",
                "origin",
                &format!("HEAD:refs/heads/{branch}"),
            ])?;
        }
        Ok(())
    }

    /// Lists pending versions without fetching.
    pub fn conflicts(&self) -> Result<Vec<SkillName>> {
        let _lock = self.read_lock()?;
        if !self.initialized()? {
            return Ok(Vec::new());
        }
        Ok(self.pending()?.into_keys().collect())
    }

    /// Applies a choice locally. The next sync shares the result.
    pub fn resolve(&self, name: &SkillName, choice: Choice) -> Result<()> {
        let _lock = self.prepare()?;
        let pending = self.pending()?;
        let source = pending
            .get(name)
            .ok_or_else(|| Error::NoConflict(name.clone()))?;
        self.apply(Action::Resolve(name, choice), Some(source))?;
        Ok(())
    }

    /// Returns the latest versions first, including both sides of merges.
    pub fn versions(&self, limit: usize) -> Result<Vec<Version>> {
        let _lock = self.read_lock()?;
        if !self.initialized()? || self.revision("HEAD")?.is_none() {
            return Ok(Vec::new());
        }
        self.history(limit)
    }

    fn history(&self, limit: usize) -> Result<Vec<Version>> {
        self.git
            .run(&[
                "log",
                "--no-show-signature",
                "--format=%H %ct %s",
                &format!("-{limit}"),
            ])?
            .lines()
            .map(|line| {
                let (id, rest) = line.split_once(' ').ok_or(Error::InvalidOutput)?;
                let (time, message) = rest.split_once(' ').ok_or(Error::InvalidOutput)?;
                let seconds: u64 = time.parse().map_err(|_| Error::InvalidOutput)?;
                Ok(Version {
                    id: VersionId(id.into()),
                    message: message.into(),
                    at: Timestamp(seconds.saturating_mul(1000)),
                })
            })
            .collect()
    }

    /// Saves current edits before restoring the chosen version in a new commit.
    /// Files outside the library keep their latest synced versions.
    pub fn restore(&self, id: &VersionId) -> Result<()> {
        let _lock = self.prepare()?;
        self.apply(Action::Restore, Some(&id.0))?;
        Ok(())
    }
}
