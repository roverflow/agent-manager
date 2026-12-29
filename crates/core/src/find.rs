use std::cmp::Reverse;
use std::path::Path;
use std::sync::Arc;

use am_agents::AgentKey;
use am_deploy::{Conflict, Report, Request, Want, plan};
use am_library::SkillName;
use am_sources::{Cancel, Error as SourcesError, Fetched, Listing, Origin, ParseError, Topic};

use crate::app::App;
use crate::error::{Error, Result};
use crate::history::{ActionId, Deed, Did};
use crate::install::Pick;

const SEARCH_RESULTS: usize = 50;
const THIS_WEEK: usize = 100;

/// What was found for something a user typed.
#[derive(Debug, Default)]
pub struct Finds {
    /// The skills, place by place in the order typed, or the most installed first.
    pub skills: Vec<Find>,
    /// What gave nothing, as the user typed it, and why.
    pub problems: Vec<(String, SourcesError)>,
    /// Whether these are search results rather than what is at the places typed.
    pub searched: bool,
}

/// A skill that can be added.
#[derive(Debug, Clone)]
pub struct Find {
    /// The name it gets in the library.
    pub name: SkillName,
    /// What it says it does. Search results do not say.
    pub about: Option<String>,
    /// The repository or folder it is in, as people write it.
    pub from: String,
    /// Where its files are.
    pub place: Place,
}

/// Where the files of a [`Find`] are.
#[derive(Debug, Clone)]
pub enum Place {
    /// Fetched already. The number is its position in [`Fetched::skills`].
    Here(Arc<Fetched>, usize),
    /// Listed on skills.sh, and fetched only when it is added.
    Listed(Listing),
}

/// A list of skills to look through when nothing particular is wanted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Shelf {
    /// The most installed of all time.
    #[default]
    Popular,
    /// The most installed in the last week.
    ThisWeek,
    /// By the makers of what they are about.
    Official,
    /// Picked for a kind of work.
    Topic(Topic),
}

/// What [`App::add`] did.
#[derive(Debug, Default)]
pub struct Added {
    /// The skills now in the library.
    pub skills: Vec<SkillName>,
    /// The ones left out, and why.
    pub failed: Vec<(SkillName, Error)>,
    /// What happened in the agents' folders.
    pub given: Report,
    /// Paths where an agent has something else already, which stays as it is, and folders that
    /// cannot be read.
    pub kept: Vec<Conflict>,
    /// For [`App::undo`], unless nothing was added.
    pub action: Option<ActionId>,
}

/// How something typed is taken: as places, one per line, or as words to search for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Words(String),
    Places(Vec<(String, Result<Origin, ParseError>)>),
}

impl App {
    /// Finds skills at the links and folders in `text`, one per line. When no line is one, the
    /// text is searched for on skills.sh. One place that fails does not hold back the others.
    pub fn find(&self, text: &str, cancel: &Cancel) -> Finds {
        match understand(text, self.home()) {
            Asked::Words(words) => {
                let (skills, problems) = match self.search(&words) {
                    Ok(skills) => (skills, Vec::new()),
                    Err(error) => (Vec::new(), vec![(words, error)]),
                };
                Finds {
                    skills,
                    problems,
                    searched: true,
                }
            }
            Asked::Places(places) => self.look(places, cancel),
        }
    }

    /// The skills on a shelf of skills.sh, best first. Lists are saved for an hour, and an old
    /// one is used when skills.sh cannot be reached.
    ///
    /// # Errors
    /// When there is no saved list and skills.sh cannot be reached or understood.
    pub fn browse(&self, shelf: Shelf) -> Result<Vec<Find>> {
        let sh = self.skills_sh();
        let listings = match shelf {
            Shelf::Topic(topic) => sh.topic(topic)?,
            Shelf::Popular | Shelf::ThisWeek | Shelf::Official => sh.popular()?,
        };
        Ok(on_shelf(shelf, listings))
    }

    /// [`App::browse`] as it was last saved, however long ago. Never asks skills.sh.
    ///
    /// # Errors
    /// When the saved list cannot be read.
    pub fn browse_saved(&self, shelf: Shelf) -> Result<Option<Vec<Find>>> {
        let sh = self.skills_sh();
        let listings = match shelf {
            Shelf::Topic(topic) => sh.saved_topic(topic)?,
            Shelf::Popular | Shelf::ThisWeek | Shelf::Official => sh.saved_popular()?,
        };
        Ok(listings.map(|listings| on_shelf(shelf, listings)))
    }

    /// Fetches the files of a skill, so that adding it later takes no time.
    ///
    /// # Errors
    /// As for [`am_sources::Fetcher::fetch`].
    pub fn prepare(&self, find: &Find, cancel: &Cancel) -> Result<Find, SourcesError> {
        let Place::Listed(listing) = &find.place else {
            return Ok(find.clone());
        };
        let fetched = self.fetcher().fetch(&listing.origin()?, cancel)?;
        Ok(Find {
            place: Place::Here(Arc::new(fetched), 0),
            ..find.clone()
        })
    }

    /// Adds skills to the library and gives them to `agents`. Whatever an agent already has
    /// under the same name stays.
    ///
    /// # Errors
    /// [`SourcesError::Cancelled`] before anything has changed. Otherwise when the library, the
    /// settings or the records of copies cannot be read or saved.
    pub fn add(&self, finds: &[Find], agents: &[AgentKey], cancel: &Cancel) -> Result<Added> {
        let mut added = Added::default();
        let mut ready: Vec<(&SkillName, Arc<Fetched>, usize)> = Vec::new();
        let (mut waiting, mut origins) = (Vec::new(), Vec::new());
        for find in finds {
            match &find.place {
                Place::Here(fetched, at) => ready.push((&find.name, Arc::clone(fetched), *at)),
                Place::Listed(listing) => match listing.origin() {
                    Ok(origin) => {
                        waiting.push(&find.name);
                        origins.push(origin);
                    }
                    Err(error) => {
                        let error = SourcesError::from(error).into();
                        added.failed.push((find.name.clone(), error));
                    }
                },
            }
        }
        let fetched = self.fetcher().fetch_all(&origins, cancel);
        if cancel.is_cancelled() {
            return Err(SourcesError::Cancelled.into());
        }
        for (name, fetched) in waiting.into_iter().zip(fetched) {
            match fetched {
                Ok(fetched) => ready.push((name, Arc::new(fetched), 0)),
                Err(error) => added.failed.push((name.clone(), error.into())),
            }
        }

        let picks: Vec<Pick<'_>> = ready
            .iter()
            .filter_map(|(name, from, at)| {
                Some(Pick {
                    from,
                    found: from.skills.get(*at)?,
                    name,
                })
            })
            .collect();
        for (name, result) in self.install(&picks)? {
            match result {
                Ok(()) => added.skills.push(name),
                Err(error) => added.failed.push((name, error)),
            }
        }
        if added.skills.is_empty() {
            return Ok(added);
        }
        added.action = Some(self.history().note(
            self.library(),
            Deed {
                agents: agents.to_vec(),
                ..Deed::new(Did::Added, added.skills.clone())
            },
        ));
        if agents.is_empty() {
            return Ok(added);
        }
        let request = Request {
            skills: added.skills.clone(),
            agents: agents.to_vec(),
            want: Want::Present,
            how: self.settings()?.how(),
            replace: false,
            shared: false,
        };
        let mut plan = plan(&self.survey(None)?, &request);
        added.kept = plan.skip_conflicts();
        added.given = self.deployer().apply(plan)?;
        Ok(added)
    }

    /// Searches skills.sh, most installed first.
    ///
    /// # Errors
    /// When skills.sh cannot be reached or understood.
    pub fn search(&self, words: &str) -> Result<Vec<Find>, SourcesError> {
        let listings = self.skills_sh().search(words, SEARCH_RESULTS)?;
        Ok(listings.into_iter().filter_map(Find::listed).collect())
    }

    fn look(&self, places: Vec<(String, Result<Origin, ParseError>)>, cancel: &Cancel) -> Finds {
        let mut finds = Finds::default();
        let (mut typed, mut origins) = (Vec::new(), Vec::new());
        for (line, origin) in places {
            match origin {
                Ok(origin) if origins.contains(&origin) => {}
                Ok(origin) => {
                    typed.push(line);
                    origins.push(origin);
                }
                Err(error) => finds.problems.push((line, error.into())),
            }
        }
        let fetched = self.fetcher().fetch_all(&origins, cancel);
        for ((line, origin), fetched) in typed.into_iter().zip(&origins).zip(fetched) {
            let fetched = match fetched {
                Ok(fetched) => Arc::new(fetched),
                Err(error) => {
                    finds.problems.push((line, error));
                    continue;
                }
            };
            for refused in &fetched.refused {
                let error = SourcesError::EscapingLink {
                    skill: refused.subpath.clone(),
                    link: refused.link.clone(),
                };
                finds.problems.push((line.clone(), error));
            }
            let from = place_name(origin);
            for (at, found) in fetched.skills.iter().enumerate() {
                let Ok(name) = SkillName::from_title(&found.name) else {
                    let error = SourcesError::NoSkill(found.name.clone());
                    finds.problems.push((line.clone(), error));
                    continue;
                };
                finds.skills.push(Find {
                    name,
                    about: found.manifest.description.clone(),
                    from: from.clone(),
                    place: Place::Here(Arc::clone(&fetched), at),
                });
            }
        }
        finds
    }
}

fn on_shelf(shelf: Shelf, mut listings: Vec<Listing>) -> Vec<Find> {
    match shelf {
        Shelf::ThisWeek => {
            listings.sort_by_key(|listing| Reverse(listing.weekly));
            listings.truncate(THIS_WEEK);
        }
        Shelf::Official => listings.retain(|listing| listing.official),
        Shelf::Popular | Shelf::Topic(_) => {}
    }
    listings.into_iter().filter_map(Find::listed).collect()
}

impl Find {
    /// `None` for one that could not be added: a website's own, or one with an unusable name.
    fn listed(listing: Listing) -> Option<Self> {
        listing.origin().ok()?;
        Some(Self {
            name: SkillName::from_title(&listing.skill).ok()?,
            about: listing.about.clone(),
            from: listing.source.clone(),
            place: Place::Listed(listing),
        })
    }
}

/// A line that is not a place is a typing mistake among others that are, and words to search
/// for when there are no others.
pub(crate) fn understand(text: &str, home: &Path) -> Asked {
    let places: Vec<_> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| (line.to_owned(), Origin::parse(line, home)))
        .collect();
    if places
        .iter()
        .all(|(_, origin)| matches!(origin, Err(ParseError::Unrecognised(_))))
    {
        let words: Vec<String> = places.into_iter().map(|(line, _)| line).collect();
        return Asked::Words(words.join(" "));
    }
    Asked::Places(places)
}

fn place_name(origin: &Origin) -> String {
    match origin {
        Origin::Folder(path) => path.display().to_string(),
        Origin::Git(remote) => short(remote.url()),
    }
}

/// A repository the way people write it: "anthropics/skills".
pub(crate) fn short(url: &str) -> String {
    let url = url.strip_prefix("https://").unwrap_or(url);
    let url = url.strip_prefix("github.com/").unwrap_or(url);
    url.strip_suffix(".git").unwrap_or(url).to_owned()
}
