use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::Hash;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use am_agents::{Agent, AgentKey};
use am_library::{MANIFEST, Manifest, SkillName};
use am_storage::{Digest, Occupant, par_map, par_map_large};

use crate::places::{places, resolve};
use crate::{Deployer, Error, Ledger, Place, Result, io};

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
        let links = Links::new(&self.skills);
        let scans = par_map_large(&places, |place| {
            if place.dir.starts_with(&self.skills) {
                return Err(Error::Overlap(place.dir.clone()));
            }
            let mut folder = Folder {
                place: place.clone(),
                entries: HashMap::new(),
            };
            folder.scan(Path::new(""), 0, &links, &ledger)?;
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
            has_manifest(&dir)?
                .then(|| self.digests.of(&dir))
                .transpose()
        });
        let current: HashMap<_, _> = sources
            .into_iter()
            .zip(current.into_iter().map(|result| result.map_err(Arc::new)))
            .collect();
        let compared = par_map(&copies, |(_, path, record, _)| {
            let original = current[&record.skill].as_ref().map_err(Arc::clone)?;
            let content = self.digests.of(path).map_err(Arc::new)?;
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
        links: &Links,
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
                let state = match links.state(&target)? {
                    None => foreign(&path, depth)?,
                    state => state,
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
                        self.scan(&relative, depth + 1, links, ledger)?;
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

/// Where links lead, during one survey. Many agents link to the same skills in the same folder,
/// and each look at a file is slow on Windows.
struct Links<'a> {
    skills: &'a Path,
    parents: Mutex<HashMap<PathBuf, bool>>,
    manifests: Mutex<HashMap<SkillName, bool>>,
}

impl<'a> Links<'a> {
    fn new(skills: &'a Path) -> Self {
        Self {
            skills,
            parents: Mutex::default(),
            manifests: Mutex::default(),
        }
    }

    /// What a link to `target` is, or `None` when that is not in the library.
    fn state(&self, target: &Path) -> Result<Option<State>> {
        let Some(parent) = target.parent() else {
            return Ok(None);
        };
        if !once(&self.parents, parent, || is_library(parent, self.skills))? {
            return Ok(None);
        }
        let Some(skill) = skill_name(target) else {
            return Ok(None);
        };
        let present = once(&self.manifests, &skill, || has_manifest(target))?;
        Ok(Some(if present {
            State::Linked(skill)
        } else {
            State::Broken(skill)
        }))
    }
}

/// The answer for `key`, asked for only the first time. A failure is not remembered.
fn once<Q, K>(
    known: &Mutex<HashMap<K, bool>>,
    key: &Q,
    ask: impl FnOnce() -> Result<bool>,
) -> Result<bool>
where
    Q: ToOwned<Owned = K> + Eq + Hash + ?Sized,
    K: Borrow<Q> + Eq + Hash,
{
    let known = || known.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(answer) = known().get(key) {
        return Ok(*answer);
    }
    let answer = ask()?;
    known().insert(key.to_owned(), answer);
    Ok(answer)
}

pub(crate) fn linked_skill(target: &Path, skills: &Path) -> Result<Option<SkillName>> {
    match target.parent() {
        Some(parent) if is_library(parent, skills)? => Ok(skill_name(target)),
        _ => Ok(None),
    }
}

fn skill_name(path: &Path) -> Option<SkillName> {
    SkillName::new(path.file_name()?.to_str()?).ok()
}

fn is_library(dir: &Path, skills: &Path) -> Result<bool> {
    if dir == skills {
        return Ok(true);
    }
    match fs::canonicalize(dir) {
        Ok(real) => Ok(real == skills),
        Err(error) if error.kind() == ErrorKind::NotFound => match resolve(dir) {
            Ok(real) => Ok(real == skills),
            Err(Error::Storage(am_storage::Error::Io { source, .. }))
                if matches!(
                    source.kind(),
                    ErrorKind::NotFound | ErrorKind::NotADirectory
                ) =>
            {
                Ok(false)
            }
            Err(error) => Err(error),
        },
        Err(error) if error.kind() == ErrorKind::NotADirectory => Ok(false),
        Err(error) => Err(io(dir, error)),
    }
}

pub(crate) fn has_manifest(dir: &Path) -> Result<bool> {
    let path = dir.join(MANIFEST);
    match fs::metadata(&path) {
        Ok(meta) => Ok(meta.is_file()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Manifest::read(dir)?.is_some()),
        Err(error) => Err(io(&path, error)),
    }
}
