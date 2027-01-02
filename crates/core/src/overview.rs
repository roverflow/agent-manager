use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::thread;

use am_agents::{Agent, AgentKey};
use am_backup::{Error as BackupError, Status as BackupStatus};
use am_deploy::{Folder, State, Survey};
use am_library::{GitSource, Skill, SkillName, Snapshot, Source};
use am_prompts::{Error as PromptsError, Status as PromptStatus};
use am_storage::{Timestamp, par_map_large};

use crate::app::App;
use crate::error::Result;
use crate::find::short;
use crate::history::Past;

/// Everything there is and what needs the user, at one moment.
#[derive(Debug)]
pub struct Overview {
    /// The names of the skills in the library, in lower case. [`Overview::has`] looks one up.
    pub names: BTreeSet<String>,
    /// The skills in the library, by name.
    pub skills: Vec<SkillOverview>,
    /// How many skills the agents have that the library lacks.
    pub importable: usize,
    /// How many instruction files have edits that a sync would replace.
    pub prompts_to_review: Result<usize, PromptsError>,
    /// The agents in use, in the user's order.
    pub agents: Vec<AgentOverview>,
    /// The projects, in the user's order.
    pub projects: Vec<ProjectOverview>,
    /// What was done before, newest first.
    pub history: Result<Vec<Past>>,
    /// Where backups stand, without asking the remote.
    pub backup: Result<BackupStatus, BackupError>,
}

/// One skill in the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillOverview {
    /// Its name in the library and in agents' folders.
    pub name: SkillName,
    /// What it says it is for, or nothing.
    pub about: String,
    /// The repository its updates come from, such as "anthropics/skills".
    pub from: Option<String>,
    /// The web page of that repository, or of the skill in it.
    pub page: Option<String>,
    /// The user's words for it.
    pub tags: Vec<String>,
    /// Its folder in the library.
    pub dir: PathBuf,
    /// How many files it has, or `None` when they are gone.
    pub files: Option<usize>,
    /// When it came into the library.
    pub added_at: Timestamp,
    /// When its files last changed.
    pub updated_at: Timestamp,
    /// The agents in use that have it, for every project.
    pub agents: BTreeMap<AgentKey, Has>,
}

/// How an agent has a skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Has {
    /// In its own folder.
    Own,
    /// Only in a folder it reads as well. These agents, if any, have it as their own, and it
    /// can only be taken away from them.
    Through(Vec<AgentKey>),
}

/// One agent in use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentOverview {
    /// Which agent.
    pub key: AgentKey,
    /// What people call it.
    pub name: String,
    /// The agent whose logo it shows.
    pub icon: AgentKey,
    /// Small harness mark drawn over the icon, if any.
    pub badge: Option<AgentKey>,
    /// The other agents whose own skills folder is the very same one. A skill given to this
    /// agent or taken from it is given to or taken from them too.
    pub shares_with: Vec<AgentKey>,
    /// The state of its global skills.
    pub skills: SkillsOverview,
}

/// One project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectOverview {
    /// Its folder.
    pub path: PathBuf,
    /// The state of its skills. Skills that are not in the library belong to the project, so
    /// they are never counted as importable.
    pub skills: SkillsOverview,
}

/// What needs attention in the folders an agent or project gets skills from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkillsOverview {
    /// The folders that could not be read. What they hold is unknown.
    pub unreadable: Vec<PathBuf>,
    /// Skills that could be brought into the library, which has none of that name.
    pub importable: usize,
    /// Copies that are older than the skill in the library and can be updated. Ones with edits
    /// in them are left alone.
    pub outdated: usize,
}

impl Overview {
    /// Whether the library has a skill of this name, so that no other can be added under it.
    #[must_use]
    pub fn has(&self, name: &SkillName) -> bool {
        self.names.contains(&name.folded())
    }
}

impl App {
    /// Reads the library, the agents' folders and the projects as they are on disk now.
    ///
    /// # Errors
    /// When the library, the settings or the records of copies cannot be read. Anything else
    /// that cannot be read is part of the overview.
    pub fn overview(&self) -> Result<Overview> {
        thread::scope(|scope| {
            let backup = scope.spawn(|| self.backup().status());
            let library = self.library().refresh()?;
            let settings = self.settings()?;
            let agents: Vec<Agent> = self
                .agents()?
                .into_iter()
                .filter(|agent| agent.installed && agent.enabled)
                .collect();
            let survey = self.deployer().survey(&agents, None)?;
            let projects = par_map_large(&settings.projects, |path| self.project(&agents, path));
            let importable: BTreeSet<SkillName> = importable(&survey, &library)
                .map(|(_, name)| name)
                .collect();
            Ok(Overview {
                names: library.skills.iter().map(|s| s.name.folded()).collect(),
                skills: self.skills_overview(&library, &survey),
                importable: importable.len(),
                prompts_to_review: self.prompts_to_review(&agents),
                agents: agents
                    .iter()
                    .map(|agent| AgentOverview {
                        key: agent.key.clone(),
                        name: agent.name.clone(),
                        icon: agent.icon.clone(),
                        badge: agent.badge.clone(),
                        shares_with: shares_with(&survey, &agent.key),
                        skills: agent_skills(&survey, &agent.key, &library),
                    })
                    .collect(),
                projects: projects.into_iter().collect::<Result<_>>()?,
                history: self.history().past(&library, &self.library().trash()),
                backup: backup
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            })
        })
    }

    fn skills_overview(&self, library: &Snapshot, survey: &Survey) -> Vec<SkillOverview> {
        let mut holders = holders(survey);
        let overview = |skill: &Skill| {
            let git = match &skill.record.source {
                Source::Git(source) => Some(source),
                Source::Local => None,
            };
            let content = skill.content.as_ref();
            SkillOverview {
                name: skill.name.clone(),
                about: content.map_or_else(String::new, |content| content.description.clone()),
                from: git.map(|source| short(&source.url)),
                page: git.and_then(web_page),
                tags: skill.record.tags.iter().cloned().collect(),
                dir: self.library().skill_dir(&skill.name),
                files: content.map(|content| content.files),
                added_at: skill.record.added_at,
                updated_at: skill.record.updated_at,
                agents: holders.remove(&skill.name).unwrap_or_default(),
            }
        };
        library.skills.iter().map(overview).collect()
    }

    fn project(&self, agents: &[Agent], path: &Path) -> Result<ProjectOverview> {
        let mut skills = SkillsOverview::default();
        if path.read_dir().is_err() {
            skills.unreadable.push(path.to_path_buf());
        } else {
            let survey = self.deployer().survey(agents, Some(path))?;
            skills.unreadable = survey.unreadable().iter().map(|u| u.dir.clone()).collect();
            skills.outdated = survey.folders().iter().map(outdated).sum();
        }
        Ok(ProjectOverview {
            path: path.to_path_buf(),
            skills,
        })
    }

    fn prompts_to_review(&self, agents: &[Agent]) -> Result<usize, PromptsError> {
        let files: BTreeSet<PathBuf> = self
            .prompts()
            .state(agents)?
            .agents
            .into_iter()
            .filter(|agent| agent.enabled)
            .filter_map(|agent| agent.file.ok())
            .filter(|file| matches!(file.status, PromptStatus::Drifted | PromptStatus::External))
            .map(|file| file.path)
            .collect();
        Ok(files.len())
    }
}

/// Which agents have each skill. A folder of its own counts before one it only reads.
fn holders(survey: &Survey) -> BTreeMap<SkillName, BTreeMap<AgentKey, Has>> {
    let mut holders: BTreeMap<SkillName, BTreeMap<AgentKey, Has>> = BTreeMap::new();
    for folder in survey.folders() {
        let writers = folder.place.writers();
        for skill in folder.entries().filter_map(|(_, state)| state.skill()) {
            let agents = holders.entry(skill.clone()).or_default();
            for agent in &folder.place.agents {
                if writers.contains(agent) {
                    agents.insert(agent.clone(), Has::Own);
                } else {
                    agents
                        .entry(agent.clone())
                        .or_insert_with(|| Has::Through(writers.to_vec()));
                }
            }
        }
    }
    holders
}

fn shares_with(survey: &Survey, agent: &AgentKey) -> Vec<AgentKey> {
    let places = survey.folders().iter().map(|folder| folder.place.writers());
    let writers = places.filter(|writers| writers.contains(agent)).flatten();
    writers.filter(|other| *other != agent).cloned().collect()
}

fn web_page(source: &GitSource) -> Option<String> {
    let page = source.url.strip_suffix(".git").unwrap_or(&source.url);
    if !page.starts_with("https://") {
        return None;
    }
    if source.subpath.is_empty() || !page.starts_with("https://github.com/") {
        return Some(page.to_owned());
    }
    let branch = source.branch.as_deref().unwrap_or("HEAD");
    Some(format!("{page}/tree/{branch}/{}", source.subpath))
}

/// A folder that several agents read counts for the ones that own it, so a shared folder does
/// not show the same skills under every agent.
fn agent_skills(survey: &Survey, agent: &AgentKey, library: &Snapshot) -> SkillsOverview {
    let own: Vec<&Folder> = survey
        .folders()
        .iter()
        .filter(|folder| folder.place.writers().contains(agent))
        .collect();
    let importable: BTreeSet<SkillName> = own
        .iter()
        .flat_map(|folder| foreign(folder, library))
        .map(|(_, name)| name)
        .collect();
    SkillsOverview {
        unreadable: survey
            .unreadable()
            .iter()
            .filter(|folder| folder.agents.contains(agent))
            .map(|folder| folder.dir.clone())
            .collect(),
        importable: importable.len(),
        outdated: own.into_iter().map(outdated).sum(),
    }
}

/// The skills in agents' own folders that could be brought into the library, which has none of
/// that name. The same skill can be in several folders.
pub(crate) fn importable<'a>(
    survey: &'a Survey,
    library: &'a Snapshot,
) -> impl Iterator<Item = (PathBuf, SkillName)> + 'a {
    survey
        .folders()
        .iter()
        .filter(|folder| !folder.place.writers().is_empty())
        .flat_map(move |folder| foreign(folder, library))
}

fn foreign<'a>(
    folder: &'a Folder,
    library: &'a Snapshot,
) -> impl Iterator<Item = (PathBuf, SkillName)> + 'a {
    folder.entries().filter_map(move |(path, state)| {
        if !matches!(state, State::Foreign { .. }) {
            return None;
        }
        let name = SkillName::new(path.file_name()?.to_str()?).ok()?;
        if library.skill(&name).is_some() {
            return None;
        }
        Some((folder.place.dir.join(path), name))
    })
}

fn outdated(folder: &Folder) -> usize {
    folder
        .entries()
        .filter(|(_, state)| {
            matches!(
                state,
                State::Copied {
                    outdated: true,
                    edited: false,
                    ..
                }
            )
        })
        .count()
}
