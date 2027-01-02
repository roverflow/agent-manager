use std::collections::BTreeMap;
use std::path::PathBuf;

use am_agents::{Agent, AgentKey, NoPrompt};
use am_deploy::{Report, State, Survey};
use am_library::{SkillName, Snapshot, Source};
use am_prompts::FileState;

use crate::adopt::Adopted;
use crate::app::App;
use crate::error::Result;
use crate::find::short;
use crate::project::UnreadableFolder;

/// Everything shown on one agent's screen: its global skills, unmanaged folders and prompt state.
#[derive(Debug, Clone)]
pub struct AgentDetail {
    /// Which agent.
    pub key: AgentKey,
    /// What people call it.
    pub name: String,
    /// The agent whose logo it shows.
    pub icon: AgentKey,
    /// Small harness mark drawn over the icon, if any.
    pub badge: Option<AgentKey>,
    /// The user's home folder, for shortening displayed paths.
    pub home: PathBuf,
    /// Primary global skills folder for this agent.
    pub skills_dir: PathBuf,
    /// Relative folder inside projects where this agent reads skills, if any.
    pub project_skills_dir: Option<String>,
    /// Additional global folders this agent reads skills from.
    pub also_reads: Vec<PathBuf>,
    /// Every skill this agent sees globally, sorted by name.
    pub skills: Vec<AgentSkill>,
    /// Global folders for this agent that could not be read.
    pub unreadable: Vec<UnreadableFolder>,
    /// Whether global prompt sync is enabled and the current state of its instruction file.
    pub prompt: AgentPromptSummary,
}

/// One skill seen by an agent in its global folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSkill {
    /// Folder name on disk.
    pub name: String,
    /// Matching skill in the central library, if one exists.
    pub library: Option<SkillName>,
    /// Description from the library or the skill's own manifest.
    pub about: String,
    /// Repository it came from when in the library, such as `"anthropics/skills"`.
    pub from: Option<String>,
    /// Full path to this entry on disk.
    pub path: PathBuf,
    /// How this agent holds the skill.
    pub state: AgentSkillState,
}

/// How an agent holds a global skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentSkillState {
    /// Symbolic link into the library in this agent's own folder.
    Linked,
    /// Recorded copy from the library in this agent's own folder.
    Copied {
        /// Edited locally since it was copied.
        edited: bool,
        /// Older than the current skill in the library.
        outdated: bool,
    },
    /// Symbolic link into the library whose skill was removed.
    Broken,
    /// Read through another agent's folder.
    Shared {
        /// Agents that own the shared folder.
        owners: Vec<AgentKey>,
    },
    /// Skill in this agent's own folder not managed by Agent Manager.
    Unmanaged {
        /// Whether importing it into the library is available now.
        importable: bool,
        /// Whether the skill sits inside a nested category folder.
        nested: bool,
    },
}

/// One agent's global prompt state for the Agent screen summary card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentPromptSummary {
    /// Whether prompt sync is turned on for this agent.
    pub enabled: bool,
    /// Its global instruction file state, or why it has none.
    pub file: Result<FileState, NoPrompt>,
}

impl App {
    /// Reads one agent's global skills, unreadable folders and prompt status from disk.
    ///
    /// # Errors
    /// When the agent is unknown, or when the library, settings, copy records or prompt
    /// state cannot be read.
    pub fn agent_detail(&self, key: &AgentKey) -> Result<AgentDetail> {
        let library = self.library().refresh()?;
        let all_agents = self.agents()?;
        let agent = all_agents
            .iter()
            .find(|one| one.key == *key)
            .cloned()
            .ok_or_else(|| am_prompts::Error::UnknownAgent(key.clone()))?;
        let active: Vec<Agent> = all_agents
            .into_iter()
            .filter(|one| one.installed && one.enabled)
            .collect();
        let survey = self.deployer().survey(&active, None)?;
        let skills = collect_agent_skills(&survey, key, &library);
        let unreadable = survey
            .unreadable()
            .iter()
            .filter(|one| one.agents.contains(key))
            .map(|one| UnreadableFolder {
                dir: one.dir.clone(),
                agents: one.agents.clone(),
                error: one.error.to_string(),
            })
            .collect();
        let prompt_state = self.prompts().state(std::slice::from_ref(&agent))?;
        let prompt = prompt_state.agents.into_iter().next().map_or(
            AgentPromptSummary {
                enabled: false,
                file: Err(NoPrompt::Undocumented),
            },
            |one| AgentPromptSummary {
                enabled: one.enabled,
                file: one.file,
            },
        );
        Ok(AgentDetail {
            key: agent.key,
            name: agent.name,
            icon: agent.icon,
            badge: agent.badge,
            home: self.home().to_path_buf(),
            skills_dir: agent.skills_dir,
            project_skills_dir: agent.project_skills_dir,
            also_reads: agent.also_reads,
            skills,
            unreadable,
            prompt,
        })
    }

    /// Imports specific unmanaged skill folders from global agent directories into the library.
    ///
    /// # Errors
    /// As for [`App::adopt`].
    pub fn adopt_from_agent(&self, entries: &[PathBuf]) -> Result<Adopted> {
        let survey = self.survey(None)?;
        self.adopt(&survey, entries)
    }

    /// Updates unedited outdated copies inside `key`'s writable global skill folders.
    ///
    /// # Errors
    /// When the agent is unknown, or when settings or copy records cannot be read or saved.
    pub fn refresh_agent_copies(&self, key: &AgentKey) -> Result<Report> {
        let agent = self
            .agents()?
            .into_iter()
            .find(|one| one.key == *key)
            .ok_or_else(|| am_prompts::Error::UnknownAgent(key.clone()))?;
        let survey = self.deployer().survey(&[agent], None)?;
        Ok(self.deployer().refresh_copies(&survey)?)
    }
}

fn collect_agent_skills(survey: &Survey, key: &AgentKey, library: &Snapshot) -> Vec<AgentSkill> {
    let mut grouped: BTreeMap<String, (bool, AgentSkill)> = BTreeMap::new();
    for folder in survey.folders() {
        if !folder.place.agents.contains(key) {
            continue;
        }
        let owns = folder.place.writers().contains(key);
        for (relative, state) in folder.entries() {
            let full = folder.place.dir.join(relative);
            let (name, skill_state, foreign_about) = match state {
                State::Linked(skill) => {
                    let s = if owns {
                        AgentSkillState::Linked
                    } else {
                        AgentSkillState::Shared {
                            owners: folder.place.writers().to_vec(),
                        }
                    };
                    (skill.as_str().to_owned(), s, None)
                }
                State::Copied {
                    skill,
                    edited,
                    outdated,
                } => {
                    let s = if owns {
                        AgentSkillState::Copied {
                            edited: *edited,
                            outdated: *outdated,
                        }
                    } else {
                        AgentSkillState::Shared {
                            owners: folder.place.writers().to_vec(),
                        }
                    };
                    (skill.as_str().to_owned(), s, None)
                }
                State::Broken(skill) => {
                    let s = if owns {
                        AgentSkillState::Broken
                    } else {
                        AgentSkillState::Shared {
                            owners: folder.place.writers().to_vec(),
                        }
                    };
                    (skill.as_str().to_owned(), s, None)
                }
                State::Foreign {
                    path: _,
                    manifest,
                    nested,
                } => {
                    if !owns {
                        continue;
                    }
                    let dir_name = relative
                        .file_name()
                        .unwrap_or(relative.as_os_str())
                        .to_string_lossy()
                        .into_owned();
                    let parsed = SkillName::new(&dir_name).ok();
                    let in_library = parsed
                        .as_ref()
                        .is_some_and(|name| library.skill(name).is_some());
                    let importable = parsed.is_some() && !in_library;
                    (
                        dir_name,
                        AgentSkillState::Unmanaged {
                            importable,
                            nested: *nested,
                        },
                        manifest.description.as_deref(),
                    )
                }
            };
            let lib = SkillName::new(&name)
                .ok()
                .and_then(|parsed| library.skill(&parsed));
            let git = lib.and_then(|one| match &one.record.source {
                Source::Git(source) => Some(source),
                Source::Local => None,
            });
            let about = lib
                .and_then(|one| one.content.as_ref())
                .map(|content| content.description.clone())
                .filter(|text| !text.is_empty())
                .or_else(|| foreign_about.map(str::to_owned))
                .unwrap_or_default();
            let entry = AgentSkill {
                name: lib.map_or(name.clone(), |one| one.name.as_str().to_owned()),
                library: lib.map(|one| one.name.clone()),
                about,
                from: git.map(|source| short(&source.url)),
                path: full,
                state: skill_state,
            };
            let folded = name.to_lowercase();
            match grouped.get(&folded) {
                Some((true, _)) if !owns => {}
                _ => {
                    grouped.insert(folded, (owns, entry));
                }
            }
        }
    }
    grouped.into_values().map(|(_, skill)| skill).collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use am_agents::Environment;
    use am_library::{NewSkill, Source};
    use tempfile::TempDir;

    use super::*;

    fn test_app() -> (TempDir, App) {
        let dir = TempDir::new().unwrap();
        let home = dir.path().join("home");
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::create_dir_all(home.join(".codex")).unwrap();
        let env = Environment {
            home,
            ..Environment::default()
        };
        let app = App::open(&dir.path().join("app"), env).unwrap();
        (dir, app)
    }

    fn add_skill(app: &App, dir: &Path, name: &str, description: &str) -> SkillName {
        let src = dir.join(format!("src-{name}"));
        fs::create_dir_all(&src).unwrap();
        fs::write(
            src.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {description}\n---\nBody.\n"),
        )
        .unwrap();
        let skill_name = SkillName::new(name).unwrap();
        let staged = app.library().stage(&src).unwrap();
        app.library()
            .add(vec![NewSkill {
                name: skill_name.clone(),
                source: Source::Local,
                staged,
            }])
            .unwrap();
        skill_name
    }

    #[test]
    fn agent_detail_reports_managed_unmanaged_and_adopts_selectively() {
        let (dir, app) = test_app();
        let claude = AgentKey("claude_code".into());
        let api = add_skill(&app, dir.path(), "api-design", "HTTP API conventions");
        app.give(std::slice::from_ref(&api), std::slice::from_ref(&claude))
            .unwrap();

        let foreign = app.home().join(".claude/skills/hand-written");
        fs::create_dir_all(&foreign).unwrap();
        fs::write(
            foreign.join("SKILL.md"),
            "---\nname: hand-written\ndescription: Custom local helper\n---\nHello.\n",
        )
        .unwrap();

        let detail = app.agent_detail(&claude).unwrap();
        assert_eq!(detail.name, "Claude Code");
        assert_eq!(detail.skills.len(), 2);
        let unmanaged = detail
            .skills
            .iter()
            .find(|s| s.name == "hand-written")
            .unwrap();
        assert!(matches!(
            unmanaged.state,
            AgentSkillState::Unmanaged {
                importable: true,
                nested: false
            }
        ));

        let adopted = app
            .adopt_from_agent(std::slice::from_ref(&unmanaged.path))
            .unwrap();
        assert_eq!(
            adopted.skills,
            vec![SkillName::new("hand-written").unwrap()]
        );

        let after = app.agent_detail(&claude).unwrap();
        let now_linked = after
            .skills
            .iter()
            .find(|s| s.name == "hand-written")
            .unwrap();
        assert_eq!(now_linked.state, AgentSkillState::Linked);
    }

    #[test]
    fn refresh_agent_copies_updates_only_requested_agent() {
        let (dir, app) = test_app();
        let claude = AgentKey("claude_code".into());
        let codex = AgentKey("codex".into());
        let api = add_skill(&app, dir.path(), "api-design", "V1");
        app.edit_settings(|settings| settings.copy = true).unwrap();
        app.give(std::slice::from_ref(&api), &[claude.clone(), codex.clone()])
            .unwrap();

        let v2 = dir.path().join("src-api-v2");
        fs::create_dir_all(&v2).unwrap();
        fs::write(
            v2.join("SKILL.md"),
            "---\nname: api-design\ndescription: V2\n---\nNew body.\n",
        )
        .unwrap();
        let staged = app.library().stage(&v2).unwrap();
        app.library()
            .replace(vec![NewSkill {
                name: api,
                source: Source::Local,
                staged,
            }])
            .unwrap();

        app.refresh_agent_copies(&claude).unwrap();

        let claude_detail = app.agent_detail(&claude).unwrap();
        assert!(matches!(
            claude_detail.skills[0].state,
            AgentSkillState::Copied {
                edited: false,
                outdated: false
            }
        ));
        let codex_detail = app.agent_detail(&codex).unwrap();
        assert!(matches!(
            codex_detail.skills[0].state,
            AgentSkillState::Copied {
                edited: false,
                outdated: true
            }
        ));
    }
}
