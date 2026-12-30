use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use am_agents::{Agent, AgentKey};
use am_deploy::{Report, State, Survey};
use am_library::{SkillName, Snapshot, Source};
use am_prompts::{AgentLayers, Digest, Undo as PromptUndo};

use crate::app::App;
use crate::error::Result;
use crate::find::short;

/// Everything shown on one project's screen: its skills, folders and instruction layers.
#[derive(Debug, Clone)]
pub struct ProjectDetail {
    /// The project's folder on disk.
    pub path: PathBuf,
    /// The user's home folder, for shortening displayed paths.
    pub home: PathBuf,
    /// Whether the project folder exists and can be opened.
    pub exists: bool,
    /// Active agents on this machine, in the user's order.
    pub agents: Vec<ProjectAgent>,
    /// Every skill found in this project's agent folders, sorted by name.
    pub skills: Vec<ProjectSkill>,
    /// Agent folders inside the project that could not be read.
    pub unreadable: Vec<UnreadableFolder>,
    /// Active agents that read instruction files in this project, in the user's order.
    pub prompts: Vec<ProjectAgentPrompts>,
}

/// One active agent's configuration for projects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectAgent {
    /// Which agent.
    pub key: AgentKey,
    /// What people call it.
    pub name: String,
    /// The agent whose logo it shows.
    pub icon: AgentKey,
    /// Small harness mark drawn over the icon, if any.
    pub badge: Option<AgentKey>,
    /// Relative folder inside a project where this agent reads skills, if any.
    pub skills_dir: Option<String>,
}

/// One skill present in a project, across every agent that sees it there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSkill {
    /// Its folder name inside the project.
    pub name: String,
    /// The matching skill in the central library, if one exists.
    pub library: Option<SkillName>,
    /// What it says it is for, or empty.
    pub about: String,
    /// Repository it came from when in the library, such as `"anthropics/skills"`.
    pub from: Option<String>,
    /// Tags from the library, if any.
    pub tags: Vec<String>,
    /// How each agent in this project has this skill.
    pub states: BTreeMap<AgentKey, ProjectSkillState>,
}

/// How one agent holds a skill inside a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectSkillState {
    /// A symbolic link into the library.
    Linked {
        /// The deployed path inside the project.
        path: PathBuf,
    },
    /// A recorded copy from the library.
    Copied {
        /// The deployed path inside the project.
        path: PathBuf,
        /// Edited locally since it was copied.
        edited: bool,
        /// Older than the current skill in the library.
        outdated: bool,
    },
    /// A link into the library whose skill was removed.
    Broken {
        /// The broken link path inside the project.
        path: PathBuf,
    },
    /// A skill owned by the project itself, not deployed from the library.
    Local {
        /// Where the project skill lives on disk.
        path: PathBuf,
    },
}

impl ProjectSkillState {
    /// The path of this deployment or local skill inside the project.
    #[must_use]
    pub fn path(&self) -> &Path {
        match self {
            Self::Linked { path }
            | Self::Copied { path, .. }
            | Self::Broken { path }
            | Self::Local { path } => path,
        }
    }

    /// Whether this entry is managed by Agent Manager rather than owned by the project.
    #[must_use]
    pub fn is_managed(&self) -> bool {
        !matches!(self, Self::Local { .. })
    }
}

/// One skill folder inside a project that could not be surveyed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadableFolder {
    /// The folder that failed to open.
    pub dir: PathBuf,
    /// Agents that read this folder.
    pub agents: Vec<AgentKey>,
    /// Why it could not be read.
    pub error: String,
}

/// One agent's instruction file chain inside a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectAgentPrompts {
    /// Which agent.
    pub key: AgentKey,
    /// What people call it.
    pub name: String,
    /// The agent whose logo it shows.
    pub icon: AgentKey,
    /// Small harness mark drawn over the icon, if any.
    pub badge: Option<AgentKey>,
    /// Global, project and local instruction files in read order.
    pub layers: AgentLayers,
}

impl App {
    /// Reads one project's skills and instruction layers as they are on disk now.
    ///
    /// # Errors
    /// When the library, settings or copy records cannot be read. Unreadable folders inside
    /// the project appear inside [`ProjectDetail::unreadable`].
    pub fn project_detail(&self, project: &Path) -> Result<ProjectDetail> {
        let library = self.library().refresh()?;
        let active: Vec<Agent> = self
            .agents()?
            .into_iter()
            .filter(|agent| agent.installed && agent.enabled)
            .collect();
        let agents: Vec<ProjectAgent> = active
            .iter()
            .map(|agent| ProjectAgent {
                key: agent.key.clone(),
                name: agent.name.clone(),
                icon: agent.icon.clone(),
                badge: agent.badge.clone(),
                skills_dir: agent.project_skills_dir.clone(),
            })
            .collect();
        let home = self.home().to_path_buf();
        if project.read_dir().is_err() {
            return Ok(ProjectDetail {
                path: project.to_path_buf(),
                home,
                exists: false,
                agents,
                skills: Vec::new(),
                unreadable: Vec::new(),
                prompts: Vec::new(),
            });
        }
        let survey = self.deployer().survey(&active, Some(project))?;
        let skills = collect_project_skills(&survey, &library);
        let unreadable = survey
            .unreadable()
            .iter()
            .map(|one| UnreadableFolder {
                dir: one.dir.clone(),
                agents: one.agents.clone(),
                error: one.error.to_string(),
            })
            .collect();
        let prompts = self
            .prompts()
            .project(&active, project)
            .into_iter()
            .filter_map(|layers| {
                let agent = active.iter().find(|one| one.key == layers.agent)?;
                Some(ProjectAgentPrompts {
                    key: agent.key.clone(),
                    name: agent.name.clone(),
                    icon: agent.icon.clone(),
                    badge: agent.badge.clone(),
                    layers,
                })
            })
            .collect();
        Ok(ProjectDetail {
            path: project.to_path_buf(),
            home,
            exists: true,
            agents,
            skills,
            unreadable,
            prompts,
        })
    }

    /// Updates unedited copies in `project` to match the current library. Edited copies are
    /// left untouched and reported in the returned [`Report`].
    ///
    /// # Errors
    /// When the settings or copy records cannot be read or saved.
    pub fn refresh_project_copies(&self, project: &Path) -> Result<Report> {
        let survey = self.survey(Some(project))?;
        Ok(self.deployer().refresh_copies(&survey)?)
    }

    /// Saves or creates one of the instruction files in `project` for `agent`.
    ///
    /// # Errors
    /// When `relative_path` is not one of `agent`'s project files, leads outside `project`,
    /// or changed on disk since `seen`.
    pub fn save_project_prompt(
        &self,
        agent: &AgentKey,
        project: &Path,
        relative_path: &str,
        text: &str,
        seen: Option<&Digest>,
    ) -> Result<PromptUndo> {
        Ok(self
            .prompts()
            .save_project_file(agent, project, relative_path, text, seen)?)
    }
}

fn collect_project_skills(survey: &Survey, library: &Snapshot) -> Vec<ProjectSkill> {
    let mut grouped: BTreeMap<String, ProjectSkill> = BTreeMap::new();
    for folder in survey.folders() {
        for (relative, state) in folder.entries() {
            let full = folder.place.dir.join(relative);
            let (name, skill_state, foreign_about) = match state {
                State::Linked(skill) => (
                    skill.as_str().to_owned(),
                    ProjectSkillState::Linked { path: full },
                    None,
                ),
                State::Copied {
                    skill,
                    edited,
                    outdated,
                } => (
                    skill.as_str().to_owned(),
                    ProjectSkillState::Copied {
                        path: full,
                        edited: *edited,
                        outdated: *outdated,
                    },
                    None,
                ),
                State::Broken(skill) => (
                    skill.as_str().to_owned(),
                    ProjectSkillState::Broken { path: full },
                    None,
                ),
                State::Foreign { path, manifest, .. } => {
                    let dir_name = relative
                        .file_name()
                        .unwrap_or(relative.as_os_str())
                        .to_string_lossy()
                        .into_owned();
                    (
                        dir_name,
                        ProjectSkillState::Local { path: path.clone() },
                        manifest.description.as_deref(),
                    )
                }
            };
            let key = name.to_lowercase();
            let entry = grouped.entry(key).or_insert_with(|| {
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
                ProjectSkill {
                    name: lib.map_or(name, |one| one.name.as_str().to_owned()),
                    library: lib.map(|one| one.name.clone()),
                    about,
                    from: git.map(|source| short(&source.url)),
                    tags: lib
                        .map(|one| one.record.tags.iter().cloned().collect())
                        .unwrap_or_default(),
                    states: BTreeMap::new(),
                }
            });
            if entry.about.is_empty()
                && let Some(about) = foreign_about
                && !about.is_empty()
            {
                entry.about = about.to_owned();
            }
            for agent in &folder.place.agents {
                entry.states.insert(agent.clone(), skill_state.clone());
            }
        }
    }
    grouped.into_values().collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use am_agents::{Environment, Reading};
    use am_library::{NewSkill, Source};
    use am_prompts::Disk;
    use tempfile::TempDir;

    use super::*;

    fn test_app() -> (TempDir, App, PathBuf) {
        let dir = TempDir::new().unwrap();
        let home = dir.path().join("home");
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::create_dir_all(home.join(".codex")).unwrap();
        let project = dir.path().join("api-server");
        fs::create_dir_all(&project).unwrap();
        let env = Environment {
            home,
            ..Environment::default()
        };
        let app = App::open(&dir.path().join("app"), env).unwrap();
        app.edit_settings(|settings| {
            settings.projects.push(project.clone());
        })
        .unwrap();
        (dir, app, project)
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
    fn project_skills_give_take_undo_and_refresh_copies() {
        let (dir, app, project) = test_app();
        let api = add_skill(&app, dir.path(), "api-design", "HTTP API conventions");
        let claude = AgentKey("claude_code".into());
        let codex = AgentKey("codex".into());

        let local_dir = project.join(".claude/skills/repo-only");
        fs::create_dir_all(&local_dir).unwrap();
        fs::write(
            local_dir.join("SKILL.md"),
            "---\nname: repo-only\ndescription: Local helper\n---\nOnly here.\n",
        )
        .unwrap();

        let shared = app
            .give_to_project(
                &project,
                std::slice::from_ref(&api),
                std::slice::from_ref(&claude),
            )
            .unwrap();
        assert_eq!(shared.skills, vec![api.clone()]);
        let give_action = shared.action.unwrap();

        let detail = app.project_detail(&project).unwrap();
        assert!(detail.exists);
        assert_eq!(detail.skills.len(), 2);
        let found_api = detail
            .skills
            .iter()
            .find(|s| s.name == "api-design")
            .unwrap();
        assert!(matches!(
            found_api.states.get(&claude),
            Some(ProjectSkillState::Linked { .. })
        ));
        let found_local = detail
            .skills
            .iter()
            .find(|s| s.name == "repo-only")
            .unwrap();
        assert!(found_local.library.is_none());
        assert!(matches!(
            found_local.states.get(&claude),
            Some(ProjectSkillState::Local { .. })
        ));

        app.undo(give_action).unwrap();
        let after_undo = app.project_detail(&project).unwrap();
        assert!(after_undo.skills.iter().all(|s| s.name != "api-design"));

        app.edit_settings(|settings| settings.copy = true).unwrap();
        app.give_to_project(
            &project,
            std::slice::from_ref(&api),
            std::slice::from_ref(&codex),
        )
        .unwrap();
        let updated_src = dir.path().join("src-api-v2");
        fs::create_dir_all(&updated_src).unwrap();
        fs::write(
            updated_src.join("SKILL.md"),
            "---\nname: api-design\ndescription: Updated description\n---\nV2.\n",
        )
        .unwrap();
        let staged = app.library().stage(&updated_src).unwrap();
        app.library()
            .replace(vec![NewSkill {
                name: api.clone(),
                source: Source::Local,
                staged,
            }])
            .unwrap();

        let stale = app.project_detail(&project).unwrap();
        let api_stale = stale
            .skills
            .iter()
            .find(|s| s.name == "api-design")
            .unwrap();
        assert!(matches!(
            api_stale.states.get(&codex),
            Some(ProjectSkillState::Copied {
                edited: false,
                outdated: true,
                ..
            })
        ));

        app.refresh_project_copies(&project).unwrap();
        let fresh = app.project_detail(&project).unwrap();
        let api_fresh = fresh
            .skills
            .iter()
            .find(|s| s.name == "api-design")
            .unwrap();
        assert!(matches!(
            api_fresh.states.get(&codex),
            Some(ProjectSkillState::Copied {
                edited: false,
                outdated: false,
                ..
            })
        ));

        let taken = app
            .take_from_project(
                &project,
                std::slice::from_ref(&api),
                std::slice::from_ref(&codex),
            )
            .unwrap();
        assert_eq!(taken.skills, vec![api.clone()]);
        assert!(
            app.project_detail(&project)
                .unwrap()
                .skills
                .iter()
                .all(|s| s.name != "api-design")
        );

        app.undo(taken.action.unwrap()).unwrap();
        assert!(
            app.project_detail(&project)
                .unwrap()
                .skills
                .iter()
                .any(|s| s.name == "api-design")
        );
    }

    #[test]
    fn project_prompts_create_edit_and_undo() {
        let (_dir, app, project) = test_app();
        let claude = AgentKey("claude_code".into());

        let before = app.project_detail(&project).unwrap();
        let claude_prompts = before.prompts.iter().find(|p| p.key == claude).unwrap();
        let claude_md = claude_prompts
            .layers
            .files
            .iter()
            .find(|f| f.relative_path == "CLAUDE.md")
            .unwrap();
        assert_eq!(claude_md.reading, Reading::Missing);

        let undo = app
            .save_project_prompt(&claude, &project, "CLAUDE.md", "Run cargo test.\n", None)
            .unwrap();
        let after = app.project_detail(&project).unwrap();
        let claude_md = after
            .prompts
            .iter()
            .find(|p| p.key == claude)
            .unwrap()
            .layers
            .files
            .iter()
            .find(|f| f.relative_path == "CLAUDE.md")
            .unwrap();
        assert_eq!(claude_md.reading, Reading::Read);
        assert_eq!(claude_md.layer.disk.text(), Some("Run cargo test.\n"));

        app.undo_prompt(undo).unwrap();
        let reverted = app.project_detail(&project).unwrap();
        let claude_md = reverted
            .prompts
            .iter()
            .find(|p| p.key == claude)
            .unwrap()
            .layers
            .files
            .iter()
            .find(|f| f.relative_path == "CLAUDE.md")
            .unwrap();
        assert_eq!(claude_md.layer.disk, Disk::Missing);
    }
}
