use std::collections::HashSet;
use std::path::{Path, PathBuf};

use am_agents::AgentKey;
use am_library::SkillName;
use am_storage::{Digest, Occupant};

use crate::{Folder, Record, State, Survey};

/// The requested state of each skill in each selected agent's primary folder.
#[derive(Debug)]
pub struct Request {
    /// Folder names in the library.
    pub skills: Vec<SkillName>,
    /// Agents to change.
    pub agents: Vec<AgentKey>,
    /// Whether to deploy or remove.
    pub want: Want,
    /// How to install a skill.
    pub how: How,
    /// Allow moving foreign items and edited copies to the trash.
    pub replace: bool,
    /// Allow removal from readers outside this request.
    pub shared: bool,
}

/// The desired state at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// Install or update the skill.
    Present,
    /// Take it away.
    Absent,
}

/// How the skill reaches the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// Prefer a symbolic link. A system that refuses links gets a copy.
    Link,
    /// Install a separate folder.
    Copy,
}

/// What a step will do, or what it actually did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// No change needed.
    Keep,
    /// Put the skill here, replacing any previous deployment.
    Install(How),
    /// Take the deployment away.
    Remove,
}

/// A preview with its original disk observations, produced by [`plan`] or [`withdraw`].
#[derive(Debug)]
pub struct Plan {
    pub(crate) skills: PathBuf,
    pub(crate) steps: Vec<Step>,
    pub(crate) conflicts: Vec<Conflict>,
}

impl Plan {
    fn new(survey: &Survey) -> Self {
        Self {
            skills: survey.skills.clone(),
            steps: Vec::new(),
            conflicts: Vec::new(),
        }
    }

    fn push(&mut self, step: Step, replace: bool) {
        if let Some(reason) = &step.protection
            && (!replace || *reason == Reason::Folder)
        {
            self.conflicts.push(Conflict {
                path: step.path.clone(),
                reason: reason.clone(),
            });
        }
        self.steps.push(step);
    }

    /// One step per distinct target, including unchanged items.
    #[must_use]
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// Lets the step at `path` run only while the files there have this digest. Use it when
    /// they were copied somewhere first, so that a later edit is not replaced unseen.
    pub fn expect(&mut self, path: &Path, digest: Digest) {
        if let Some(step) = self.steps.iter_mut().find(|step| step.path == path) {
            step.digest = Some(digest);
        }
    }

    /// Leaves out every path with a conflict, so that the rest can run, and returns those
    /// conflicts.
    pub fn skip_conflicts(&mut self) -> Vec<Conflict> {
        let conflicts = std::mem::take(&mut self.conflicts);
        self.steps
            .retain(|step| !conflicts.iter().any(|conflict| conflict.path == step.path));
        conflicts
    }

    /// Leaves out everything at other paths.
    pub fn only(&mut self, paths: &HashSet<PathBuf>) {
        self.steps.retain(|step| paths.contains(&step.path));
        self.conflicts
            .retain(|conflict| paths.contains(&conflict.path));
    }

    /// The copies with local edits, whether or not that is a conflict.
    pub fn edited(&self) -> impl Iterator<Item = &Path> {
        self.steps
            .iter()
            .filter(|step| step.protection == Some(Reason::Edited))
            .map(|step| step.path.as_path())
    }

    /// Any unresolved conflict blocks the entire batch.
    #[must_use]
    pub fn conflicts(&self) -> &[Conflict] {
        &self.conflicts
    }
}

/// A proposed change to one path.
#[derive(Debug)]
pub struct Step {
    /// The entry to change, which may have a different name from the skill.
    pub path: PathBuf,
    /// What would happen if all conflicts were resolved.
    pub action: Action,
    /// The library skill this step concerns.
    pub skill: SkillName,
    pub(crate) aliases: Vec<PathBuf>,
    pub(crate) occupant: Occupant,
    pub(crate) record: Option<Record>,
    pub(crate) digest: Option<Digest>,
    pub(crate) protection: Option<Reason>,
}

/// Permission needed before a batch can run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The affected entry.
    pub path: PathBuf,
    /// Which permission is missing.
    pub reason: Reason,
}

/// Why one path blocks the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// These requested agents read a folder whose contents are unknown.
    Unreadable(Vec<AgentKey>),
    /// An item the library did not deploy, including a dangling link.
    Foreign,
    /// Local edits to a recorded copy.
    Edited,
    /// This path holds a whole agent folder, which a skill cannot replace.
    Folder,
    /// These agents would also lose the skill.
    Shared(Vec<AgentKey>),
}

/// Previews a batch without reading the disk. Duplicate skills count once.
#[must_use]
pub fn plan(survey: &Survey, request: &Request) -> Plan {
    let mut result = Plan::new(survey);
    let install = (request.want == Want::Present).then_some(request.how);
    for failed in survey.unreadable() {
        let readers: Vec<_> = failed
            .agents
            .iter()
            .filter(|key| request.agents.contains(key))
            .cloned()
            .collect();
        if !readers.is_empty() {
            result.conflicts.push(Conflict {
                path: failed.dir.clone(),
                reason: Reason::Unreadable(readers),
            });
        }
    }
    let mut seen = HashSet::new();
    let skills: Vec<_> = request.skills.iter().filter(|s| seen.insert(*s)).collect();
    for folder in survey.folders() {
        if !folder
            .place
            .writers()
            .iter()
            .any(|key| request.agents.contains(key))
        {
            continue;
        }
        for skill in &skills {
            let step = survey.step(folder, skill.as_ref(), skill, install);
            if step.action == Action::Remove && !request.shared {
                let others: Vec<_> = folder
                    .place
                    .agents
                    .iter()
                    .filter(|key| !request.agents.contains(key))
                    .cloned()
                    .collect();
                if !others.is_empty() {
                    result.conflicts.push(Conflict {
                        path: step.path.clone(),
                        reason: Reason::Shared(others),
                    });
                }
            }
            result.push(step, request.replace);
        }
    }
    result
}

/// Plans removal of these library skills wherever the survey found them,
/// including additional folders and renamed links. Foreign items and unreadable
/// folders stay untouched, so tell the user about [`Survey::unreadable`]. Only edited copies need `replace`.
#[must_use]
pub fn withdraw(survey: &Survey, skills: &[SkillName], replace: bool) -> Plan {
    let mut result = Plan::new(survey);
    let selected: HashSet<_> = skills.iter().collect();
    let mut seen = HashSet::new();
    for folder in survey.folders() {
        for (relative, state) in folder.entries() {
            let Some(skill) = state.skill() else {
                continue;
            };
            if !selected.contains(skill) {
                continue;
            }
            let step = survey.step(folder, relative, skill, None);
            if seen.insert(step.path.clone()) {
                result.push(step, replace);
            }
        }
    }
    result
}

impl Survey {
    pub(crate) fn step(
        &self,
        folder: &Folder,
        relative: &Path,
        skill: &SkillName,
        install: Option<How>,
    ) -> Step {
        let path = folder.place.dir.join(relative);
        let entry = folder.entries.get(relative);
        let state = entry.and_then(|e| e.state.as_ref());
        let record = self.ledger.get(&path);
        let action = match (install, state) {
            (None, _) if entry.is_none() => Action::Keep,
            (None, _) => Action::Remove,
            (Some(How::Link), Some(State::Linked(name))) if name == skill => Action::Keep,
            (
                Some(how),
                Some(State::Copied {
                    skill: name,
                    edited: false,
                    outdated: false,
                }),
            ) if name == skill && (how == How::Copy || record.is_some_and(|r| r.fallback)) => {
                Action::Keep
            }
            (Some(how), _) => Action::Install(how),
        };
        let protection = if action != Action::Keep
            && (self
                .folders()
                .iter()
                .any(|f| f.place.dir.starts_with(&path))
                || self.unreadable().iter().any(|f| f.dir.starts_with(&path)))
        {
            Some(Reason::Folder)
        } else {
            match state {
                Some(State::Copied { edited: true, .. }) => Some(Reason::Edited),
                Some(State::Foreign { .. }) | None if entry.is_some() => Some(Reason::Foreign),
                _ => None,
            }
        };
        Step {
            path,
            action,
            skill: skill.clone(),
            aliases: folder
                .place
                .aliases
                .iter()
                .map(|alias| alias.join(relative.parent().unwrap_or(Path::new(""))))
                .collect(),
            occupant: entry.map_or(Occupant::Absent, |e| e.occupant.clone()),
            record: record.cloned(),
            digest: entry.and_then(|e| e.digest.clone()),
            protection,
        }
    }
}
