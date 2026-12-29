use am_library::{GitSource, SkillName};

use crate::cancel::Cancel;
use crate::error::{Error, Result};
use crate::fetch::Fetcher;
use crate::repo::Repo;

/// Whether a skill has a newer version at its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// Its folder is the same at the newest commit.
    Current,
    /// Its folder changed. Fetch `revision` to get it.
    Available {
        /// The newest commit of the branch it follows.
        revision: String,
    },
    /// The branch moved, but whether the skill's folder changed could not be told, because
    /// the remote would not give the installed commit. Fetching `revision` may change nothing.
    Possible {
        /// The newest commit of the branch it follows.
        revision: String,
    },
}

impl Fetcher {
    /// Checks installed skills for updates, in the order given.
    ///
    /// Each repository and branch is asked once, however many skills come from it, and a few
    /// repositories at a time. When the branch moved, a skill counts as updated only when its
    /// own folder changed; finding that out downloads folder listings, never files.
    ///
    /// The error [`Error::NoPath`] means the skill's folder is gone from the newest commit.
    pub fn updates(
        &self,
        skills: &[(SkillName, GitSource)],
        cancel: &Cancel,
    ) -> Vec<(SkillName, Result<Update>)> {
        self.by_repository(skills, |sources| self.compare(sources, cancel))
    }

    fn compare(&self, sources: &[&GitSource], cancel: &Cancel) -> Result<Vec<Result<Update>>> {
        let Some(first) = sources.first() else {
            return Ok(Vec::new());
        };
        let repo = Repo::open(&self.git, &self.cache_dir, &first.url, cancel)?;
        let tip = repo.tip(first.branch.as_deref(), cancel)?;
        if sources.iter().all(|source| source.revision == tip.commit) {
            return Ok(sources.iter().map(|_| Ok(Update::Current)).collect());
        }
        let newest = repo.fetch_tip(&tip, cancel)?;
        let mut olds: Vec<&str> = sources
            .iter()
            .map(|source| source.revision.as_str())
            .filter(|revision| *revision != newest && is_commit_id(revision))
            .collect();
        olds.sort_unstable();
        olds.dedup();
        let wanted: Vec<String> = olds.iter().map(|old| format!("{old}^{{commit}}")).collect();
        let present = repo.resolve(&wanted, cancel)?;
        let missing: Vec<&str> = olds
            .iter()
            .zip(&present)
            .filter(|(_, id)| id.is_none())
            .map(|(old, _)| *old)
            .collect();
        fetch_olds(&repo, &missing, cancel)?;

        let folder = |commit: &str, subpath: &str| {
            if subpath.is_empty() {
                format!("{commit}^{{tree}}")
            } else {
                format!("{commit}:{subpath}")
            }
        };
        let mut revs = Vec::with_capacity(sources.len() * 2);
        for source in sources {
            revs.push(folder(&newest, &source.subpath));
            if is_commit_id(&source.revision) {
                revs.push(folder(&source.revision, &source.subpath));
            }
        }
        let mut ids = repo.resolve(&revs, cancel)?.into_iter();
        Ok(sources
            .iter()
            .map(|source| {
                let new = ids.next().flatten();
                let old = is_commit_id(&source.revision)
                    .then(|| ids.next().flatten())
                    .flatten();
                let revision = newest.clone();
                match (new, old) {
                    _ if source.revision == newest => Ok(Update::Current),
                    (None, _) => Err(Error::NoPath(source.subpath.clone())),
                    (Some(new), Some(old)) if new == old => Ok(Update::Current),
                    (Some(_), Some(_)) => Ok(Update::Available { revision }),
                    (Some(_), None) => Ok(Update::Possible { revision }),
                }
            })
            .collect())
    }
}

/// Fetches the installed commits that are not here, in one request. When the remote refuses
/// that, because one of them is gone after a force push, each is asked for alone, and those
/// it still refuses stay missing.
fn fetch_olds(repo: &Repo<'_>, missing: &[&str], cancel: &Cancel) -> Result<()> {
    let refused = |result: Result<()>| match result {
        Err(Error::Git { .. }) => Ok(true),
        other => other.map(|()| false),
    };
    if missing.is_empty() || !refused(repo.fetch_commits(missing, cancel))? || missing.len() == 1 {
        return Ok(());
    }
    for old in missing {
        refused(repo.fetch_commits(&[old], cancel))?;
    }
    Ok(())
}

pub(crate) fn is_commit_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}
