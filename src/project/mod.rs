//! The Project screen: skills deployed inside one repository and the layered instruction files
//! each agent reads there.

mod panels;
mod prompts;
mod skills;
#[cfg(test)]
mod tests;
mod view;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use am_core::agents::AgentKey;
use am_core::deploy::Report;
use am_core::library::SkillName;
use am_core::prompts::{Digest, Disk, Undo as PromptUndo};
use am_core::{Error, ProjectDetail, ProjectSkillState, Shared};
use rune::TextEdit;

use crate::outcome::{Outcome, UndoKind, named};
use crate::prompt::AgentTab;
use crate::state::{Page, State};
use crate::status::several;

pub(crate) use view::view;

/// Which tab is active on a Project screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ProjectTab {
    #[default]
    Skills,
    Instructions,
}

/// Which skills are listed on the Project Skills tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SkillFilter {
    #[default]
    All,
    Library,
    ProjectOnly,
    Outdated,
}

/// Which instruction layer is selected on the Instructions tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LayerChoice {
    Global,
    File(String),
}

/// What has been loaded from disk for the active project.
#[derive(Default)]
pub(crate) enum ProjectLoad {
    #[default]
    Loading,
    Ready(Box<ProjectDetail>),
    Failed(String),
}

/// In-progress edits to one project instruction file.
pub(crate) struct PromptDraft {
    pub(crate) agent: AgentKey,
    pub(crate) relative_path: String,
    pub(crate) edit: TextEdit,
    /// Content digest when editing started, or `None` when creating a new file.
    pub(crate) seen: Option<Digest>,
    /// Original text when editing started, for dirty checks and revert.
    pub(crate) original: String,
    pub(crate) preview: bool,
}

impl PromptDraft {
    pub(crate) fn dirty(&self) -> bool {
        self.edit.text != self.original
    }
}

/// What the Project screen holds across frames.
#[derive(Default)]
pub(crate) struct ProjectScreen {
    /// Which project path this screen state belongs to.
    pub(crate) path: Option<PathBuf>,
    pub(crate) load: ProjectLoad,
    pub(crate) tab: ProjectTab,
    pub(crate) query: TextEdit,
    pub(crate) filter: SkillFilter,
    /// Skill open in the right-hand inspector.
    pub(crate) open_skill: Option<String>,
    /// Whether the inline "Add from library" panel is open.
    pub(crate) adding: bool,
    pub(crate) add_query: TextEdit,
    pub(crate) add_picked: BTreeSet<SkillName>,
    pub(crate) add_agents: BTreeSet<AgentKey>,
    pub(crate) confirm_remove: bool,
    pub(crate) busy: bool,
    /// What was asked for while busy, to be done in that order.
    waiting: VecDeque<Later>,
    /// Selected agent on the Instructions tab.
    pub(crate) prompt_agent: Option<AgentKey>,
    /// Selected instruction layer for `prompt_agent`.
    pub(crate) prompt_layer: Option<LayerChoice>,
    /// Active editor draft for a project/local instruction file.
    pub(crate) prompt_draft: Option<PromptDraft>,
    pub(crate) saving_prompt: bool,
    /// Monotonic token to ignore stale project loads after switching projects.
    load_seq: u64,
    /// Monotonic token for undoing the last project instruction file edit.
    undo_seq: u64,
    last_undo: Option<(u64, PromptUndo)>,
}

type Later = Box<dyn FnOnce(&mut State)>;

impl ProjectScreen {
    pub(crate) fn detail(&self) -> Option<&ProjectDetail> {
        match &self.load {
            ProjectLoad::Ready(detail) => Some(detail),
            ProjectLoad::Loading | ProjectLoad::Failed(_) => None,
        }
    }

    /// Resets per-project transient UI when navigating to a different project.
    pub(crate) fn select_path(&mut self, path: PathBuf) {
        if self.path.as_ref() == Some(&path) {
            return;
        }
        self.path = Some(path);
        self.load = ProjectLoad::Loading;
        self.query = TextEdit::default();
        self.filter = SkillFilter::All;
        self.open_skill = None;
        self.adding = false;
        self.add_query = TextEdit::default();
        self.add_picked.clear();
        self.add_agents.clear();
        self.confirm_remove = false;
        self.prompt_agent = None;
        self.prompt_layer = None;
        self.prompt_draft = None;
    }

    /// Populates screen state from a loaded [`ProjectDetail`].
    pub(crate) fn apply_loaded(&mut self, detail: ProjectDetail) {
        self.path = Some(detail.path.clone());
        if let Some(open) = &self.open_skill
            && !detail.skills.iter().any(|skill| skill.name == *open)
        {
            self.open_skill = None;
        }
        let capable: BTreeSet<AgentKey> = detail
            .agents
            .iter()
            .filter(|agent| agent.skills_dir.is_some())
            .map(|agent| agent.key.clone())
            .collect();
        self.add_agents.retain(|key| capable.contains(key));
        if self.add_agents.is_empty() {
            self.add_agents = capable;
        }
        if self.filter == SkillFilter::Outdated && outdated_count(&detail) == 0 {
            self.filter = SkillFilter::All;
        }
        let agent_valid = self
            .prompt_agent
            .as_ref()
            .is_some_and(|key| detail.prompts.iter().any(|one| one.key == *key));
        if !agent_valid {
            self.prompt_agent = detail.prompts.first().map(|one| one.key.clone());
            self.prompt_layer = None;
            self.prompt_draft = None;
        }
        if self.prompt_layer.is_none()
            && let Some(agent_key) = self.prompt_agent.as_ref()
            && let Some(agent) = detail.prompts.iter().find(|one| one.key == *agent_key)
        {
            self.prompt_layer = default_layer(agent);
        }
        sync_draft_for_selection(
            self.prompt_agent.as_ref(),
            self.prompt_layer.as_ref(),
            &mut self.prompt_draft,
            &detail,
        );
        self.load = ProjectLoad::Ready(Box::new(detail));
    }

    /// Closes open panels or confirmations on `Escape`.
    pub(crate) fn step_back(&mut self) -> bool {
        if self.confirm_remove {
            self.confirm_remove = false;
            return true;
        }
        if self.adding {
            self.adding = false;
            self.add_picked.clear();
            self.add_query = TextEdit::default();
            return true;
        }
        if self.open_skill.take().is_some() {
            return true;
        }
        if let Some(draft) = &mut self.prompt_draft
            && draft.dirty()
        {
            draft.edit = TextEdit::new(&draft.original);
            return true;
        }
        false
    }

    fn refresh_draft(&mut self) {
        if let ProjectLoad::Ready(detail) = &self.load {
            sync_draft_for_selection(
                self.prompt_agent.as_ref(),
                self.prompt_layer.as_ref(),
                &mut self.prompt_draft,
                detail,
            );
        }
    }

    fn record_undo(&mut self, undo: PromptUndo) -> UndoKind {
        self.undo_seq += 1;
        let token = self.undo_seq;
        self.last_undo = Some((token, undo));
        UndoKind::ProjectPrompt(token)
    }
}

impl State {
    /// Navigates to one project and loads its skills and instruction files from disk.
    pub(crate) fn open_project(&mut self, path: PathBuf) {
        self.page = Page::Project(path.clone());
        self.project.select_path(path.clone());
        self.load_project(path);
    }

    /// Reads one project's skills and instruction layers away from the UI thread.
    pub(crate) fn load_project(&mut self, path: PathBuf) {
        if !self.is_connected() {
            return;
        }
        self.project.load_seq += 1;
        let seq = self.project.load_seq;
        let job =
            move |app: &am_core::App| app.project_detail(&path).map_err(|error| error.to_string());
        if let Err(error) = self.work(job, move |state, result, _| {
            if state.project.load_seq != seq {
                return;
            }
            match result {
                Ok(detail) => state.project.apply_loaded(detail),
                Err(error) => state.project.load = ProjectLoad::Failed(error),
            }
        }) {
            self.project.load = ProjectLoad::Failed(error.to_string());
        }
    }

    /// Opens the inline "Add from library" panel on the current project screen.
    pub(crate) fn open_project_add_panel(&mut self) {
        self.project.open_skill = None;
        self.project.adding = true;
        self.project.add_picked.clear();
        self.project.add_query = TextEdit::default();
        if self.project.add_agents.is_empty()
            && let Some(detail) = self.project.detail()
        {
            self.project.add_agents = detail
                .agents
                .iter()
                .filter(|agent| agent.skills_dir.is_some())
                .map(|agent| agent.key.clone())
                .collect();
        }
    }

    /// Toggles one agent's deployment of a library skill inside the current project.
    pub(crate) fn toggle_project_skill_agent(
        &mut self,
        skill: SkillName,
        agent: AgentKey,
        give: bool,
    ) {
        let Some(detail) = self.project.detail() else {
            return;
        };
        let path = detail.path.clone();
        let called = detail
            .agents
            .iter()
            .find(|one| one.key == agent)
            .map_or_else(|| agent.0.clone(), |one| one.name.clone());
        if !self.is_connected() {
            self.apply_offline_project_share(&skill, &agent, give);
            return;
        }
        self.run_project_share(path, vec![skill], vec![agent], called, give, true);
    }

    /// Takes a library skill away from every managed agent in the current project.
    pub(crate) fn take_project_skill_from_all(&mut self, skill: SkillName) {
        let Some(detail) = self.project.detail() else {
            return;
        };
        let path = detail.path.clone();
        let agents: Vec<AgentKey> = detail
            .skills
            .iter()
            .find(|one| one.library.as_ref() == Some(&skill))
            .map(|one| {
                one.states
                    .iter()
                    .filter(|(_, state)| state.is_managed())
                    .map(|(key, _)| key.clone())
                    .collect()
            })
            .unwrap_or_default();
        if agents.is_empty() {
            return;
        }
        if !self.is_connected() {
            for agent in &agents {
                self.apply_offline_project_share(&skill, agent, false);
            }
            self.outcome = Some(Outcome {
                text: format!("Removed {skill} from this project"),
                problems: Vec::new(),
                undo: None,
            });
            return;
        }
        let label = project_title(&path);
        self.run_project_share(path, vec![skill], agents, label, false, false);
    }

    /// Deploys the ticked skills from the "Add from library" panel to the chosen project agents.
    pub(crate) fn add_picked_skills_to_project(&mut self) {
        let Some(detail) = self.project.detail() else {
            return;
        };
        let path = detail.path.clone();
        let skills: Vec<SkillName> = self.project.add_picked.iter().cloned().collect();
        let agents: Vec<AgentKey> = self.project.add_agents.iter().cloned().collect();
        if skills.is_empty() || agents.is_empty() {
            return;
        }
        self.project.adding = false;
        self.project.add_picked.clear();
        self.project.add_query = TextEdit::default();
        if !self.is_connected() {
            for skill in &skills {
                for agent in &agents {
                    self.apply_offline_project_share(skill, agent, true);
                }
            }
            self.outcome = Some(Outcome {
                text: format!("Added {} to {}", named(&skills), project_title(&path)),
                problems: Vec::new(),
                undo: None,
            });
            return;
        }
        let label = project_title(&path);
        self.run_project_share(path, skills, agents, label, true, false);
    }

    /// Drops skills from the Skills page onto a project row in the sidebar.
    pub(crate) fn drop_skills_on_project(&mut self, skills: &[SkillName], project: PathBuf) {
        if skills.is_empty() {
            return;
        }
        let label = project_title(&project);
        let skills = skills.to_vec();
        if !self.is_connected() {
            self.outcome = Some(Outcome {
                text: format!("Added {} to {label}", named(&skills)),
                problems: Vec::new(),
                undo: None,
            });
            return;
        }
        self.forget_reads();
        let reload = project.clone();
        let job = move |app: &am_core::App| {
            let agents: Vec<AgentKey> = app
                .agents()?
                .into_iter()
                .filter(|a| a.installed && a.enabled && a.project_skills_dir.is_some())
                .map(|a| a.key)
                .collect();
            if agents.is_empty() {
                return Ok::<_, Error>((Shared::default(), None, None));
            }
            let shared = app.give_to_project(&project, &skills, &agents)?;
            let detail = app.project_detail(&project).ok();
            let overview = app.overview().ok();
            Ok((shared, detail, overview))
        };
        if let Err(error) = self.work(job, move |state, result, _| match result {
            Ok((shared, detail, overview)) => {
                if let Some(overview) = overview {
                    state.show(overview);
                }
                if let Some(detail) = detail
                    && state.project.path.as_ref() == Some(&reload)
                {
                    state.project.apply_loaded(detail);
                }
                state.outcome = Some(project_share_outcome(&label, true, Ok(shared)));
            }
            Err(error) => state.outcome = Some(Outcome::failed(&error)),
        }) {
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    /// Refreshes all unedited outdated copies inside the current project.
    pub(crate) fn refresh_current_project_copies(&mut self) {
        let Some(path) = self.project.detail().map(|detail| detail.path.clone()) else {
            return;
        };
        if self.project.busy {
            return;
        }
        if !self.is_connected() {
            if let ProjectLoad::Ready(detail) = &mut self.project.load {
                for skill in &mut detail.skills {
                    for state in skill.states.values_mut() {
                        if let ProjectSkillState::Copied {
                            edited: false,
                            outdated,
                            ..
                        } = state
                        {
                            *outdated = false;
                        }
                    }
                }
            }
            self.outcome = Some(Outcome {
                text: "Updated copies in this project".into(),
                problems: Vec::new(),
                undo: None,
            });
            return;
        }
        self.project.busy = true;
        self.forget_reads();
        let reload = path.clone();
        let job = move |app: &am_core::App| {
            let report = app.refresh_project_copies(&path);
            let detail = app.project_detail(&path);
            let overview = app.overview();
            (report, detail, overview)
        };
        if let Err(error) = self.work(job, move |state, (report, detail, overview), _| {
            state.project.busy = false;
            if let Ok(overview) = overview {
                state.show(overview);
            }
            if let Ok(detail) = detail
                && state.project.path.as_ref() == Some(&reload)
            {
                state.project.load_seq += 1;
                state.project.apply_loaded(detail);
            }
            state.outcome = Some(refresh_copies_outcome(report));
            state.next_project_share();
        }) {
            self.project.busy = false;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    /// Stops tracking the current project (never deletes files on disk).
    pub(crate) fn remove_current_project(&mut self) {
        let Some(path) = self.project.path.clone() else {
            return;
        };
        self.project.confirm_remove = false;
        self.remove_tracked_project(path);
        self.page = Page::Skills;
    }

    /// Selects an agent on the project Instructions tab.
    pub(crate) fn select_project_prompt_agent(&mut self, key: AgentKey) {
        if self.project.prompt_agent.as_ref() == Some(&key) {
            return;
        }
        self.project.prompt_agent = Some(key.clone());
        self.project.prompt_draft = None;
        let next = self
            .project
            .detail()
            .and_then(|detail| detail.prompts.iter().find(|one| one.key == key))
            .and_then(default_layer);
        self.project.prompt_layer = next;
        self.project.refresh_draft();
    }

    /// Selects one instruction layer (Global or a project/local file) for viewing/editing.
    pub(crate) fn select_project_prompt_layer(&mut self, choice: LayerChoice) {
        if self.project.prompt_layer.as_ref() == Some(&choice) {
            return;
        }
        self.project.prompt_layer = Some(choice);
        self.project.prompt_draft = None;
        self.project.refresh_draft();
    }

    /// Starts creating a missing project instruction file in the inline editor.
    pub(crate) fn start_creating_project_prompt(&mut self, agent: AgentKey, relative_path: String) {
        self.project.prompt_draft = Some(PromptDraft {
            agent,
            relative_path,
            edit: TextEdit::default(),
            seen: None,
            original: String::new(),
            preview: false,
        });
    }

    /// Discards unsaved edits and reloads the currently selected project instruction file.
    pub(crate) fn reload_project_prompt_draft(&mut self) {
        self.project.prompt_draft = None;
        self.project.refresh_draft();
    }

    /// Saves the active project instruction file (`force` accepts current disk digest on conflict).
    pub(crate) fn save_project_prompt(&mut self, force: bool) {
        if self.project.saving_prompt {
            return;
        }
        let Some(path) = self.project.detail().map(|detail| detail.path.clone()) else {
            return;
        };
        let Some(draft) = &self.project.prompt_draft else {
            return;
        };
        let agent = draft.agent.clone();
        let rel = draft.relative_path.clone();
        let text = draft.edit.text.clone();
        let current_disk_digest = self
            .project
            .detail()
            .and_then(|detail| detail.prompts.iter().find(|one| one.key == agent))
            .and_then(|one| {
                one.layers
                    .files
                    .iter()
                    .find(|file| file.relative_path == rel)
            })
            .and_then(|file| file.layer.disk.digest())
            .cloned();
        let seen = if force {
            current_disk_digest
        } else {
            draft.seen.clone()
        };
        if !self.is_connected() {
            self.apply_offline_project_prompt_save(&agent, &rel, &text);
            return;
        }
        self.project.saving_prompt = true;
        self.forget_reads();
        let reload = path.clone();
        let rel_label = rel.clone();
        let job = move |app: &am_core::App| {
            let result = app.save_project_prompt(&agent, &path, &rel, &text, seen.as_ref());
            let detail = app.project_detail(&path);
            (result, detail)
        };
        if let Err(error) = self.work(job, move |state, (result, detail), _| {
            state.project.saving_prompt = false;
            if let Ok(detail) = detail
                && state.project.path.as_ref() == Some(&reload)
            {
                state.project.load_seq += 1;
                if result.is_ok() {
                    state.project.prompt_draft = None;
                }
                state.project.apply_loaded(detail);
            }
            state.outcome = Some(match result {
                Ok(undo) => {
                    let kind = state.project.record_undo(undo);
                    Outcome {
                        text: format!("Saved {rel_label}"),
                        problems: Vec::new(),
                        undo: Some(kind),
                    }
                }
                Err(error) => Outcome::failed(&error),
            });
        }) {
            self.project.saving_prompt = false;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    /// Undoes the last project instruction file edit.
    pub(crate) fn undo_project_prompt(&mut self, token: u64) {
        let Some((stored, undo)) = self.project.last_undo.take() else {
            return;
        };
        if stored != token {
            self.project.last_undo = Some((stored, undo));
            return;
        }
        if !self.is_connected() {
            return;
        }
        let reload = self.project.path.clone();
        self.forget_reads();
        let job = move |app: &am_core::App| {
            let result = app.undo_prompt(undo);
            let detail = reload.as_deref().and_then(|p| app.project_detail(p).ok());
            (result, detail)
        };
        if let Err(error) = self.work(job, |state, (result, detail), _| {
            if let Some(detail) = detail
                && state.project.path.as_ref() == Some(&detail.path)
            {
                if result.is_ok() {
                    state.project.prompt_draft = None;
                }
                state.project.apply_loaded(detail);
            }
            state.outcome = Some(match result {
                Ok(()) => Outcome {
                    text: "Undone".into(),
                    problems: Vec::new(),
                    undo: None,
                },
                Err(error) => Outcome::failed(&error),
            });
        }) {
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    /// Jumps from a project's global instruction layer directly into Global prompt for `agent`.
    pub(crate) fn open_global_prompt_for_agent(&mut self, agent: AgentKey) {
        self.open_prompt();
        self.inspect_prompt_agent(agent, AgentTab::Preview);
    }

    fn next_project_share(&mut self) {
        if let Some(next) = self.project.waiting.pop_front() {
            next(self);
        }
    }

    fn run_project_share(
        &mut self,
        project: PathBuf,
        skills: Vec<SkillName>,
        agents: Vec<AgentKey>,
        target_label: String,
        give: bool,
        quiet: bool,
    ) {
        if self.project.busy {
            self.project.waiting.push_back(Box::new(move |state| {
                state.run_project_share(project, skills, agents, target_label, give, quiet);
            }));
            return;
        }
        self.project.busy = true;
        self.forget_reads();
        let reload = project.clone();
        let job = move |app: &am_core::App| {
            let shared = if give {
                app.give_to_project(&project, &skills, &agents)
            } else {
                app.take_from_project(&project, &skills, &agents)
            };
            let detail = app.project_detail(&project);
            let overview = app.overview();
            (shared, detail, overview)
        };
        if let Err(error) = self.work(job, move |state, (shared, detail, overview), _| {
            state.project.busy = false;
            if let Ok(overview) = overview {
                state.show(overview);
            }
            if let Ok(detail) = detail
                && state.project.path.as_ref() == Some(&reload)
            {
                state.project.load_seq += 1;
                state.project.apply_loaded(detail);
            }
            let outcome = project_share_outcome(&target_label, give, shared);
            if !quiet || !outcome.problems.is_empty() || outcome.undo.is_some() {
                state.outcome = Some(outcome);
            }
            state.next_project_share();
        }) {
            self.project.busy = false;
            self.project.waiting.clear();
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    fn apply_offline_project_share(&mut self, skill: &SkillName, agent: &AgentKey, give: bool) {
        let meta = self.skill(skill).cloned();
        let ProjectLoad::Ready(detail) = &mut self.project.load else {
            return;
        };
        let skills_dir = detail
            .agents
            .iter()
            .find(|one| one.key == *agent)
            .and_then(|one| one.skills_dir.clone())
            .unwrap_or_else(|| format!(".{}/skills", agent.0));
        let deployed = detail.path.join(skills_dir).join(skill.as_str());
        if give {
            if let Some(existing) = detail
                .skills
                .iter_mut()
                .find(|one| one.name == skill.as_str())
            {
                existing
                    .states
                    .entry(agent.clone())
                    .or_insert(ProjectSkillState::Linked { path: deployed });
            } else {
                let mut states = BTreeMap::new();
                states.insert(agent.clone(), ProjectSkillState::Linked { path: deployed });
                detail.skills.push(am_core::ProjectSkill {
                    name: skill.as_str().to_owned(),
                    library: Some(skill.clone()),
                    about: meta.as_ref().map_or_else(String::new, |m| m.about.clone()),
                    from: meta.as_ref().and_then(|m| m.from.clone()),
                    tags: meta.map_or_else(Vec::new, |m| m.tags),
                    states,
                });
                detail.skills.sort_by(|a, b| a.name.cmp(&b.name));
            }
        } else {
            if let Some(existing) = detail
                .skills
                .iter_mut()
                .find(|one| one.name == skill.as_str())
                && existing
                    .states
                    .get(agent)
                    .is_some_and(ProjectSkillState::is_managed)
            {
                existing.states.remove(agent);
            }
            detail.skills.retain(|one| !one.states.is_empty());
            if let Some(open) = &self.project.open_skill
                && !detail.skills.iter().any(|one| one.name == *open)
            {
                self.project.open_skill = None;
            }
        }
    }

    fn apply_offline_project_prompt_save(&mut self, agent: &AgentKey, rel: &str, text: &str) {
        if let ProjectLoad::Ready(detail) = &mut self.project.load
            && let Some(one) = detail.prompts.iter_mut().find(|p| p.key == *agent)
            && let Some(file) = one.layers.files.iter_mut().find(|f| f.relative_path == rel)
        {
            let content = if text.ends_with('\n') || text.is_empty() {
                text.to_owned()
            } else {
                format!("{text}\n")
            };
            let digest = Digest::of(content.as_bytes());
            file.layer.disk = Disk::Text {
                digest: digest.clone(),
                text: content,
            };
            file.reading = am_core::agents::Reading::Read;
            if let Some(draft) = &mut self.project.prompt_draft {
                draft.original = draft.edit.text.clone();
                draft.seen = Some(digest);
            }
        }
        self.outcome = Some(Outcome {
            text: format!("Saved {rel}"),
            problems: Vec::new(),
            undo: None,
        });
    }
}

pub(crate) fn project_title(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub(crate) fn outdated_count(detail: &ProjectDetail) -> usize {
    let skills = detail.skills.iter();
    skills.filter(|skill| skills::is_outdated(skill)).count()
}

/// The copies that an update replaces. Ones with edits in them are left alone.
pub(crate) fn updatable_count(detail: &ProjectDetail) -> usize {
    let states = detail.skills.iter().flat_map(|skill| skill.states.values());
    let updatable = |state: &&ProjectSkillState| {
        matches!(
            state,
            ProjectSkillState::Copied {
                outdated: true,
                edited: false,
                ..
            }
        )
    };
    states.filter(updatable).count()
}

pub(crate) fn active_prompt_files_count(detail: &ProjectDetail) -> usize {
    let mut paths = BTreeSet::new();
    for agent in &detail.prompts {
        for file in &agent.layers.files {
            if file.reading == am_core::agents::Reading::Read {
                paths.insert(file.relative_path.as_str());
            }
        }
    }
    paths.len()
}

fn sync_draft_for_selection(
    agent_key: Option<&AgentKey>,
    layer: Option<&LayerChoice>,
    prompt_draft: &mut Option<PromptDraft>,
    detail: &ProjectDetail,
) {
    let (Some(agent_key), Some(LayerChoice::File(rel))) = (agent_key, layer) else {
        *prompt_draft = None;
        return;
    };
    let Some(file) = detail
        .prompts
        .iter()
        .find(|one| one.key == *agent_key)
        .and_then(|agent| {
            agent
                .layers
                .files
                .iter()
                .find(|one| one.relative_path == *rel)
        })
    else {
        *prompt_draft = None;
        return;
    };
    if let Some(draft) = prompt_draft
        && draft.agent == *agent_key
        && draft.relative_path == *rel
    {
        if !draft.dirty()
            && let Disk::Text { text, digest } = &file.layer.disk
        {
            let normalized = editable_text(text);
            draft.edit = TextEdit::new(&normalized);
            draft.original = normalized;
            draft.seen = Some(digest.clone());
        }
        return;
    }
    *prompt_draft = match &file.layer.disk {
        Disk::Text { text, digest } => {
            let normalized = editable_text(text);
            Some(PromptDraft {
                agent: agent_key.clone(),
                relative_path: rel.clone(),
                edit: TextEdit::new(&normalized),
                seen: Some(digest.clone()),
                original: normalized,
                preview: false,
            })
        }
        Disk::Missing | Disk::NotText { .. } | Disk::Unreadable(_) => None,
    };
}

fn default_layer(agent: &am_core::ProjectAgentPrompts) -> Option<LayerChoice> {
    if let Some(first_read) = agent
        .layers
        .files
        .iter()
        .find(|file| file.reading == am_core::agents::Reading::Read)
    {
        return Some(LayerChoice::File(first_read.relative_path.clone()));
    }
    if let Some(first_file) = agent.layers.files.first() {
        return Some(LayerChoice::File(first_file.relative_path.clone()));
    }
    agent.layers.global.as_ref().map(|_| LayerChoice::Global)
}

pub(crate) fn editable_text(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn project_share_outcome(target: &str, give: bool, shared: Result<Shared, Error>) -> Outcome {
    let shared = match shared {
        Ok(shared) => shared,
        Err(error) => return Outcome::failed(&error),
    };
    let mut problems: Vec<String> = shared
        .kept
        .iter()
        .map(|conflict| {
            format!(
                "{} was already there and stays as it is",
                conflict.path.display()
            )
        })
        .collect();
    problems.extend(shared.edited.iter().map(|path| {
        format!(
            "{} had changes made by hand. Undo brings them back.",
            path.display()
        )
    }));
    problems.extend(
        shared
            .failed
            .iter()
            .map(|(path, error)| format!("{}: {error}", path.display())),
    );
    let text = match (shared.skills.is_empty(), give) {
        (true, _) => "Nothing changed".into(),
        (_, true) => format!("Added {} to {target}", named(&shared.skills)),
        (_, false) => format!("Removed {} from {target}", named(&shared.skills)),
    };
    Outcome {
        text,
        problems,
        undo: shared.action.map(UndoKind::Skill),
    }
}

fn refresh_copies_outcome(report: Result<Report, Error>) -> Outcome {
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
