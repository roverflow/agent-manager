use std::collections::BTreeSet;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use am_agents::{Agent, Environment, resolve};
use am_backup::{Backup, Memory};
use am_deploy::{Deployer, Survey};
use am_library::Library;
use am_prompts::Prompts;
use am_sources::{Fetcher, SkillsSh};
use am_storage::{Document, Error as StorageError};

use crate::error::{Error, Result};
use crate::history::History;
use crate::settings::Settings;

const CUT_OFF: Duration = Duration::from_secs(24 * 60 * 60);

/// The app on this machine. Calls block, so make slow ones away from the user interface.
#[derive(Debug)]
pub struct App {
    env: Environment,
    library: Library,
    deployer: Deployer,
    prompts: Prompts,
    settings: Document<Settings>,
    fetcher: Fetcher,
    skills_sh: SkillsSh,
    history: History,
    backup: Memory,
}

/// The environment of this process, or `None` when the user has no home folder.
#[must_use]
pub fn environment() -> Option<Environment> {
    let folder = |name| std::env::var_os(name).map(PathBuf::from);
    let home = std::env::home_dir()?;
    let config_dir = if cfg!(target_os = "macos") {
        Some(home.join("Library/Application Support"))
    } else if cfg!(windows) {
        folder("APPDATA")
    } else {
        folder("XDG_CONFIG_HOME").filter(|path| path.is_absolute())
    };
    let vars = std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into())))
        .collect();
    Some(Environment {
        home,
        config_dir,
        vars,
    })
}

impl App {
    /// Opens the app's folder, which is created when first written to.
    ///
    /// # Errors
    /// When one of its files is damaged or cannot be read.
    pub fn open(root: &Path, env: Environment) -> Result<Self> {
        let library = Library::open(root)?;
        Ok(Self {
            env,
            deployer: Deployer::new(&library)?,
            prompts: Prompts::open(&library.backup_dir(), &library.device_dir())?,
            settings: Document::open(library.device_dir().join("settings.json"))?,
            fetcher: fetcher(cache_dir(&library)),
            skills_sh: SkillsSh::new(cache_dir(&library)),
            history: History::open(&library.device_dir())?,
            backup: Memory::default(),
            library,
        })
    }

    /// The skills, their tags and the presets.
    #[must_use]
    pub fn library(&self) -> &Library {
        &self.library
    }

    /// Puts skills in agents and projects.
    #[must_use]
    pub fn deployer(&self) -> &Deployer {
        &self.deployer
    }

    /// The global prompt.
    #[must_use]
    pub fn prompts(&self) -> &Prompts {
        &self.prompts
    }

    /// Gets skills and their updates from folders and git repositories.
    #[must_use]
    pub fn fetcher(&self) -> &Fetcher {
        &self.fetcher
    }

    /// The public directory of skills.
    #[must_use]
    pub fn skills_sh(&self) -> &SkillsSh {
        &self.skills_sh
    }

    pub(crate) fn history(&self) -> &History {
        &self.history
    }

    /// The history of the library, and its copy elsewhere.
    #[must_use]
    pub fn backup(&self) -> Backup<'_> {
        Backup::remembering(&self.library, &self.backup)
    }

    /// The settings as they are on disk.
    ///
    /// # Errors
    /// When they cannot be read.
    pub fn settings(&self) -> Result<Arc<Settings>> {
        Ok(self.settings.read()?)
    }

    /// Changes the settings. Nothing is saved when the result cannot be used.
    ///
    /// # Errors
    /// [`Error::Agents`] and [`Error::Project`].
    pub fn edit_settings(&self, change: impl FnOnce(&mut Settings)) -> Result<()> {
        self.settings.update(|settings| {
            change(settings);
            resolve(&self.env, &settings.agents)?;
            let mut seen = BTreeSet::new();
            match settings
                .projects
                .iter()
                .find(|path| !path.is_absolute() || !seen.insert(*path))
            {
                Some(path) => Err(Error::Project(path.clone())),
                None => Ok(()),
            }
        })
    }

    /// Every known agent, in the user's order.
    ///
    /// # Errors
    /// When the settings cannot be read or used.
    pub fn agents(&self) -> Result<Vec<Agent>> {
        Ok(resolve(&self.env, &self.settings()?.agents)?)
    }

    /// What the managed agents have, for every project or in one.
    ///
    /// # Errors
    /// When the settings or the records of copies cannot be read. A folder that cannot be
    /// read is part of the survey instead.
    pub fn survey(&self, project: Option<&Path>) -> Result<Survey> {
        Ok(self.deployer.survey(&self.agents()?, project)?)
    }

    pub(crate) fn home(&self) -> &Path {
        &self.env.home
    }

    /// Deletes for good what has been in the trash for longer than `age`, and what work that
    /// was cut off more than a day ago left behind.
    ///
    /// # Errors
    /// When a folder cannot be read or emptied.
    pub fn clean_up(&self, age: Duration) -> Result<()> {
        self.library.trash().prune(age)?;
        self.clear_leftovers()
    }

    /// Deletes what work that was cut off more than a day ago left behind. That is never
    /// anything of the user's.
    ///
    /// # Errors
    /// When a folder cannot be read or emptied.
    pub fn clear_leftovers(&self) -> Result<()> {
        for dir in [
            self.library.device_dir().join("staging"),
            cache_dir(&self.library).join("checkouts"),
        ] {
            remove_older(&dir, CUT_OFF).map_err(|source| StorageError::Io {
                action: "clean up",
                path: dir,
                source,
            })?;
        }
        Ok(())
    }

    /// Surveys global folders and each project, also of agents that are turned off or gone.
    /// Their folders may still have skills in them.
    pub(crate) fn survey_everywhere(&self) -> Result<Vec<Survey>> {
        let agents = self.every_agent()?;
        let settings = self.settings()?;
        let projects = settings
            .projects
            .iter()
            .map(|project| Some(project.as_path()));
        std::iter::once(None)
            .chain(projects)
            .map(|project| Ok(self.deployer.survey(&agents, project)?))
            .collect()
    }

    fn every_agent(&self) -> Result<Vec<Agent>> {
        let mut agents = self.agents()?;
        for agent in &mut agents {
            agent.enabled = true;
            agent.installed = true;
        }
        Ok(agents)
    }
}

#[cfg(not(test))]
fn fetcher(cache_dir: PathBuf) -> Fetcher {
    Fetcher::new(cache_dir)
}

#[cfg(test)]
fn fetcher(cache_dir: PathBuf) -> Fetcher {
    Fetcher::with_local_repositories(cache_dir)
}

fn cache_dir(library: &Library) -> PathBuf {
    library.device_dir().join("cache")
}

fn remove_older(dir: &Path, age: Duration) -> io::Result<()> {
    let items = match fs::read_dir(dir) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        items => items?,
    };
    let limit = SystemTime::now() - age;
    for item in items {
        let item = item?;
        if item.metadata()?.modified()? < limit {
            fs::remove_dir_all(item.path())?;
        }
    }
    Ok(())
}
