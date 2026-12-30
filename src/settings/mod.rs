//! The Settings screen: appearance, delivery mode, agents, projects, storage, and trash.

mod agents;
#[cfg(test)]
mod tests;
mod view;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use am_core::agents::{AgentKey, CustomAgent};
use am_core::storage::TrashId;
use am_core::{Appearance, Settings, SettingsOverview, TextSize};
use rune::TextEdit;

use crate::outcome::Outcome;
use crate::state::{Page, State};
use crate::status::several;

pub(crate) use view::view;

const CLEANUP_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Which tab is active in Settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SettingsTab {
    #[default]
    General,
    Agents,
    Trash,
}

/// What has been loaded from disk for Settings.
#[derive(Default)]
pub(crate) enum SettingsLoad {
    #[default]
    Loading,
    Ready(Box<SettingsOverview>),
    Failed(String),
}

/// What the Settings screen holds across frames and page switches.
#[derive(Default)]
pub(crate) struct SettingsScreen {
    pub(crate) load: SettingsLoad,
    pub(crate) tab: SettingsTab,
    pub(crate) busy: bool,
    pub(crate) agent_query: TextEdit,
    pub(crate) show_uninstalled: bool,
    pub(crate) editing_path: Option<(AgentKey, TextEdit)>,
    pub(crate) adding_custom: bool,
    pub(crate) custom_name: TextEdit,
    pub(crate) custom_dir: TextEdit,
    pub(crate) custom_project_dir: TextEdit,
    pub(crate) confirm_empty_trash: bool,
}

impl SettingsScreen {
    pub(crate) fn overview(&self) -> Option<&SettingsOverview> {
        match &self.load {
            SettingsLoad::Ready(overview) => Some(overview),
            SettingsLoad::Loading | SettingsLoad::Failed(_) => None,
        }
    }

    pub(crate) fn apply_loaded(&mut self, overview: SettingsOverview) {
        if let Some((key, _)) = &self.editing_path
            && !overview.agents.iter().any(|agent| agent.key == *key)
        {
            self.editing_path = None;
        }
        if overview.trash.is_empty() {
            self.confirm_empty_trash = false;
        }
        self.load = SettingsLoad::Ready(Box::new(overview));
    }

    /// Cancels any open inline editor or confirmation.
    pub(crate) fn step_back(&mut self) -> bool {
        if self.editing_path.take().is_some() {
            return true;
        }
        if self.adding_custom {
            self.adding_custom = false;
            return true;
        }
        if self.confirm_empty_trash {
            self.confirm_empty_trash = false;
            return true;
        }
        false
    }
}

impl State {
    /// Opens Settings and reads current settings, agents, and trash from disk.
    pub(crate) fn open_settings(&mut self) {
        self.page = Page::Settings;
        self.load_settings();
    }

    pub(crate) fn load_settings(&mut self) {
        if !self.is_connected() {
            return;
        }
        let job = |app: &am_core::App| app.settings_overview().map_err(|error| error.to_string());
        if let Err(error) = self.work(job, |state, result, _| match result {
            Ok(overview) => {
                state.appearance = overview.settings.appearance;
                state.text_size = overview.settings.text_size;
                state.settings.apply_loaded(overview);
            }
            Err(error) => state.settings.load = SettingsLoad::Failed(error),
        }) {
            self.settings.load = SettingsLoad::Failed(error.to_string());
        }
    }

    pub(crate) fn set_appearance(&mut self, appearance: Appearance) {
        self.appearance = appearance;
        if let SettingsLoad::Ready(overview) = &mut self.settings.load {
            overview.settings.appearance = appearance;
        }
        self.persist_settings(move |settings| settings.appearance = appearance, None);
    }

    pub(crate) fn set_text_size(&mut self, text_size: TextSize) {
        self.text_size = text_size;
        if let SettingsLoad::Ready(overview) = &mut self.settings.load {
            overview.settings.text_size = text_size;
        }
        self.persist_settings(move |settings| settings.text_size = text_size, None);
    }

    pub(crate) fn set_copy_mode(&mut self, copy: bool) {
        if let SettingsLoad::Ready(overview) = &mut self.settings.load {
            overview.settings.copy = copy;
        }
        let words = if copy {
            "New deployments will use copies"
        } else {
            "New deployments will use symbolic links"
        };
        self.persist_settings(move |settings| settings.copy = copy, Some(words.into()));
    }

    pub(crate) fn remove_tracked_project(&mut self, path: PathBuf) {
        if let SettingsLoad::Ready(overview) = &mut self.settings.load {
            overview.settings.projects.retain(|one| *one != path);
        }
        self.persist_settings(
            move |settings| settings.projects.retain(|one| *one != path),
            Some("Removed project from Agent Manager. Its files stay untouched.".into()),
        );
    }

    pub(crate) fn toggle_agent_managed(&mut self, key: AgentKey) {
        let mut now_disabled = false;
        if let SettingsLoad::Ready(overview) = &mut self.settings.load {
            if overview.settings.agents.disabled.contains(&key) {
                overview.settings.agents.disabled.remove(&key);
            } else {
                overview.settings.agents.disabled.insert(key.clone());
                now_disabled = true;
            }
            if let Some(agent) = overview.agents.iter_mut().find(|a| a.key == key) {
                agent.enabled = !now_disabled;
            }
        }
        self.persist_settings(
            move |settings| {
                if now_disabled {
                    settings.agents.disabled.insert(key);
                } else {
                    settings.agents.disabled.remove(&key);
                }
            },
            None,
        );
    }

    pub(crate) fn move_agent_in_order(&mut self, key: AgentKey, up: bool) {
        let Some(overview) = self.settings.overview() else {
            return;
        };
        let mut order: Vec<AgentKey> = overview
            .agents
            .iter()
            .filter(|agent| agent.installed)
            .map(|agent| agent.key.clone())
            .collect();
        let Some(at) = order.iter().position(|one| *one == key) else {
            return;
        };
        let target = if up {
            at.checked_sub(1)
        } else {
            (at + 1 < order.len()).then_some(at + 1)
        };
        let Some(target) = target else {
            return;
        };
        order.swap(at, target);
        if let SettingsLoad::Ready(overview) = &mut self.settings.load {
            overview.settings.agents.order = order.clone();
            if let (Some(a), Some(b)) = (
                overview
                    .agents
                    .iter()
                    .position(|agent| agent.key == order[at]),
                overview
                    .agents
                    .iter()
                    .position(|agent| agent.key == order[target]),
            ) {
                overview.agents.swap(a, b);
            }
        }
        self.persist_settings(move |settings| settings.agents.order = order, None);
    }

    pub(crate) fn start_editing_agent_path(&mut self, key: AgentKey) {
        let current = self
            .settings
            .overview()
            .and_then(|overview| overview.agents.iter().find(|a| a.key == key))
            .map(|agent| agent.skills_dir.display().to_string())
            .unwrap_or_default();
        self.settings.editing_path = Some((key, TextEdit::new(&current)));
    }

    pub(crate) fn save_agent_skills_dir(&mut self) {
        let Some((key, edit)) = self.settings.editing_path.clone() else {
            return;
        };
        let trimmed = edit.text.trim();
        if trimmed.is_empty() {
            return;
        }
        let path = PathBuf::from(trimmed);
        if !path.is_absolute() {
            self.outcome = Some(Outcome {
                text: "Enter an absolute folder path".into(),
                problems: vec![format!("{trimmed} is not an absolute path")],
                undo: None,
            });
            return;
        }
        self.settings.editing_path = None;
        if let SettingsLoad::Ready(overview) = &mut self.settings.load {
            overview
                .settings
                .agents
                .skills_dirs
                .insert(key.clone(), path.clone());
            if let Some(agent) = overview.agents.iter_mut().find(|a| a.key == key) {
                agent.skills_dir = path.clone();
            }
        }
        self.persist_settings(
            move |settings| {
                settings.agents.skills_dirs.insert(key, path);
            },
            Some("Saved agent skills folder".into()),
        );
    }

    pub(crate) fn reset_agent_skills_dir(&mut self, key: AgentKey) {
        self.settings.editing_path = None;
        if let SettingsLoad::Ready(overview) = &mut self.settings.load {
            overview.settings.agents.skills_dirs.remove(&key);
        }
        self.persist_settings(
            move |settings| {
                settings.agents.skills_dirs.remove(&key);
            },
            Some("Reset skills folder to default".into()),
        );
    }

    pub(crate) fn add_custom_agent(&mut self) {
        let name = self.settings.custom_name.text.trim().to_owned();
        let dir_str = self.settings.custom_dir.text.trim().to_owned();
        let project_str = self.settings.custom_project_dir.text.trim().to_owned();
        if name.is_empty() || dir_str.is_empty() {
            return;
        }
        let skills_dir = PathBuf::from(&dir_str);
        if !skills_dir.is_absolute() {
            self.outcome = Some(Outcome {
                text: "Custom agent needs an absolute skills folder".into(),
                problems: vec![format!("{dir_str} is not an absolute path")],
                undo: None,
            });
            return;
        }
        let existing: BTreeSet<String> = self
            .settings
            .overview()
            .map(|overview| {
                overview
                    .agents
                    .iter()
                    .map(|agent| agent.key.0.clone())
                    .collect()
            })
            .unwrap_or_default();
        let key = unique_agent_key(&name, &existing);
        let project_skills_dir = (!project_str.is_empty()).then_some(project_str);
        let custom = CustomAgent {
            key: key.clone(),
            name: name.clone(),
            skills_dir: skills_dir.clone(),
            project_skills_dir: project_skills_dir.clone(),
            icon: None,
        };
        self.settings.adding_custom = false;
        self.settings.custom_name = TextEdit::default();
        self.settings.custom_dir = TextEdit::default();
        self.settings.custom_project_dir = TextEdit::default();
        if let SettingsLoad::Ready(overview) = &mut self.settings.load {
            overview.settings.agents.custom.push(custom.clone());
            overview.agents.push(am_core::agents::Agent {
                key: key.clone(),
                name: name.clone(),
                category: am_core::agents::Category::Coding,
                installed: true,
                enabled: true,
                custom: true,
                icon: key,
                badge: None,
                skills_dir,
                project_skills_dir,
                also_reads: Vec::new(),
                nested: false,
                prompt: Err(am_core::agents::NoPrompt::Custom),
            });
        }
        self.persist_settings(
            move |settings| settings.agents.custom.push(custom),
            Some(format!("Added custom agent “{name}”")),
        );
    }

    pub(crate) fn remove_custom_agent(&mut self, key: AgentKey, name: String) {
        if let SettingsLoad::Ready(overview) = &mut self.settings.load {
            overview.settings.agents.custom.retain(|one| one.key != key);
            overview.settings.agents.disabled.remove(&key);
            overview.settings.agents.skills_dirs.remove(&key);
            overview.settings.agents.order.retain(|one| *one != key);
            overview.agents.retain(|agent| agent.key != key);
        }
        self.persist_settings(
            move |settings| {
                settings.agents.custom.retain(|one| one.key != key);
                settings.agents.disabled.remove(&key);
                settings.agents.skills_dirs.remove(&key);
                settings.agents.order.retain(|one| *one != key);
            },
            Some(format!("Removed custom agent “{name}”")),
        );
    }

    pub(crate) fn restore_trashed_item(&mut self, id: TrashId, label: String) {
        if self.settings.busy {
            return;
        }
        if !self.is_connected() {
            if let SettingsLoad::Ready(overview) = &mut self.settings.load {
                overview.trash.retain(|item| item.id != id);
            }
            self.outcome = Some(Outcome {
                text: format!("Restored {label}"),
                problems: Vec::new(),
                undo: None,
            });
            return;
        }
        self.settings.busy = true;
        self.forget_reads();
        let job = move |app: &am_core::App| {
            let result = app.restore_trash(&id);
            let settings_ov = app.settings_overview();
            let app_ov = app.overview();
            (result, settings_ov, app_ov)
        };
        if let Err(error) = self.work(job, move |state, (result, settings_ov, app_ov), _| {
            state.settings.busy = false;
            if let Ok(overview) = app_ov {
                state.show(overview);
            }
            if let Ok(overview) = settings_ov {
                state.settings.apply_loaded(overview);
            }
            state.outcome = Some(match result {
                Ok(_) => Outcome {
                    text: format!("Restored {label}"),
                    problems: Vec::new(),
                    undo: None,
                },
                Err(error) => Outcome::failed(&error),
            });
        }) {
            self.settings.busy = false;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    pub(crate) fn empty_trash(&mut self) {
        if self.settings.busy {
            return;
        }
        self.settings.confirm_empty_trash = false;
        if !self.is_connected() {
            let count = self
                .settings
                .overview()
                .map_or(0, |overview| overview.trash.len());
            if let SettingsLoad::Ready(overview) = &mut self.settings.load {
                overview.trash.clear();
            }
            self.outcome = Some(Outcome {
                text: format!("Deleted {} from trash", several(count, "item", "items")),
                problems: Vec::new(),
                undo: None,
            });
            return;
        }
        self.settings.busy = true;
        self.forget_reads();
        let job = |app: &am_core::App| {
            let result = app.empty_trash();
            let settings_ov = app.settings_overview();
            let app_ov = app.overview();
            (result, settings_ov, app_ov)
        };
        if let Err(error) = self.work(job, |state, (result, settings_ov, app_ov), _| {
            state.settings.busy = false;
            if let Ok(overview) = app_ov {
                state.show(overview);
            }
            if let Ok(overview) = settings_ov {
                state.settings.apply_loaded(overview);
            }
            state.outcome = Some(match result {
                Ok(count) => Outcome {
                    text: format!("Deleted {} from trash", several(count, "item", "items")),
                    problems: Vec::new(),
                    undo: None,
                },
                Err(error) => Outcome::failed(&error),
            });
        }) {
            self.settings.busy = false;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    pub(crate) fn clean_up_old_files(&mut self) {
        if self.settings.busy || !self.is_connected() {
            return;
        }
        self.settings.busy = true;
        let job = |app: &am_core::App| {
            let result = app.clean_up(CLEANUP_AGE);
            let settings_ov = app.settings_overview();
            (result, settings_ov)
        };
        if let Err(error) = self.work(job, |state, (result, settings_ov), _| {
            state.settings.busy = false;
            if let Ok(overview) = settings_ov {
                state.settings.apply_loaded(overview);
            }
            state.outcome = Some(match result {
                Ok(()) => Outcome {
                    text: "Cleaned up old trash and temporary files".into(),
                    problems: Vec::new(),
                    undo: None,
                },
                Err(error) => Outcome::failed(&error),
            });
        }) {
            self.settings.busy = false;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    fn persist_settings(
        &mut self,
        change: impl FnOnce(&mut Settings) + Send + 'static,
        said: Option<String>,
    ) {
        if !self.is_connected() {
            if let Some(text) = said {
                self.outcome = Some(Outcome {
                    text,
                    problems: Vec::new(),
                    undo: None,
                });
            }
            return;
        }
        self.forget_reads();
        let job = move |app: &am_core::App| {
            let result = app.edit_settings(change);
            let settings_ov = app.settings_overview();
            let app_ov = app.overview();
            (result, settings_ov, app_ov)
        };
        if let Err(error) = self.work(job, move |state, (result, settings_ov, app_ov), _| {
            if let Ok(overview) = app_ov {
                state.show(overview);
            }
            if let Ok(overview) = settings_ov {
                state.appearance = overview.settings.appearance;
                state.text_size = overview.settings.text_size;
                state.settings.apply_loaded(overview);
            }
            match result {
                Ok(()) => {
                    if let Some(text) = said {
                        state.outcome = Some(Outcome {
                            text,
                            problems: Vec::new(),
                            undo: None,
                        });
                    }
                }
                Err(error) => state.outcome = Some(Outcome::failed(&error)),
            }
        }) {
            self.outcome = Some(Outcome::failed(&error));
        }
    }
}

fn unique_agent_key(name: &str, existing: &BTreeSet<String>) -> AgentKey {
    let mut base = String::new();
    let mut last_sep = true;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            base.push(ch.to_ascii_lowercase());
            last_sep = false;
        } else if !last_sep {
            base.push('_');
            last_sep = true;
        }
    }
    let trimmed = base.trim_matches('_');
    let seed = if trimmed.is_empty() { "agent" } else { trimmed };
    if !existing.contains(seed) {
        return AgentKey(seed.to_owned());
    }
    for n in 2_u32.. {
        let candidate = format!("{seed}_{n}");
        if !existing.contains(&candidate) {
            return AgentKey(candidate);
        }
    }
    AgentKey(format!("{seed}_custom"))
}
