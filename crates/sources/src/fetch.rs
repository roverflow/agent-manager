use std::fs;
use std::path::{Path, PathBuf};

use am_library::{GitSource, Manifest, Source};
use am_storage::staging_dir;

use crate::cancel::Cancel;
use crate::discover::{escaping_link, join, pick, skill_dirs, skill_dirs_on_disk};
use crate::error::{Error, Result, io_error};
use crate::git::Git;
use crate::origin::{Origin, Remote, Within};
use crate::repo::{Refs, Repo, Tip};

/// Gets skills from folders and git repositories, keeping a cache of each repository.
#[derive(Debug, Clone)]
pub struct Fetcher {
    pub(crate) cache_dir: PathBuf,
    pub(crate) git: Git,
}

/// Skills ready to be staged into the library. Their folders stay as they are until this is
/// dropped; for a repository they are a private copy that is deleted then.
#[derive(Debug)]
pub struct Fetched {
    /// The commit they were taken from, or `None` for a folder.
    pub revision: Option<String>,
    /// The skills the origin points at. When it named one, only that one.
    pub skills: Vec<Found>,
    /// Skills that were found but cannot be used, because a link in them leads out.
    pub refused: Vec<Refused>,
    remote: Option<(String, Option<String>)>,
    _checkout: Option<Checkout>,
}

/// One skill folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Where its files are now.
    pub dir: PathBuf,
    /// Its folder in the repository or the chosen folder, with `/`, or empty for the top.
    pub subpath: String,
    /// The name of its folder where it came from. For a skill at the top of a repository,
    /// the repository's name.
    pub name: String,
    /// What its `SKILL.md` says.
    pub manifest: Manifest,
}

/// A skill that is not offered, and the link that is the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// Its folder, as in [`Found::subpath`].
    pub subpath: String,
    /// The link that leads out of it, relative to its folder.
    pub link: String,
}

/// A private folder that files are checked out into, deleted when dropped.
#[derive(Debug)]
pub(crate) struct Checkout(PathBuf);

impl Checkout {
    pub(crate) fn new(cache_dir: &Path) -> Result<Self> {
        let checkout = Self(staging_dir(&cache_dir.join("checkouts"))?);
        let tree = checkout.tree();
        fs::create_dir(&tree).map_err(|e| io_error("create", tree, e))?;
        Ok(checkout)
    }

    /// Where the files go.
    pub(crate) fn tree(&self) -> PathBuf {
        self.0.join("tree")
    }
}

impl Drop for Checkout {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

impl Fetcher {
    /// Uses the `git` on the `PATH` and keeps its caches in `cache_dir`.
    #[must_use]
    pub fn new(cache_dir: PathBuf) -> Self {
        let git = Git::new("git", &cache_dir, false);
        Self { cache_dir, git }
    }

    /// One that also fetches from `file://` repositories, for tests.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn with_local_repositories(cache_dir: PathBuf) -> Self {
        let git = Git::new("git", &cache_dir, true);
        Self { cache_dir, git }
    }

    /// Finds the skills at an origin and, for a repository, copies them out of it.
    ///
    /// A repository is asked once for its current commit; it is downloaded only when that
    /// commit is not in the cache, and then without file contents. Only the files of the
    /// skills come next, in one request.
    ///
    /// # Errors
    /// [`Error::NoSkills`], [`Error::NoSkill`] when the named one is not there,
    /// [`Error::EscapingLink`] when every skill found has a link that leads out, and the
    /// failures of git and the disk.
    pub fn fetch(&self, origin: &Origin, cancel: &Cancel) -> Result<Fetched> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let fetched = match origin {
            Origin::Folder(root) => {
                let name = root
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned());
                let dirs = skill_dirs_on_disk(root)?;
                let skills = found(root, &dirs, &name.unwrap_or_default())?;
                Fetched {
                    revision: None,
                    skills,
                    refused: Vec::new(),
                    remote: None,
                    _checkout: None,
                }
            }
            Origin::Git(remote) => self.fetch_git(remote, cancel)?,
        };
        fetched.screen()
    }

    fn fetch_git(&self, remote: &Remote, cancel: &Cancel) -> Result<Fetched> {
        let repo = Repo::open(&self.git, &self.cache_dir, &remote.url, cancel)?;
        let (branch, commit, scope) = match &remote.within {
            Within::Ref { branch, subpath } => {
                let commit = match branch {
                    None => repo.fetch_head(cancel)?,
                    Some(name) => repo.fetch_tip(&repo.tip(Some(name), cancel)?, cancel)?,
                };
                (branch.clone(), commit, subpath.clone())
            }
            Within::Tree(tail) => {
                let (name, tip, subpath) =
                    split_tree(tail, &repo.refs(cancel)?).ok_or_else(|| {
                        Error::NoRef(tail.split('/').next().unwrap_or(tail).to_owned())
                    })?;
                (Some(name), repo.fetch_tip(&tip, cancel)?, subpath)
            }
        };
        let files = repo.files(&commit, &scope, cancel)?;
        let mut dirs = skill_dirs(files.iter().map(String::as_str));
        let mut by_manifest = None;
        if let Some(name) = &remote.skill {
            match pick(&dirs, name) {
                Some(dir) => dirs = vec![dir.clone()],
                None => by_manifest = Some(name),
            }
        }
        if dirs.is_empty() {
            return Err(remote.skill.clone().map_or(Error::NoSkills, Error::NoSkill));
        }
        let in_repo: Vec<String> = dirs.iter().map(|dir| child(&scope, dir)).collect();
        let checkout = Checkout::new(&self.cache_dir)?;
        let tree = checkout.tree();
        repo.check_out(&commit, &in_repo, &tree, cancel)?;
        drop(repo);

        let mut skills = found(&tree, &in_repo, &repo_name(&remote.url))?;
        if let Some(name) = by_manifest {
            let best = skills
                .iter()
                .filter(|skill| skill.manifest.name.as_deref() == Some(name.as_str()))
                .min_by_key(|skill| (skill.subpath.split('/').count(), &skill.subpath));
            skills = vec![best.cloned().ok_or_else(|| Error::NoSkill(name.clone()))?];
        }
        Ok(Fetched {
            revision: Some(commit),
            skills,
            refused: Vec::new(),
            remote: Some((remote.url.clone(), branch)),
            _checkout: Some(checkout),
        })
    }
}

impl Fetched {
    /// What to record as the source of a skill taken from here.
    #[must_use]
    pub fn source(&self, found: &Found) -> Source {
        match (&self.remote, &self.revision) {
            (Some((url, branch)), Some(revision)) => Source::Git(GitSource {
                url: url.clone(),
                subpath: found.subpath.clone(),
                branch: branch.clone(),
                revision: revision.clone(),
            }),
            _ => Source::Local,
        }
    }

    /// Moves skills with a link leading out into `refused`, and fails when none is left.
    fn screen(mut self) -> Result<Self> {
        let mut kept = Vec::with_capacity(self.skills.len());
        for skill in self.skills {
            match escaping_link(&skill.dir)? {
                Some(link) => self.refused.push(Refused {
                    subpath: skill.subpath,
                    link,
                }),
                None => kept.push(skill),
            }
        }
        self.skills = kept;
        match self.refused.first() {
            Some(refused) if self.skills.is_empty() => Err(Error::EscapingLink {
                skill: refused.subpath.clone(),
                link: refused.link.clone(),
            }),
            _ if self.skills.is_empty() => Err(Error::NoSkills),
            _ => Ok(self),
        }
    }
}

fn found(root: &Path, dirs: &[String], top_name: &str) -> Result<Vec<Found>> {
    let mut skills = Vec::with_capacity(dirs.len());
    for subpath in dirs {
        let path = join(root, subpath);
        let Some(manifest) = Manifest::read(&path)? else {
            continue;
        };
        let name = subpath.rsplit('/').next().filter(|name| !name.is_empty());
        skills.push(Found {
            name: name.unwrap_or(top_name).to_owned(),
            dir: path,
            subpath: subpath.clone(),
            manifest,
        });
    }
    Ok(skills)
}

fn child(parent: &str, dir: &str) -> String {
    match (parent.is_empty(), dir.is_empty()) {
        (true, _) => dir.to_owned(),
        (_, true) => parent.to_owned(),
        _ => format!("{parent}/{dir}"),
    }
}

fn repo_name(url: &str) -> String {
    let path = url.trim_end_matches('/');
    let last = path.rsplit(['/', ':']).next().unwrap_or(path);
    last.strip_suffix(".git").unwrap_or(last).to_owned()
}

/// Splits the part of a web URL after `/tree/` into a branch or tag and a folder.
/// Branches come first, so that a tag called `main/v1` cannot take a URL that means branch
/// `main` and folder `v1`. Git allows no two branches, or tags, where one name is a folder
/// of the other, so at most one of each fits.
fn split_tree(tail: &str, refs: &Refs) -> Option<(String, Tip, String)> {
    let fits = |name: &str| {
        tail == name
            || tail
                .strip_prefix(name)
                .is_some_and(|rest| rest.starts_with('/'))
    };
    let (kind, tip) = [("heads", &refs.heads), ("tags", &refs.tags)]
        .into_iter()
        .find_map(|(kind, tips)| Some((kind, tips.iter().find(|tip| fits(&tip.refname))?)))?;
    let subpath = tail[tip.refname.len()..].trim_start_matches('/').to_owned();
    let full = Tip {
        refname: format!("refs/{kind}/{}", tip.refname),
        commit: tip.commit.clone(),
    };
    Some((tip.refname.clone(), full, subpath))
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;
