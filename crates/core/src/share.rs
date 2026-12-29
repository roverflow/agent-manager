use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use am_agents::AgentKey;
use am_deploy::{
    Action, Conflict, Error as DeployError, Plan, Report, Request, Survey, Want, Withdrawn, plan,
    withdraw,
};
use am_library::{Error as LibraryError, SkillName};

use crate::app::App;
use crate::error::Result;
use crate::history::{ActionId, Deed, Did, Undo};

/// What changed when skills were given to agents or taken from them.
#[derive(Debug, Default)]
pub struct Shared {
    /// The skills that something changed for.
    pub skills: Vec<SkillName>,
    /// The agents that something changed for. That includes any that read the same folder as
    /// an agent that was asked for.
    pub agents: Vec<AgentKey>,
    /// What was in the way, and stays as it is.
    pub kept: Vec<Conflict>,
    /// Copies that were taken with edits in them. [`App::undo`] brings the edits back.
    pub edited: Vec<PathBuf>,
    /// What went wrong, and where.
    pub failed: Vec<(PathBuf, DeployError)>,
    /// For [`App::undo`]. `None` when nothing changed.
    pub action: Option<ActionId>,
}

impl App {
    /// Gives skills in the library to agents, for every project. Whatever an agent already has
    /// under the same name stays.
    ///
    /// # Errors
    /// [`LibraryError::NoSkill`], or when the library, the settings or the records of copies
    /// cannot be read. Nothing has changed then.
    pub fn give(&self, skills: &[SkillName], agents: &[AgentKey]) -> Result<Shared> {
        self.give_scoped(None, skills, agents)
    }

    /// Gives skills in the library to agents inside `project`. Whatever an agent already has
    /// under the same name stays.
    ///
    /// # Errors
    /// As for [`App::give`].
    pub fn give_to_project(
        &self,
        project: &Path,
        skills: &[SkillName],
        agents: &[AgentKey],
    ) -> Result<Shared> {
        self.give_scoped(Some(project), skills, agents)
    }

    fn give_scoped(
        &self,
        project: Option<&Path>,
        skills: &[SkillName],
        agents: &[AgentKey],
    ) -> Result<Shared> {
        self.check_skills(skills)?;
        let survey = self.survey(project)?;
        let request = Request {
            skills: skills.to_vec(),
            agents: agents.to_vec(),
            want: Want::Present,
            how: self.settings()?.how(),
            replace: false,
            shared: false,
        };
        let mut plan = plan(&survey, &request);
        let mut shared = Shared {
            kept: plan.skip_conflicts(),
            ..Shared::default()
        };
        let places = places(&plan);
        let report = self.carry_out(plan, &mut shared.failed)?;
        let done: HashSet<&Path> = report
            .items
            .iter()
            .filter(|item| matches!(item.result, Ok(Action::Install(_))))
            .map(|item| item.path.as_path())
            .collect();
        let given: Vec<_> = places
            .into_iter()
            .filter(|(_, path)| done.contains(path.as_path()))
            .collect();
        shared.note(Did::Given, &survey, given, Vec::new(), self);
        Ok(shared)
    }

    /// Takes skills from agents, for every project. The library keeps them. A skill of the
    /// agent's own that only has the same name stays, and so does one the agent reads in
    /// another agent's folder. Edited copies go to the trash.
    ///
    /// # Errors
    /// As for [`App::give`].
    pub fn take(&self, skills: &[SkillName], agents: &[AgentKey]) -> Result<Shared> {
        self.take_scoped(None, skills, agents)
    }

    /// Takes skills from agents inside `project`. The library keeps them, and project-owned
    /// skills stay untouched. Edited copies go to the trash.
    ///
    /// # Errors
    /// As for [`App::give`].
    pub fn take_from_project(
        &self,
        project: &Path,
        skills: &[SkillName],
        agents: &[AgentKey],
    ) -> Result<Shared> {
        self.take_scoped(Some(project), skills, agents)
    }

    fn take_scoped(
        &self,
        project: Option<&Path>,
        skills: &[SkillName],
        agents: &[AgentKey],
    ) -> Result<Shared> {
        self.check_skills(skills)?;
        let survey = self.survey(project)?;
        let own = survey.folders().iter().filter(|folder| {
            folder
                .place
                .writers()
                .iter()
                .any(|agent| agents.contains(agent))
        });
        let paths = own
            .flat_map(|folder| {
                folder
                    .entries()
                    .map(|(path, _)| folder.place.dir.join(path))
            })
            .collect();
        self.take_at(&survey, skills, &paths)
    }

    /// Undoes [`App::give`] and [`App::give_to_project`].
    pub(crate) fn take_back(
        &self,
        given: &[(SkillName, PathBuf)],
        skills: &[SkillName],
    ) -> Result<Undo> {
        let paths: HashSet<PathBuf> = given.iter().map(|(_, path)| path.clone()).collect();
        let mut undo = Undo::new(Did::Taken);
        let mut done = BTreeSet::new();
        for survey in self.survey_everywhere()? {
            let matches = survey
                .folders()
                .iter()
                .any(|folder| paths.iter().any(|path| path.starts_with(&folder.place.dir)));
            if !matches {
                continue;
            }
            let shared = self.take_at(&survey, skills, &paths)?;
            done.extend(shared.skills);
            undo.missing.extend(missing(shared.failed));
        }
        undo.skills = done.into_iter().collect();
        Ok(undo)
    }

    /// Undoes [`App::take`].
    pub(crate) fn give_back(
        &self,
        withdrawn: &[Withdrawn],
        agents: &[AgentKey],
        skills: &[SkillName],
    ) -> Result<Undo> {
        let mut failed = Vec::new();
        let result = self.deployer().put_back(withdrawn, skills);
        let report = self.settle(result, &mut failed)?;
        let back: HashSet<&Path> = report
            .items
            .iter()
            .filter(|item| item.result.is_ok())
            .map(|item| item.path.as_path())
            .collect();
        let given: Vec<_> = withdrawn
            .iter()
            .filter(|one| back.contains(one.path()))
            .map(|one| (one.skill().clone(), one.path().to_path_buf()))
            .collect();
        failed.extend(failures(report));
        let mut undo = Undo::new(Did::Given);
        undo.skills = names(given.iter().map(|(skill, _)| skill));
        undo.missing = missing(failed);
        if !undo.skills.is_empty() {
            let deed = Deed {
                agents: agents.to_vec(),
                given,
                ..Deed::new(Did::Given, undo.skills.clone())
            };
            self.history().note(self.library(), deed);
        }
        Ok(undo)
    }

    fn take_at(
        &self,
        survey: &Survey,
        skills: &[SkillName],
        paths: &HashSet<PathBuf>,
    ) -> Result<Shared> {
        let mut plan = withdraw(survey, skills, true);
        plan.only(paths);
        let mut shared = Shared {
            kept: plan.skip_conflicts(),
            ..Shared::default()
        };
        let edited: Vec<PathBuf> = plan.edited().map(Path::to_path_buf).collect();
        let report = self.carry_out(plan, &mut shared.failed)?;
        let withdrawn = report.withdrawn();
        shared.edited = edited
            .into_iter()
            .filter(|path| withdrawn.iter().any(|one| one.path() == path))
            .collect();
        shared.note(Did::Taken, survey, Vec::new(), withdrawn, self);
        Ok(shared)
    }

    fn carry_out(&self, plan: Plan, failed: &mut Vec<(PathBuf, DeployError)>) -> Result<Report> {
        let mut report = self.settle(self.deployer().apply(plan), failed)?;
        let mut items = Vec::with_capacity(report.items.len());
        for item in report.items {
            match item.result {
                Ok(_) => items.push(item),
                Err(error) => failed.push((item.path, error)),
            }
        }
        report.items = items;
        Ok(report)
    }

    /// When only the records could not be saved, the work itself is done and can be undone.
    fn settle(
        &self,
        result: Result<Report, DeployError>,
        failed: &mut Vec<(PathBuf, DeployError)>,
    ) -> Result<Report> {
        match result {
            Err(DeployError::Save { source, report }) => {
                failed.push((self.library().device_dir(), source.into()));
                Ok(report)
            }
            result => Ok(result?),
        }
    }

    pub(crate) fn check_skills(&self, skills: &[SkillName]) -> Result<()> {
        let library = self.library().refresh()?;
        match skills.iter().find(|name| library.skill(name).is_none()) {
            Some(name) => Err(LibraryError::NoSkill(name.clone()).into()),
            None => Ok(()),
        }
    }
}

impl Shared {
    fn note(
        &mut self,
        did: Did,
        survey: &Survey,
        given: Vec<(SkillName, PathBuf)>,
        withdrawn: Vec<Withdrawn>,
        app: &App,
    ) {
        let given_paths = given.iter().map(|(_, path)| path.as_path());
        let paths: Vec<&Path> = given_paths
            .chain(withdrawn.iter().map(Withdrawn::path))
            .collect();
        let changed = survey
            .folders()
            .iter()
            .filter(|folder| paths.iter().any(|path| path.starts_with(&folder.place.dir)));
        let agents: BTreeSet<&AgentKey> = changed.flat_map(|folder| &folder.place.agents).collect();
        self.agents = agents.into_iter().cloned().collect();
        let given_skills = given.iter().map(|(skill, _)| skill);
        self.skills = names(given_skills.chain(withdrawn.iter().map(Withdrawn::skill)));
        if self.skills.is_empty() {
            return;
        }
        let deed = Deed {
            agents: self.agents.clone(),
            given,
            withdrawn,
            ..Deed::new(did, self.skills.clone())
        };
        self.action = Some(app.history().note(app.library(), deed));
    }
}

fn places(plan: &Plan) -> Vec<(SkillName, PathBuf)> {
    plan.steps()
        .iter()
        .map(|step| (step.skill.clone(), step.path.clone()))
        .collect()
}

fn names<'a>(skills: impl Iterator<Item = &'a SkillName>) -> Vec<SkillName> {
    let names: BTreeSet<&SkillName> = skills.collect();
    names.into_iter().cloned().collect()
}

fn failures(report: Report) -> impl Iterator<Item = (PathBuf, DeployError)> {
    let failed = |item: am_deploy::Item| Some((item.path, item.result.err()?));
    report.items.into_iter().filter_map(failed)
}

fn missing(failed: Vec<(PathBuf, DeployError)>) -> Vec<(PathBuf, crate::Error)> {
    let failed = failed.into_iter();
    failed.map(|(path, error)| (path, error.into())).collect()
}
