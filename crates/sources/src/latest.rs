use std::path::PathBuf;
use std::sync::Arc;

use am_library::{GitSource, SkillName, Source, is_skill_dir};

use crate::cancel::Cancel;
use crate::discover::{escaping_link, join};
use crate::error::{Error, Result};
use crate::fetch::{Checkout, Fetcher};
use crate::repo::Repo;

/// The newest version of an installed skill, ready to replace it in the library. Its folder
/// stays until every [`Latest`] from the same repository is dropped.
#[derive(Debug, Clone)]
pub struct Latest {
    /// Where its files are now.
    pub dir: PathBuf,
    /// What to record: the same repository, branch and folder, at the newest commit.
    pub source: Source,
    _checkout: Arc<Checkout>,
}

impl Fetcher {
    /// Gets the newest version of installed skills, in the order given.
    ///
    /// Each repository and branch is asked once for its newest commit and once for the files
    /// of all its skills together, and a few repositories at a time.
    ///
    /// The errors of one skill do not concern the others: [`Error::NoPath`] when its folder
    /// is gone, [`Error::NoSkills`] when the folder no longer holds a skill, and
    /// [`Error::EscapingLink`].
    pub fn latest(
        &self,
        skills: &[(SkillName, GitSource)],
        cancel: &Cancel,
    ) -> Vec<(SkillName, Result<Latest>)> {
        self.by_repository(skills, |sources| self.check_out_newest(sources, cancel))
    }

    fn check_out_newest(
        &self,
        sources: &[&GitSource],
        cancel: &Cancel,
    ) -> Result<Vec<Result<Latest>>> {
        let Some(first) = sources.first() else {
            return Ok(Vec::new());
        };
        let repo = Repo::open(&self.git, &self.cache_dir, &first.url, cancel)?;
        let tip = repo.tip(first.branch.as_deref(), cancel)?;
        let newest = repo.fetch_tip(&tip, cancel)?;
        let folders: Vec<String> = sources
            .iter()
            .map(|source| match source.subpath.as_str() {
                "" => format!("{newest}^{{tree}}"),
                subpath => format!("{newest}:{subpath}"),
            })
            .collect();
        let present = repo.resolve(&folders, cancel)?;
        let mut wanted: Vec<String> = sources
            .iter()
            .zip(&present)
            .filter(|(_, id)| id.is_some())
            .map(|(source, _)| source.subpath.clone())
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        let checkout = Arc::new(Checkout::new(&self.cache_dir)?);
        let tree = checkout.tree();
        if !wanted.is_empty() {
            repo.check_out(&newest, &wanted, &tree, cancel)?;
        }
        drop(repo);

        let each = sources
            .iter()
            .zip(present)
            .map(|(source, id)| -> Result<Latest> {
                if id.is_none() {
                    return Err(Error::NoPath(source.subpath.clone()));
                }
                let dir = join(&tree, &source.subpath);
                if !is_skill_dir(&dir) {
                    return Err(Error::NoSkills);
                }
                if let Some(link) = escaping_link(&dir)? {
                    return Err(Error::EscapingLink {
                        skill: source.subpath.clone(),
                        link,
                    });
                }
                Ok(Latest {
                    dir,
                    source: Source::Git(GitSource {
                        revision: newest.clone(),
                        ..GitSource::clone(source)
                    }),
                    _checkout: Arc::clone(&checkout),
                })
            })
            .collect();
        Ok(each)
    }
}

#[cfg(test)]
#[path = "latest_tests.rs"]
mod tests;
