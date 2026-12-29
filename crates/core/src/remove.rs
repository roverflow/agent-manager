use std::path::PathBuf;

use am_deploy::{Error as DeployError, Report, Withdrawn, withdraw};
use am_library::{Removed, SkillName};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::error::{Error, Result};
use crate::history::{ActionId, Deed, Did};

/// Removed skills, with all that is needed to bring them back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removal {
    pub(crate) removed: Vec<Removed>,
    withdrawn: Vec<Withdrawn>,
    /// Agents' folders that could not be read. Links to the removed skills may be left there.
    pub unreadable: Vec<PathBuf>,
    /// Copies that went with edits in them. Bringing the skills back brings the edits back.
    #[serde(skip)]
    pub edited: Vec<PathBuf>,
    /// For [`App::undo`].
    #[serde(skip)]
    pub action: Option<ActionId>,
}

impl Removal {
    pub(crate) fn only(&self, skills: &[SkillName]) -> Self {
        let mut part = self.clone();
        part.removed
            .retain(|removed| skills.contains(&removed.name));
        part.withdrawn.retain(|gone| skills.contains(gone.skill()));
        part
    }
}

/// What undoing a removal brought back.
#[derive(Debug)]
pub struct Undone {
    /// Each skill, with why it is not in the library again.
    pub skills: Vec<(SkillName, Result<()>)>,
    /// What happened in the folders of agents and projects.
    pub deployed: Result<Report, DeployError>,
}

impl App {
    /// Takes skills out of every agent and project, then moves them to the trash. A skill of
    /// the user's own that only has the same name stays.
    ///
    /// # Errors
    /// [`DeployError::Conflicts`] when an agent's copy was edited, unless `discard_edits`, and
    /// [`LibraryError::NoSkill`]. Nothing has changed then. [`Error::Incomplete`] when the work
    /// stopped halfway. The skills are still in the library then, so either try again or pass
    /// what was done to [`App::undo_remove`].
    pub fn remove(&self, names: &[SkillName], discard_edits: bool) -> Result<Removal> {
        self.check_skills(names)?;
        let mut removal = Removal::default();
        let mut plans = Vec::new();
        let mut conflicts = Vec::new();
        for survey in self.survey_everywhere()? {
            let unreadable = survey.unreadable().iter().map(|failed| failed.dir.clone());
            removal.unreadable.extend(unreadable);
            let plan = withdraw(&survey, names, discard_edits);
            conflicts.extend(plan.conflicts().iter().cloned());
            removal.edited.extend(plan.edited().map(PathBuf::from));
            plans.push(plan);
        }
        if !conflicts.is_empty() {
            return Err(DeployError::Conflicts(conflicts).into());
        }
        let result = plans
            .into_iter()
            .try_for_each(|plan| {
                let (report, failed) = match self.deployer().apply(plan) {
                    Err(DeployError::Save { source, report }) => (report, Some(source.into())),
                    result => (result?, None),
                };
                removal.withdrawn.extend(report.withdrawn());
                let first = report.items.into_iter().find_map(|item| item.result.err());
                failed.or(first).map_or(Ok(()), |error| Err(error.into()))
            })
            .and_then(|()| Ok(self.library().remove(names)?));
        match result {
            Ok(removed) => {
                removal.removed = removed;
                let deed = Deed {
                    removal: Some(removal.clone()),
                    ..Deed::new(Did::Removed, names.to_vec())
                };
                removal.action = Some(self.history().note(self.library(), deed));
                Ok(removal)
            }
            Err(source) => Err(Error::Incomplete {
                source: Box::new(source),
                done: Box::new(removal),
            }),
        }
    }

    /// Brings removed skills back to the library, and to the agents and projects as they had
    /// them, with any edits. One that cannot come back does not hold back the others.
    #[must_use]
    pub fn undo_remove(&self, removal: &Removal) -> Undone {
        let restore = |removed: &Removed| {
            let result = self.library().restore(removed).map_err(Error::from);
            (removed.name.clone(), result)
        };
        let skills: Vec<_> = removal.removed.iter().map(restore).collect();
        let failed = |name: &SkillName| {
            skills
                .iter()
                .any(|(skill, result)| skill == name && result.is_err())
        };
        let snapshot = self.library().snapshot();
        let back: Vec<SkillName> = snapshot
            .skills
            .iter()
            .filter(|skill| !failed(&skill.name))
            .map(|skill| skill.name.clone())
            .collect();
        let deployed = self.deployer().put_back(&removal.withdrawn, &back);
        let restored: Vec<SkillName> = skills
            .iter()
            .filter(|(_, result)| result.is_ok())
            .map(|(name, _)| name.clone())
            .collect();
        if !restored.is_empty() {
            self.history()
                .note(self.library(), Deed::new(Did::PutBack, restored));
        }
        Undone { skills, deployed }
    }
}
