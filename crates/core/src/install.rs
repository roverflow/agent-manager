use am_deploy::Report;
use am_library::{GitSource, NewSkill, SkillName, Source};
use am_sources::{Cancel, Fetched, Found, Latest, Update};
use am_storage::par_map;

use crate::app::App;
use crate::error::{Error, Result};
use crate::history::{Deed, Did};

/// A fetched skill to install, and the name it gets in the library.
#[derive(Debug, Clone, Copy)]
pub struct Pick<'a> {
    /// What it was fetched with.
    pub from: &'a Fetched,
    /// One of the skills in `from`.
    pub found: &'a Found,
    /// Its name in the library.
    pub name: &'a SkillName,
}

/// Each skill to install, with why it was not.
pub type Installed = Vec<(SkillName, Result<()>)>;

/// What an update did.
#[derive(Debug, Default)]
pub struct Updated {
    /// Skills with new files. The old files are in the trash.
    pub changed: Vec<SkillName>,
    /// Skills whose files were already the newest.
    pub unchanged: Vec<SkillName>,
    /// Skills left as they were, and why.
    pub failed: Vec<(SkillName, Error)>,
    /// What happened to agents' copies of skills. An edited copy is not touched. Agents with
    /// a link have the new files without any work.
    pub copies: Vec<Report>,
}

impl App {
    /// Adds fetched skills, from any number of places, to the library.
    ///
    /// # Errors
    /// When the library cannot be saved.
    pub fn install(&self, picks: &[Pick<'_>]) -> Result<Installed> {
        let staged = par_map(picks, |pick| {
            Ok::<_, Error>(NewSkill {
                name: pick.name.clone(),
                staged: self.library().stage(&pick.found.dir)?,
                source: pick.from.source(pick.found),
            })
        });
        let mut results: Vec<Result<()>> = Vec::with_capacity(picks.len());
        let mut new = Vec::new();
        for staged in staged {
            results.push(staged.map(|staged| new.push(staged)));
        }
        let mut added = self.library().add(new)?.into_iter();
        for result in results.iter_mut().filter(|result| result.is_ok()) {
            if let Some(Err(error)) = added.next() {
                *result = Err(error.into());
            }
        }
        Ok(picks
            .iter()
            .map(|pick| pick.name.clone())
            .zip(results)
            .collect())
    }

    /// Asks the sources of all skills that have one for updates.
    #[must_use]
    pub fn check_updates(
        &self,
        cancel: &Cancel,
    ) -> Vec<(SkillName, Result<Update, am_sources::Error>)> {
        self.fetcher().updates(&self.with_source(None), cancel)
    }

    /// Gets the newest version of skills, or of all skills when `names` is `None`. Skills
    /// without a source are left out.
    ///
    /// # Errors
    /// When the library, the settings or the records of copies cannot be read or saved.
    pub fn update(&self, names: Option<&[SkillName]>, cancel: &Cancel) -> Result<Updated> {
        let latest = self.fetcher().latest(&self.with_source(names), cancel);
        let staged = par_map(&latest, |(name, latest)| self.stage_latest(name, latest));

        let snapshot = self.library().refresh()?;
        let mut updated = Updated::default();
        let (mut new, mut same) = (Vec::new(), Vec::new());
        for ((name, _), staged) in latest.iter().zip(staged) {
            let current = snapshot
                .skill(name)
                .and_then(|skill| skill.content.as_ref());
            match staged {
                Err(error) => updated.failed.push((name.clone(), error)),
                Ok(staged) if current.is_some_and(|c| c.digest == *staged.staged.digest()) => {
                    same.push((staged.name, staged.source));
                }
                Ok(staged) => new.push(staged),
            }
        }
        if !same.is_empty() {
            self.library().edit(|catalog| {
                for (name, source) in same {
                    if let Some(record) = catalog.skills.get_mut(&name) {
                        record.source = source;
                    }
                    updated.unchanged.push(name);
                }
                Ok::<_, Error>(())
            })?;
        }
        if new.is_empty() {
            return Ok(updated);
        }
        let names: Vec<SkillName> = new.iter().map(|new| new.name.clone()).collect();
        for (name, result) in names.into_iter().zip(self.library().replace(new)?) {
            match result {
                Ok(_) => updated.changed.push(name),
                Err(error) => updated.failed.push((name, error.into())),
            }
        }
        if !updated.changed.is_empty() {
            let deed = Deed::new(Did::Updated, updated.changed.clone());
            self.history().note(self.library(), deed);
        }
        for survey in self.survey_everywhere()? {
            updated
                .copies
                .push(self.deployer().refresh_copies(&survey)?);
        }
        Ok(updated)
    }

    fn stage_latest(
        &self,
        name: &SkillName,
        latest: &Result<Latest, am_sources::Error>,
    ) -> Result<NewSkill> {
        let latest = latest.as_ref().map_err(Clone::clone)?;
        Ok(NewSkill {
            name: name.clone(),
            staged: self.library().stage(&latest.dir)?,
            source: latest.source.clone(),
        })
    }

    fn with_source(&self, names: Option<&[SkillName]>) -> Vec<(SkillName, GitSource)> {
        self.library()
            .snapshot()
            .skills
            .iter()
            .filter(|skill| names.is_none_or(|names| names.contains(&skill.name)))
            .filter_map(|skill| match &skill.record.source {
                Source::Git(source) => Some((skill.name.clone(), source.clone())),
                Source::Local => None,
            })
            .collect()
    }
}
