//! What the window shows, and how it gets it from the core.

use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use am_core::agents::AgentKey;
use am_core::library::SkillName;
use am_core::sources::{Cancel, Update};
use am_core::{App, Appearance, Overview, Shelf, TextSize};
use rune::{AppHandle, Tx};

use crate::add::Adding;
use crate::agent::AgentScreen;
use crate::logos::Logos;
use crate::outcome::Outcome;
use crate::project::ProjectScreen;
use crate::prompt::PromptScreen;
use crate::settings::SettingsScreen;
use crate::sidebar::Scroll;
use crate::skills::Skills;
use crate::sync::SyncScreen;

/// The page on the right.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Page {
    Add,
    #[default]
    Skills,
    Prompt,
    Agent(AgentKey),
    Project(PathBuf),
    Sync,
    Settings,
}

/// What was read from disk.
#[derive(Default)]
pub(crate) enum Content {
    #[default]
    Loading,
    Ready(Box<Overview>),
    Failed(String),
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) page: Page,
    pub(crate) content: Content,
    /// Skills with a newer version at their source.
    pub(crate) updates: BTreeSet<SkillName>,
    pub(crate) agents_folded: bool,
    pub(crate) projects_folded: bool,
    pub(crate) scroll: Scroll,
    pub(crate) logos: Logos,
    pub(crate) adding: Adding,
    pub(crate) skills: Skills,
    pub(crate) prompt: PromptScreen,
    pub(crate) agent: AgentScreen,
    pub(crate) project: ProjectScreen,
    pub(crate) sync: SyncScreen,
    pub(crate) settings: SettingsScreen,
    pub(crate) appearance: Appearance,
    pub(crate) text_size: TextSize,
    /// What the last piece of work came to, until it is hidden.
    pub(crate) outcome: Option<Outcome>,
    link: Option<Link>,
}

/// How to reach the core. Without it nothing is read from disk.
struct Link {
    handle: AppHandle<State>,
    core: Option<Arc<App>>,
    /// The latest read asked for. The result of an earlier one may already be out of date.
    latest: u64,
}

type Loaded = Result<(Arc<App>, Overview, Appearance, TextSize), String>;

impl State {
    pub(crate) fn overview(&self) -> Option<&Overview> {
        match &self.content {
            Content::Ready(overview) => Some(overview),
            Content::Loading | Content::Failed(_) => None,
        }
    }

    /// Starts reading from disk. Only a real window does this: a snapshot or a test shows what
    /// it was given, and never the user's own files.
    pub(crate) fn connect(&mut self, handle: AppHandle<Self>) {
        self.link = Some(Link {
            handle,
            core: None,
            latest: 0,
        });
        self.refresh();
    }

    /// Reads everything again, away from this thread: at the start, and whenever the window
    /// comes to the front, since files may have changed in the meantime.
    pub(crate) fn refresh(&mut self) {
        self.read(|_| Ok(()));
    }

    /// Ignores what is being read now, because files are changing meanwhile. The caller reads
    /// again once they have.
    pub(crate) fn forget_reads(&mut self) {
        if let Some(link) = &mut self.link {
            link.latest += 1;
        }
    }

    pub(crate) fn add_projects(&mut self, folders: Vec<PathBuf>) {
        self.projects_folded = false;
        self.read(move |app| {
            app.edit_settings(|settings| {
                for folder in folders {
                    if !settings.projects.contains(&folder) {
                        settings.projects.push(folder);
                    }
                }
            })
            .map_err(|error| error.to_string())
        });
    }

    /// Runs `job` away from this thread, then `done` with its result on this one. Nothing runs
    /// while there is no library open.
    pub(crate) fn work<T: Send + 'static>(
        &mut self,
        job: impl FnOnce(&App) -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Tx) + Send + 'static,
    ) -> io::Result<()> {
        let Some(link) = &self.link else {
            return Ok(());
        };
        let Some(core) = link.core.clone() else {
            return Ok(());
        };
        let handle = link.handle.clone();
        rune::task::spawn("work on the library", move || {
            let result = job(&core);
            handle.update(move |state: &mut Self, tx| done(state, result, tx));
        })
    }

    /// [`State::work`] with several results, each shown as soon as it is there.
    pub(crate) fn work_each<T: Send + 'static>(
        &mut self,
        job: impl FnOnce(&App, &(dyn Fn(T) + Sync)) + Send + 'static,
        each: impl Fn(&mut Self, T) + Send + Sync + 'static,
    ) -> io::Result<()> {
        let Some(link) = &self.link else {
            return Ok(());
        };
        let Some(core) = link.core.clone() else {
            return Ok(());
        };
        let handle = link.handle.clone();
        let each = Arc::new(each);
        rune::task::spawn("work on the library", move || {
            job(&core, &|result| {
                let each = Arc::clone(&each);
                handle.update(move |state: &mut Self, _| each(state, result));
            });
        })
    }

    /// Whether there is a library to work on.
    pub(crate) fn is_connected(&self) -> bool {
        self.link.as_ref().is_some_and(|link| link.core.is_some())
    }

    fn read(&mut self, first: impl FnOnce(&App) -> Result<(), String> + Send + 'static) {
        let Some(link) = &mut self.link else {
            return;
        };
        let handle = link.handle.clone();
        let core = link.core.clone();
        link.latest += 1;
        let read = link.latest;
        let work = move || {
            let loaded = load(core, first);
            handle.update(move |state: &mut State, tx| state.loaded(read, loaded, tx));
        };
        if let Err(error) = rune::task::spawn("read the library", work) {
            self.content = Content::Failed(error.to_string());
        }
    }

    fn loaded(&mut self, read: u64, loaded: Loaded, tx: &mut Tx) {
        let Some(link) = &mut self.link else {
            return;
        };
        if let Ok((core, _, _, _)) = &loaded
            && link.core.is_none()
        {
            link.core = Some(Arc::clone(core));
            check_updates(Arc::clone(core), link.handle.clone());
            self.load_shelf(Shelf::default());
        }
        if self.link.as_ref().is_some_and(|link| link.latest != read) {
            return;
        }
        if matches!(self.content, Content::Loading) {
            tx.instant();
        }
        match loaded {
            Ok((_, overview, appearance, text_size)) => {
                self.appearance = appearance;
                self.text_size = text_size;
                self.show(overview);
            }
            Err(error) => self.content = Content::Failed(error),
        }
        if self.page == Page::Add {
            self.open_add();
        } else if self.page == Page::Prompt {
            self.load_prompt(false);
        } else if let Page::Agent(key) = self.page.clone() {
            self.load_agent(key);
        } else if let Page::Project(path) = self.page.clone() {
            self.load_project(path);
        } else if self.page == Page::Sync {
            self.load_sync();
        } else if self.page == Page::Settings {
            self.load_settings();
        }
    }

    pub(crate) fn show(&mut self, overview: Overview) {
        let gone = match &self.page {
            Page::Agent(key) => !overview.agents.iter().any(|agent| agent.key == *key),
            Page::Project(path) => !overview.projects.iter().any(|one| one.path == *path),
            _ => false,
        };
        if gone {
            self.page = Page::default();
        }
        self.content = Content::Ready(Box::new(overview));
        self.tidy_skills();
    }
}

fn load(core: Option<Arc<App>>, first: impl FnOnce(&App) -> Result<(), String>) -> Loaded {
    let core = match core {
        Some(core) => core,
        None => Arc::new(open()?),
    };
    first(&core)?;
    let overview = core.overview().map_err(|error| error.to_string())?;
    let settings = core.settings().map_err(|error| error.to_string())?;
    Ok((core, overview, settings.appearance, settings.text_size))
}

fn open() -> Result<App, String> {
    let env = am_core::environment().ok_or("There is no home folder for this user.")?;
    let root = env.home.join(".agent-manager");
    App::open(&root, env).map_err(|error| error.to_string())
}

/// Being offline is not worth a message: the count then stays as it was.
fn check_updates(core: Arc<App>, handle: AppHandle<State>) {
    let work = move || {
        if let Err(error) = core.clear_leftovers() {
            eprintln!("could not clear leftover files: {error}");
        }
        let updates: BTreeSet<SkillName> = core
            .check_updates(&Cancel::new())
            .into_iter()
            .filter(|(_, result)| matches!(result, Ok(Update::Available { .. })))
            .map(|(name, _)| name)
            .collect();
        handle.update_if(move |state: &mut State, _| {
            let changed = state.updates != updates;
            state.updates = updates;
            changed
        });
    };
    if let Err(error) = rune::task::spawn("check for updates", work) {
        eprintln!("could not check for updates: {error}");
    }
}
