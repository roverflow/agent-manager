use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use am_library::SkillName;
use am_storage::{Occupant, Trashed, link, occupant, par_map, place, remove_link};
use serde::{Deserialize, Serialize};

use crate::places::resolve;
use crate::survey::{has_manifest, linked_skill};
use crate::{
    Action, Deployer, Error, How, Ledger, Plan, Reason, Record, Result, State, Step, Survey,
    digest, io,
};

/// Every target in plan order. One failure does not stop unrelated steps.
#[derive(Debug, Default)]
pub struct Report {
    /// Includes unchanged targets and failures.
    pub items: Vec<Item>,
}

/// The outcome at a single path.
#[derive(Debug)]
pub struct Item {
    /// The deployment target.
    pub path: PathBuf,
    /// The actual operation, including any fallback to a copy.
    pub result: Result<Action>,
    /// The previous occupant, recoverable through the library's trash.
    pub trashed: Option<Trashed>,
    removed: Option<Removed>,
}

#[derive(Debug, Clone)]
struct Removed {
    skill: SkillName,
    occupant: Occupant,
    record: Option<Record>,
}

/// A deployment that was taken away, with all that is needed to bring it back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Withdrawn {
    path: PathBuf,
    skill: SkillName,
    occupant: Occupant,
    record: Option<Record>,
    trashed: Option<Trashed>,
}

impl Withdrawn {
    /// Which skill it was.
    #[must_use]
    pub fn skill(&self) -> &SkillName {
        &self.skill
    }

    /// Where it was.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Its files in the trash, when it was a copy.
    #[must_use]
    pub fn trashed(&self) -> Option<&Trashed> {
        self.trashed.as_ref()
    }
}

impl Report {
    /// The deployments that were taken away, for [`Deployer::put_back`].
    #[must_use]
    pub fn withdrawn(&self) -> Vec<Withdrawn> {
        self.items
            .iter()
            .filter_map(|item| {
                let removed = item.removed.clone()?;
                Some(Withdrawn {
                    path: item.path.clone(),
                    skill: removed.skill,
                    occupant: removed.occupant,
                    record: removed.record,
                    trashed: item.trashed.clone(),
                })
            })
            .collect()
    }
}

impl Deployer {
    /// Rechecks each change under the ledger lock and saves the batch once.
    ///
    /// # Errors
    /// Conflicts block the entire batch. Ledger failures affect the whole batch.
    /// See [`Report::items`] for individual filesystem errors.
    pub fn apply(&self, plan: Plan) -> Result<Report> {
        if !plan.conflicts.is_empty() {
            return Err(Error::Conflicts(plan.conflicts));
        }
        if plan.skills != self.skills || resolve(&self.skills)? != self.skills {
            return Err(Error::Changed(plan.skills));
        }
        if plan.steps.iter().all(|step| step.action == Action::Keep) {
            return Ok(Report {
                items: plan
                    .steps
                    .into_iter()
                    .map(|step| Item {
                        path: step.path,
                        result: Ok(Action::Keep),
                        trashed: None,
                        removed: None,
                    })
                    .collect(),
            });
        }
        let mut report = Report::default();
        let result = self.ledger.update(|ledger| {
            let outcomes = par_map(&plan.steps, |step| {
                let mut trashed = None;
                let result = self.execute(step, ledger, &mut trashed);
                (result, trashed)
            });
            for (step, (result, trashed)) in plan.steps.into_iter().zip(outcomes) {
                if trashed.is_some() || (result.is_ok() && step.action != Action::Keep) {
                    ledger.remove(&step.path);
                }
                let removed =
                    (result.is_ok() && step.action == Action::Remove).then_some(Removed {
                        skill: step.skill,
                        occupant: step.occupant,
                        record: step.record,
                    });
                let result = result.map(|record| match record {
                    Some(record) => {
                        ledger.insert(step.path.clone(), record);
                        Action::Install(How::Copy)
                    }
                    None => step.action,
                });
                report.items.push(Item {
                    path: step.path,
                    result,
                    trashed,
                    removed,
                });
            }
            Ok::<_, am_storage::Error>(())
        });
        match result {
            Ok(()) => Ok(report),
            Err(source) if report.items.is_empty() => Err(source.into()),
            Err(source) => Err(Error::Save { source, report }),
        }
    }

    /// Undoes removals exactly: links lead where they led, and copies have the
    /// files they had, with any edits. Only the deployments of `skills` come back.
    ///
    /// # Errors
    /// When the copy records cannot be saved. An item fails on its own when something else is
    /// at its path now or its files are no longer in the trash.
    pub fn put_back(&self, withdrawn: &[Withdrawn], skills: &[SkillName]) -> Result<Report> {
        let mut done = Report::default();
        let result = self.ledger.update(|ledger| {
            for item in withdrawn.iter().filter(|one| skills.contains(&one.skill)) {
                let (how, result) = match (&item.trashed, &item.occupant) {
                    (Some(trashed), _) => (How::Copy, self.trash.restore(&trashed.id).map(drop)),
                    (None, Occupant::Link(target)) => (How::Link, link(target, &item.path)),
                    _ => continue,
                };
                if result.is_ok()
                    && let Some(record) = &item.record
                {
                    ledger.insert(item.path.clone(), record.clone());
                }
                done.items.push(Item {
                    path: item.path.clone(),
                    result: result.map(|()| Action::Install(how)).map_err(Error::from),
                    trashed: None,
                    removed: None,
                });
            }
            Ok::<_, am_storage::Error>(())
        });
        match result {
            Ok(()) => Ok(done),
            Err(source) => Err(Error::Save {
                source,
                report: done,
            }),
        }
    }

    /// Updates writable copies in the survey. Edited copies get [`Error::Edited`]
    /// in their own results and do not block updates to other copies.
    ///
    /// # Errors
    /// The same batch errors as [`Self::apply`].
    pub fn refresh_copies(&self, survey: &Survey) -> Result<Report> {
        let mut steps = Vec::new();
        let mut skipped = Vec::new();
        for folder in survey.folders() {
            if folder.place.writers().is_empty() {
                continue;
            }
            for (relative, state) in folder.entries() {
                let State::Copied { skill, edited, .. } = state else {
                    continue;
                };
                if relative != skill.as_ref() {
                    continue;
                }
                if *edited {
                    let path = folder.place.dir.join(relative);
                    skipped.push(Item {
                        result: Err(Error::Edited(path.clone())),
                        path,
                        trashed: None,
                        removed: None,
                    });
                } else {
                    steps.push(survey.step(folder, relative, skill, Some(How::Copy)));
                }
            }
        }
        let mut report = self.apply(Plan {
            skills: survey.skills.clone(),
            steps,
            conflicts: Vec::new(),
        })?;
        report.items.extend(skipped);
        Ok(report)
    }

    fn execute(
        &self,
        step: &Step,
        ledger: &Ledger,
        trashed: &mut Option<Trashed>,
    ) -> Result<Option<Record>> {
        if step.action == Action::Keep {
            return Ok(None);
        }
        let path = &step.path;
        let source = self.skills.join(&step.skill);
        self.check(step, ledger, &source)?;
        if let Occupant::Link(target) = &step.occupant
            && step.protection.is_none()
        {
            if linked_skill(target, &self.skills)?.is_none() {
                return Err(Error::Changed(path.clone()));
            }
            remove_link(path)?;
        } else if step.occupant != Occupant::Absent {
            *trashed = Some(self.trash.take(path)?);
        }
        let Action::Install(how) = step.action else {
            return Ok(None);
        };
        match Self::install(step, &source, how) {
            Err(error) => {
                if let Some(item) = trashed {
                    self.trash.restore(&item.id)?;
                    *trashed = None;
                } else if let Occupant::Link(previous) = &step.occupant {
                    link(previous, path)?;
                }
                Err(error)
            }
            result => result,
        }
    }

    fn check(&self, step: &Step, ledger: &Ledger, source: &Path) -> Result<()> {
        let path = &step.path;
        if matches!(step.action, Action::Install(_)) && !has_manifest(source)? {
            return Err(Error::Missing(step.skill.clone()));
        }
        if let Occupant::Link(_) = occupant(source)? {
            match fs::canonicalize(source) {
                Ok(real) if real.starts_with(path) || path.starts_with(&real) => {
                    return Err(Error::Overlap(path.clone()));
                }
                Ok(_) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(io(source, error)),
            }
        }
        let parent = path.parent().ok_or_else(|| Error::Changed(path.clone()))?;
        if step.protection == Some(Reason::Folder)
            || self.skills.starts_with(path)
            || path.starts_with(&self.skills)
            || self.ledger.path().starts_with(path)
        {
            return Err(Error::Overlap(path.clone()));
        }
        for alias in &step.aliases {
            if resolve(alias)? != parent {
                return Err(Error::Changed(alias.clone()));
            }
        }
        if resolve(parent)? != parent
            || ledger.get(path) != step.record.as_ref()
            || occupant(path)? != step.occupant
        {
            return Err(Error::Changed(path.clone()));
        }
        if let Some(before) = &step.digest
            && digest(path)? != *before
        {
            return Err(Error::Changed(path.clone()));
        }
        Ok(())
    }

    fn install(step: &Step, source: &Path, how: How) -> Result<Option<Record>> {
        if how == How::Link {
            match link(source, &step.path) {
                Ok(()) => return Ok(None),
                Err(am_storage::Error::Io { source, .. })
                    if matches!(
                        source.kind(),
                        ErrorKind::PermissionDenied | ErrorKind::Unsupported
                    ) || (cfg!(windows) && source.raw_os_error() == Some(1314)) => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(Some(Record {
            skill: step.skill.clone(),
            digest: place(source, &step.path)?,
            fallback: how == How::Link || step.record.as_ref().is_some_and(|r| r.fallback),
        }))
    }
}
