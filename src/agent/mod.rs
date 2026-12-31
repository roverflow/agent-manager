//! The lightweight Agent screen: one agent's global skills, unmanaged imports, folder
//! errors, and global prompt summary.

mod panel;
#[cfg(test)]
mod tests;
mod view;

use std::collections::BTreeSet;
use std::path::PathBuf;

use am_core::agents::AgentKey;
use am_core::deploy::Report;
use am_core::library::SkillName;
use am_core::{AgentDetail, AgentSkill, AgentSkillState, Error};
use rune::TextEdit;

use crate::outcome::{Outcome, named};
use crate::prompt::AgentTab;
use crate::settings::SettingsTab;
use crate::state::{Page, State};
use crate::status::several;

pub(crate) use view::view;

/// Which skills are shown in the agent's skill list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum AgentFilter {
    #[default]
    All,
    Own,
    Shared,
    Outdated,
}

/// What has been loaded from disk for the active agent.
#[derive(Default)]
pub(crate) enum AgentLoad {
    #[default]
    Loading,
    Ready(Box<AgentDetail>),
    Failed(String),
}

/// What the Agent screen holds across frames.
#[derive(Default)]
pub(crate) struct AgentScreen {
    pub(crate) key: Option<AgentKey>,
    pub(crate) load: AgentLoad,
    pub(crate) query: TextEdit,
    pub(crate) filter: AgentFilter,
    pub(crate) adding: bool,
    pub(crate) add_query: TextEdit,
    pub(crate) add_picked: BTreeSet<SkillName>,
    pub(crate) busy: bool,
    load_seq: u64,
}

impl AgentScreen {
    pub(crate) fn detail(&self) -> Option<&AgentDetail> {
        match &self.load {
            AgentLoad::Ready(detail) => Some(detail),
            AgentLoad::Loading | AgentLoad::Failed(_) => None,
        }
    }

    pub(crate) fn select_key(&mut self, key: AgentKey) {
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.key = Some(key);
        self.load = AgentLoad::Loading;
        self.query = TextEdit::default();
        self.filter = AgentFilter::All;
        self.adding = false;
        self.add_query = TextEdit::default();
        self.add_picked.clear();
    }

    pub(crate) fn apply_loaded(&mut self, detail: AgentDetail) {
        self.key = Some(detail.key.clone());
        if self.filter == AgentFilter::Shared && shared_count(&detail) == 0 {
            self.filter = AgentFilter::All;
        }
        if self.filter == AgentFilter::Outdated && outdated_count(&detail) == 0 {
            self.filter = AgentFilter::All;
        }
        self.load = AgentLoad::Ready(Box::new(detail));
    }

    /// Closes the inline Add-from-library panel on `Escape`.
    pub(crate) fn step_back(&mut self) -> bool {
        if self.adding {
            self.adding = false;
            self.add_picked.clear();
            self.add_query = TextEdit::default();
            return true;
        }
        false
    }
}

impl State {
    /// Navigates to one agent screen and loads its global state from disk.
    pub(crate) fn open_agent(&mut self, key: AgentKey) {
        self.page = Page::Agent(key.clone());
        self.agent.select_key(key.clone());
        self.load_agent(key);
    }

    /// Reads one agent's global skills, folders and prompt status away from the UI thread.
    pub(crate) fn load_agent(&mut self, key: AgentKey) {
        if !self.is_connected() {
            return;
        }
        self.agent.load_seq += 1;
        let seq = self.agent.load_seq;
        let job = move |app: &am_core::App| app.agent_detail(&key).map_err(|e| e.to_string());
        if let Err(error) = self.work(job, move |state, result, _| {
            if state.agent.load_seq != seq {
                return;
            }
            match result {
                Ok(detail) => state.agent.apply_loaded(detail),
                Err(error) => state.agent.load = AgentLoad::Failed(error),
            }
        }) {
            self.agent.load = AgentLoad::Failed(error.to_string());
        }
    }

    /// Imports specific unmanaged skill folders from the current agent into the library.
    pub(crate) fn import_agent_skills(&mut self, entries: Vec<PathBuf>) {
        let Some(key) = self.agent.detail().map(|detail| detail.key.clone()) else {
            return;
        };
        if entries.is_empty() || self.agent.busy {
            return;
        }
        if !self.is_connected() {
            if let AgentLoad::Ready(detail) = &mut self.agent.load {
                for skill in &mut detail.skills {
                    if entries.contains(&skill.path) {
                        skill.library = SkillName::new(&skill.name).ok();
                        skill.state = AgentSkillState::Linked;
                    }
                }
            }
            self.outcome = Some(Outcome {
                text: format!("Imported {}", several(entries.len(), "skill", "skills")),
                problems: Vec::new(),
                undo: None,
            });
            return;
        }
        self.agent.busy = true;
        self.forget_reads();
        let reload = key.clone();
        let job = move |app: &am_core::App| {
            let adopted = app.adopt_from_agent(&entries);
            let detail = app.agent_detail(&key);
            let overview = app.overview();
            (adopted, detail, overview)
        };
        if let Err(error) = self.work(job, move |state, (adopted, detail, overview), _| {
            state.agent.busy = false;
            if let Ok(overview) = overview {
                state.show(overview);
            }
            if let Ok(detail) = detail
                && state.agent.key.as_ref() == Some(&reload)
            {
                state.agent.load_seq += 1;
                state.agent.apply_loaded(detail);
            }
            state.outcome = Some(Outcome::imported(adopted));
        }) {
            self.agent.busy = false;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    /// Takes one library skill away from the current agent globally.
    pub(crate) fn take_skill_from_current_agent(&mut self, skill: SkillName) {
        let Some((key, called)) = self
            .agent
            .detail()
            .map(|detail| (detail.key.clone(), detail.name.clone()))
        else {
            return;
        };
        if self.agent.busy {
            return;
        }
        if !self.is_connected() {
            if let AgentLoad::Ready(detail) = &mut self.agent.load {
                detail
                    .skills
                    .retain(|one| one.library.as_ref() != Some(&skill));
            }
            self.outcome = Some(Outcome {
                text: format!("Took {skill} from {called}"),
                problems: Vec::new(),
                undo: None,
            });
            return;
        }
        self.agent.busy = true;
        self.forget_reads();
        let reload = key.clone();
        let job = move |app: &am_core::App| {
            let shared = app.take(&[skill], std::slice::from_ref(&key));
            let detail = app.agent_detail(&key);
            let overview = app.overview();
            (shared, detail, overview)
        };
        if let Err(error) = self.work(job, move |state, (shared, detail, overview), _| {
            state.agent.busy = false;
            if let Ok(overview) = overview {
                state.show(overview);
            }
            if let Ok(detail) = detail
                && state.agent.key.as_ref() == Some(&reload)
            {
                state.agent.load_seq += 1;
                state.agent.apply_loaded(detail);
            }
            if let Some(outcome) = Outcome::shared(&reload, &called, false, false, shared) {
                state.outcome = Some(outcome);
            }
        }) {
            self.agent.busy = false;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    /// Gives the ticked library skills from the inline picker to the current agent.
    pub(crate) fn add_picked_skills_to_agent(&mut self) {
        let Some((key, called)) = self
            .agent
            .detail()
            .map(|detail| (detail.key.clone(), detail.name.clone()))
        else {
            return;
        };
        let skills: Vec<SkillName> = self.agent.add_picked.iter().cloned().collect();
        if skills.is_empty() || self.agent.busy {
            return;
        }
        self.agent.adding = false;
        self.agent.add_picked.clear();
        self.agent.add_query = TextEdit::default();
        if !self.is_connected() {
            let metas: Vec<_> = skills
                .iter()
                .map(|name| (name.clone(), self.skill(name).cloned()))
                .collect();
            if let AgentLoad::Ready(detail) = &mut self.agent.load {
                for (name, meta) in metas {
                    if detail.skills.iter().any(|one| one.name == name.as_str()) {
                        continue;
                    }
                    let path = detail.skills_dir.join(name.as_str());
                    detail.skills.push(AgentSkill {
                        name: name.as_str().to_owned(),
                        library: Some(name),
                        about: meta.as_ref().map_or_else(String::new, |m| m.about.clone()),
                        from: meta.and_then(|m| m.from),
                        path,
                        state: AgentSkillState::Linked,
                    });
                }
                detail.skills.sort_by(|a, b| a.name.cmp(&b.name));
            }
            self.outcome = Some(Outcome {
                text: format!("Gave {} to {called}", named(&skills)),
                problems: Vec::new(),
                undo: None,
            });
            return;
        }
        self.agent.busy = true;
        self.forget_reads();
        let reload = key.clone();
        let job = move |app: &am_core::App| {
            let shared = app.give(&skills, std::slice::from_ref(&key));
            let detail = app.agent_detail(&key);
            let overview = app.overview();
            (shared, detail, overview)
        };
        if let Err(error) = self.work(job, move |state, (shared, detail, overview), _| {
            state.agent.busy = false;
            if let Ok(overview) = overview {
                state.show(overview);
            }
            if let Ok(detail) = detail
                && state.agent.key.as_ref() == Some(&reload)
            {
                state.agent.load_seq += 1;
                state.agent.apply_loaded(detail);
            }
            if let Some(outcome) = Outcome::shared(&reload, &called, true, false, shared) {
                state.outcome = Some(outcome);
            }
        }) {
            self.agent.busy = false;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    /// Updates unedited outdated copies in the current agent's global folder.
    pub(crate) fn refresh_current_agent_copies(&mut self) {
        let Some(key) = self.agent.detail().map(|detail| detail.key.clone()) else {
            return;
        };
        if self.agent.busy {
            return;
        }
        if !self.is_connected() {
            if let AgentLoad::Ready(detail) = &mut self.agent.load {
                for skill in &mut detail.skills {
                    if let AgentSkillState::Copied {
                        edited: false,
                        outdated,
                    } = &mut skill.state
                    {
                        *outdated = false;
                    }
                }
            }
            self.outcome = Some(Outcome {
                text: "Updated copies for this agent".into(),
                problems: Vec::new(),
                undo: None,
            });
            return;
        }
        self.agent.busy = true;
        self.forget_reads();
        let reload = key.clone();
        let job = move |app: &am_core::App| {
            let report = app.refresh_agent_copies(&key);
            let detail = app.agent_detail(&key);
            let overview = app.overview();
            (report, detail, overview)
        };
        if let Err(error) = self.work(job, move |state, (report, detail, overview), _| {
            state.agent.busy = false;
            if let Ok(overview) = overview {
                state.show(overview);
            }
            if let Ok(detail) = detail
                && state.agent.key.as_ref() == Some(&reload)
            {
                state.agent.load_seq += 1;
                state.agent.apply_loaded(detail);
            }
            state.outcome = Some(refresh_outcome(report));
        }) {
            self.agent.busy = false;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    /// Opens Settings directly on the Agents tab.
    pub(crate) fn open_agents_settings(&mut self) {
        self.settings.tab = SettingsTab::Agents;
        self.open_settings();
    }

    /// Opens Global prompt inspecting this agent's instruction file.
    pub(crate) fn open_agent_prompt(&mut self, key: AgentKey) {
        self.open_prompt();
        self.inspect_prompt_agent(key, AgentTab::Changes);
    }
}

pub(super) fn importable_skills(detail: &AgentDetail) -> Vec<&AgentSkill> {
    detail
        .skills
        .iter()
        .filter(|skill| {
            matches!(
                skill.state,
                AgentSkillState::Unmanaged {
                    importable: true,
                    ..
                }
            )
        })
        .collect()
}

pub(super) fn managed_skills(detail: &AgentDetail) -> Vec<&AgentSkill> {
    detail
        .skills
        .iter()
        .filter(|skill| {
            !matches!(
                skill.state,
                AgentSkillState::Unmanaged {
                    importable: true,
                    ..
                }
            )
        })
        .collect()
}

pub(super) fn shared_count(detail: &AgentDetail) -> usize {
    detail
        .skills
        .iter()
        .filter(|skill| matches!(skill.state, AgentSkillState::Shared { .. }))
        .count()
}

pub(super) fn outdated_count(detail: &AgentDetail) -> usize {
    detail
        .skills
        .iter()
        .filter(|skill| matches!(skill.state, AgentSkillState::Copied { outdated: true, .. }))
        .count()
}

/// The copies that an update replaces. Ones with edits in them are left alone.
pub(super) fn updatable_count(detail: &AgentDetail) -> usize {
    let states = detail.skills.iter().map(|skill| &skill.state);
    let updatable = |state: &&AgentSkillState| {
        matches!(
            state,
            AgentSkillState::Copied {
                outdated: true,
                edited: false,
                ..
            }
        )
    };
    states.filter(updatable).count()
}

fn refresh_outcome(report: Result<Report, Error>) -> Outcome {
    let report = match report {
        Ok(report) => report,
        Err(error) => return Outcome::failed(&error),
    };
    let mut updated = 0usize;
    let mut problems = Vec::new();
    for item in report.items {
        match item.result {
            Ok(am_core::deploy::Action::Install(_)) => updated += 1,
            Ok(_) => {}
            Err(error) => problems.push(format!("{}: {error}", item.path.display())),
        }
    }
    let text = if updated == 0 && !problems.is_empty() {
        "Nothing was updated".into()
    } else if updated == 0 {
        "All copies are already up to date".into()
    } else {
        format!("Updated {}", several(updated, "copy", "copies"))
    };
    Outcome {
        text,
        problems,
        undo: None,
    }
}
