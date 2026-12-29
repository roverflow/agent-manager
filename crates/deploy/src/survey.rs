use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use am_agents::{Agent, AgentKey};
use am_library::{MANIFEST, Manifest, SkillName};
use am_storage::{Digest, Occupant, par_map};

use crate::places::places;
use crate::{Deployer, Error, Ledger, Place, Result, digest, io};

const MAX_DEPTH: usize = 8;

/// One reading of all requested folders, including evidence for a later apply.
#[derive(Debug)]
pub struct Survey {
    pub(crate) skills: PathBuf,
    pub(crate) ledger: Arc<Ledger>,
    folders: Vec<Folder>,
    unreadable: Vec<Unreadable>,
}

impl Survey {
    /// Successfully read folders in agent order, with aliases grouped.
    #[must_use]
    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    /// Folders omitted from [`Self::folders`]. Their contents are unknown.
    #[must_use]
    pub fn unreadable(&self) -> &[Unreadable] {
        &self.unreadable
    }
}

/// One folder that could not be surveyed, and all readers affected.
#[derive(Debug)]
pub struct Unreadable {
    /// The configured path if resolution failed, otherwise the real path.
    pub dir: PathBuf,
    /// Agents that read this folder.
    pub agents: Vec<AgentKey>,
    /// Why the folder could not be surveyed.
    pub error: Arc<Error>,
}

impl Unreadable {
    pub(crate) fn new(place: Place, error: impl Into<Arc<Error>>) -> Self {
        Self {
            dir: place.dir,
            agents: place.agents,
            error: error.into(),
        }
    }
}

/// What the agents can find at one place.
#[derive(Debug)]
pub struct Folder {
    /// Readers and location.
    pub place: Place,
    pub(crate) entries: HashMap<PathBuf, Observation>,
}

impl Folder {
    /// Skills by relative path. Ordinary files and category folders are omitted.
    pub fn entries(&self) -> impl Iterator<Item = (&Path, &State)> {
        self.entries
            .iter()
            .filter_map(|(path, entry)| Some((path.as_path(), entry.state.as_ref()?)))
    }

    /// Looks up a folder name, or a nested path relative to this place.
    #[must_use]
    pub fn get(&self, relative: &Path) -> Option<&State> {
        self.entries.get(relative)?.state.as_ref()
    }
}

/// How a skill reached the folder.
#[derive(Debug, PartialEq, Eq)]
pub enum State {
    /// The name at the other end of a library link.
    Linked(SkillName),
    /// A real folder at a recorded path.
    Copied {
        /// The original library skill.
        skill: SkillName,
        /// Its digest differs from the one written.
        edited: bool,
        /// The library no longer has the recorded content.
        outdated: bool,
    },
    /// A link into the library whose skill is gone.
    Broken(SkillName),
    /// An unrecorded skill, possibly linked from elsewhere.
    Foreign {
        /// The path to stage for adoption.
        path: PathBuf,
        /// What its own manifest says.
        manifest: Manifest,
        /// Whether the skill is inside a category.
        nested: bool,
    },
}

impl State {
    /// The library skill that is here, or `None` for one the library did not put here.
    #[must_use]
    pub fn skill(&self) -> Option<&SkillName> {
        match self {
            Self::Linked(skill) | Self::Broken(skill) | Self::Copied { skill, .. } => Some(skill),
            Self::Foreign { .. } => None,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Observation {
    pub(crate) occupant: Occupant,
    pub(crate) digest: Option<Digest>,
    pub(crate) state: Option<State>,
}

impl Deployer {
    /// Reads enabled, installed agents' global folders or their folders in a project.
    /// Each physical folder is listed once. Failures appear in [`Survey::unreadable`].
    ///
    /// # Errors
    /// When the shared copy ledger cannot be read.
    pub fn survey(&self, agents: &[Agent], project: Option<&Path>) -> Result<Survey> {
        let ledger = self.ledger.read()?;
        let mut unreadable = Vec::new();
        let places = places(agents, project, &mut unreadable);
        let scans = par_map(&places, |place| {
            if place.dir.starts_with(&self.skills) {
                return Err(Error::Overlap(place.dir.clone()));
            }
            let mut folder = Folder {
                place: place.clone(),
                entries: HashMap::new(),
            };
            folder.scan(Path::new(""), 0, &self.skills, &ledger)?;
            Ok(folder)
        });
        let mut folders = Vec::new();
        for (place, scan) in places.into_iter().zip(scans) {
            match scan {
                Ok(folder) => folders.push(folder),
                Err(error) => unreadable.push(Unreadable::new(place, error)),
            }
        }
        if !ledger.is_empty() {
            self.compare_copies(&mut folders, &ledger, &mut unreadable);
        }
        Ok(Survey {
            skills: self.skills.clone(),
            ledger,
            folders,
            unreadable,
        })
    }

    fn compare_copies(
        &self,
        folders: &mut Vec<Folder>,
        ledger: &Ledger,
        unreadable: &mut Vec<Unreadable>,
    ) {
        let mut copies = Vec::new();
        let mut sources = HashSet::new();
        for folder in folders.iter_mut() {
            for (relative, entry) in &mut folder.entries {
                if entry.occupant != Occupant::Dir || entry.state.is_some() {
                    continue;
                }
                let path = folder.place.dir.join(relative);
                if let Some(record) = ledger.get(&path) {
                    sources.insert(&record.skill);
                    copies.push((&folder.place.dir, path, record, entry));
                }
            }
        }
        let sources: Vec<_> = sources.into_iter().collect();
        let current = par_map(&sources, |skill| {
            let dir = self.skills.join(skill);
            has_manifest(&dir)?.then(|| digest(&dir)).transpose()
        });
        let current: HashMap<_, _> = sources
            .into_iter()
            .zip(current.into_iter().map(|result| result.map_err(Arc::new)))
            .collect();
        let compared = par_map(&copies, |(_, path, record, _)| {
            let original = current[&record.skill].as_ref().map_err(Arc::clone)?;
            let content = digest(path).map_err(Arc::new)?;
            Ok::<_, Arc<Error>>((content, original.as_ref() != Some(&record.digest)))
        });
        let mut failures = HashMap::new();
        for ((dir, _, record, entry), result) in copies.into_iter().zip(compared) {
            match result {
                Ok((content, outdated)) => {
                    entry.state = Some(State::Copied {
                        skill: record.skill.clone(),
                        edited: content != record.digest,
                        outdated,
                    });
                    entry.digest = Some(content);
                }
                Err(error) => {
                    failures.insert(dir.clone(), error);
                }
            }
        }
        for folder in folders.extract_if(.., |folder| failures.contains_key(&folder.place.dir)) {
            let error = Arc::clone(&failures[&folder.place.dir]);
            unreadable.push(Unreadable::new(folder.place, error));
        }
    }
}

impl Folder {
    fn scan(
        &mut self,
        relative: &Path,
        depth: usize,
        skills: &Path,
        ledger: &Ledger,
    ) -> Result<()> {
        let dir = self.place.dir.join(relative);
        let items = match fs::read_dir(&dir) {
            Err(source) if depth == 0 && source.kind() == ErrorKind::NotFound => return Ok(()),
            result => result.map_err(|source| io(&dir, source))?,
        };
        for item in items {
            let item = item.map_err(|source| io(&dir, source))?;
            let relative = relative.join(item.file_name());
            let path = item.path();
            let kind = item.file_type().map_err(|source| io(&path, source))?;
            let (occupant, state) = if kind.is_symlink() {
                let target = fs::read_link(&path).map_err(|source| io(&path, source))?;
                let target = if target.is_absolute() {
                    target
                } else {
                    dir.join(target)
                };
                let state = match linked_skill(&target, skills)? {
                    Some(skill) if has_manifest(&target)? => Some(State::Linked(skill)),
                    Some(skill) => Some(State::Broken(skill)),
                    None => foreign(&path, depth)?,
                };
                (Occupant::Link(target), state)
            } else if kind.is_dir() {
                let state = if ledger.contains_key(&path) {
                    None
                } else {
                    let state = foreign(&path, depth)?;
                    if state.is_none()
                        && self.place.nested
                        && depth < MAX_DEPTH
                        && !matches!(
                            relative.file_name().and_then(|n| n.to_str()),
                            Some(".git" | ".hub" | "node_modules")
                        )
                    {
                        self.scan(&relative, depth + 1, skills, ledger)?;
                    }
                    state
                };
                (Occupant::Dir, state)
            } else {
                (Occupant::File, None)
            };
            if depth == 0 || state.is_some() || ledger.contains_key(&path) {
                self.entries.insert(
                    relative,
                    Observation {
                        occupant,
                        state,
                        digest: None,
                    },
                );
            }
        }
        Ok(())
    }
}

fn foreign(path: &Path, depth: usize) -> Result<Option<State>> {
    Ok(Manifest::read(path)?.map(|manifest| State::Foreign {
        path: path.to_path_buf(),
        manifest,
        nested: depth > 0,
    }))
}

pub(crate) fn linked_skill(target: &Path, skills: &Path) -> Result<Option<SkillName>> {
    let (Some(parent), Some(name)) = (target.parent(), target.file_name()) else {
        return Ok(None);
    };
    if parent != skills {
        match fs::canonicalize(parent) {
            Ok(real) if real == skills => {}
            Ok(_) => return Ok(None),
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                return Ok(None);
            }
            Err(error) => return Err(io(parent, error)),
        }
    }
    Ok(name.to_str().and_then(|s| SkillName::new(s).ok()))
}

pub(crate) fn has_manifest(dir: &Path) -> Result<bool> {
    let path = dir.join(MANIFEST);
    match fs::metadata(&path) {
        Ok(meta) => Ok(meta.is_file()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Manifest::read(dir)?.is_some()),
        Err(error) => Err(io(&path, error)),
    }
}
