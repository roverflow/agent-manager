use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use am_agents::AgentKey;
use am_deploy::Withdrawn;
use am_library::{Library, SkillName, Snapshot};
use am_storage::{
    Document, Error as StorageError, Occupant, Timestamp, Trash, Trashed, occupant, write_atomic,
};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::error::{Error, Result};
use crate::remove::Removal;

/// How many actions are remembered.
const KEPT: usize = 500;

/// Tells one action from every other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ActionId(pub u64);

/// Something that was done to the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Past {
    /// Which action, for [`App::undo`].
    pub id: ActionId,
    /// When it was done.
    pub at: Timestamp,
    /// What was done.
    pub did: Did,
    /// The skills it was done to.
    pub skills: Vec<SkillName>,
    /// The agents that got the skills, or no longer have them.
    pub agents: Vec<AgentKey>,
    /// How many of the skills [`App::undo`] would still do something about.
    pub undoable: usize,
}

/// The kinds of action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Did {
    /// Added from a repository or folder.
    Added,
    /// Moved in from agents' folders.
    Imported,
    /// Moved to the trash.
    Removed,
    /// Brought back from the trash.
    PutBack,
    /// Given the newest files from their source.
    Updated,
    /// Given to agents.
    Given,
    /// Taken from agents. The library kept them.
    Taken,
}

impl Undo {
    pub(crate) fn new(did: Did) -> Self {
        Self {
            did,
            skills: Vec::new(),
            failed: Vec::new(),
            missing: Vec::new(),
            unreadable: Vec::new(),
        }
    }
}

/// What [`App::undo`] did.
#[derive(Debug)]
pub struct Undo {
    /// What it came down to: [`Did::Removed`] for an addition, [`Did::PutBack`] for a
    /// removal, and [`Did::Given`] and [`Did::Taken`] for each other.
    pub did: Did,
    /// The skills it was done to.
    pub skills: Vec<SkillName>,
    /// The skills left as they were, and why.
    pub failed: Vec<(SkillName, Error)>,
    /// What did not get back to where it was in agents' folders.
    pub missing: Vec<(PathBuf, Error)>,
    /// Agents' folders that could not be read. Links may be left there.
    pub unreadable: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    id: ActionId,
    at: Timestamp,
    did: Did,
    /// The skills, and when each came into the library. Another skill that got the name later
    /// has another time.
    skills: Vec<(SkillName, Timestamp)>,
    #[serde(default)]
    agents: Vec<AgentKey>,
    /// What agents had before, now in the trash.
    #[serde(default)]
    originals: Vec<Trashed>,
    #[serde(default)]
    removal: Option<Removal>,
    /// Where agents got the skills, for [`Did::Given`].
    #[serde(default)]
    given: Vec<(SkillName, PathBuf)>,
    /// What agents lost, for [`Did::Taken`].
    #[serde(default)]
    withdrawn: Vec<Withdrawn>,
}

/// An [`Entry`] to be written down.
pub(crate) struct Deed {
    pub(crate) did: Did,
    pub(crate) skills: Vec<SkillName>,
    pub(crate) agents: Vec<AgentKey>,
    pub(crate) originals: Vec<Trashed>,
    pub(crate) removal: Option<Removal>,
    pub(crate) given: Vec<(SkillName, PathBuf)>,
    pub(crate) withdrawn: Vec<Withdrawn>,
}

impl Deed {
    pub(crate) fn new(did: Did, skills: Vec<SkillName>) -> Self {
        Self {
            did,
            skills,
            agents: Vec::new(),
            originals: Vec::new(),
            removal: None,
            given: Vec::new(),
            withdrawn: Vec::new(),
        }
    }

    pub(crate) fn with_originals(
        did: Did,
        skills: Vec<SkillName>,
        originals: impl IntoIterator<Item = Trashed>,
    ) -> Self {
        let originals = originals
            .into_iter()
            .filter(|old| {
                old.origin
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| skills.iter().any(|one| one.as_str() == name))
            })
            .collect();
        Self {
            originals,
            ..Self::new(did, skills)
        }
    }
}

#[derive(Debug)]
pub(crate) struct History {
    saved: Document<Vec<Entry>>,
    /// What could not be saved. It is tried again with the next action.
    unsaved: Mutex<Vec<Entry>>,
}

impl History {
    /// A damaged file is set aside, because nothing else needs it.
    pub(crate) fn open(dir: &Path) -> Result<Self> {
        let path = dir.join("history.json");
        let saved = match Document::open(path.clone()) {
            Err(StorageError::Damaged { .. }) => {
                let read = |source| StorageError::Io {
                    action: "read",
                    path: path.clone(),
                    source,
                };
                let damaged = std::fs::read(&path).map_err(read)?;
                write_atomic(&dir.join("history.damaged.json"), &damaged)?;
                write_atomic(&path, b"[]\n")?;
                Document::open(path)?
            }
            result => result?,
        };
        Ok(Self {
            saved,
            unsaved: Mutex::default(),
        })
    }

    /// Writes down what was done. That it could not be saved does not undo it, so the action
    /// is then kept in memory.
    pub(crate) fn note(&self, library: &Library, deed: Deed) -> ActionId {
        let mut unsaved = self.unsaved.lock().unwrap_or_else(PoisonError::into_inner);
        let snapshot = library.snapshot();
        let at = Timestamp::now();
        let added = |name: &SkillName| snapshot.skill(name).map_or(at, |s| s.record.added_at);
        let mut entry = Entry {
            id: ActionId(at.0),
            at,
            did: deed.did,
            skills: deed
                .skills
                .into_iter()
                .map(|name| {
                    let added = added(&name);
                    (name, added)
                })
                .collect(),
            agents: deed.agents,
            originals: deed.originals,
            removal: deed.removal,
            given: deed.given,
            withdrawn: deed.withdrawn,
        };
        let result = self.saved.update(|entries| {
            entries.extend_from_slice(&unsaved);
            if let Some(last) = entries.iter().map(|entry| entry.id.0).max() {
                entry.id.0 = entry.id.0.max(last + 1);
            }
            entries.push(entry.clone());
            let extra = entries.len().saturating_sub(KEPT);
            entries.drain(..extra);
            Ok::<_, StorageError>(())
        });
        let id = entry.id;
        match result {
            Ok(()) => unsaved.clear(),
            Err(_) => unsaved.push(entry),
        }
        id
    }

    fn entries(&self) -> Result<Vec<Entry>> {
        let mut entries = self.saved.read()?.to_vec();
        entries.extend_from_slice(&self.unsaved.lock().unwrap_or_else(PoisonError::into_inner));
        Ok(entries)
    }

    /// Every action, newest first.
    pub(crate) fn past(&self, library: &Snapshot, trash: &Trash) -> Result<Vec<Past>> {
        let entries = self.entries()?;
        Ok(entries
            .into_iter()
            .rev()
            .map(|entry| Past {
                undoable: entry.undoable(library, trash).len(),
                id: entry.id,
                at: entry.at,
                did: entry.did,
                skills: entry.skills.into_iter().map(|(name, _)| name).collect(),
                agents: entry.agents,
            })
            .collect())
    }
}

impl Entry {
    fn undoable(&self, library: &Snapshot, trash: &Trash) -> Vec<SkillName> {
        match (self.did, &self.removal) {
            (Did::Updated | Did::PutBack, _) | (Did::Removed, None) => Vec::new(),
            (Did::Removed, Some(removal)) => removal
                .removed
                .iter()
                .filter(|one| library.skill(&one.name).is_none())
                .filter(|one| one.folder().is_none_or(|folder| trash.has(&folder.id)))
                .map(|one| one.name.clone())
                .collect(),
            (Did::Added | Did::Imported, _) => self.still_there(library),
            (Did::Given, _) => {
                let mut skills = self.still_there(library);
                skills.retain(|name| {
                    self.given.iter().any(|(skill, path)| {
                        skill == name && occupant(path).is_ok_and(|found| found != Occupant::Absent)
                    })
                });
                skills
            }
            (Did::Taken, _) => {
                let mut skills = self.still_there(library);
                skills.retain(|name| {
                    self.withdrawn.iter().any(|one| {
                        one.skill() == name
                            && one.trashed().is_none_or(|files| trash.has(&files.id))
                            && occupant(one.path()).is_ok_and(|found| found == Occupant::Absent)
                    })
                });
                skills
            }
        }
    }

    /// The skills that are in the library since before this action, or because of it.
    fn still_there(&self, library: &Snapshot) -> Vec<SkillName> {
        self.skills
            .iter()
            .filter(|(name, added)| {
                library
                    .skill(name)
                    .is_some_and(|skill| skill.record.added_at == *added)
            })
            .map(|(name, _)| name.clone())
            .collect()
    }
}

impl App {
    /// Takes back an action, as far as that is still possible: added skills go to the trash,
    /// and removed ones come back to the library and the agents that had them. What agents had
    /// before an import comes back too. What was given is taken and the other way round. Doing
    /// so is an action itself.
    ///
    /// # Errors
    /// [`Error::NothingToUndo`], or as for [`App::remove`]. Nothing has changed then.
    pub fn undo(&self, id: ActionId) -> Result<Undo> {
        let entries = self.history().entries()?;
        let entry = entries.into_iter().find(|entry| entry.id == id);
        let entry = entry.ok_or(Error::NothingToUndo)?;
        let library = self.library().refresh()?;
        let skills = entry.undoable(&library, &self.library().trash());
        if skills.is_empty() {
            return Err(Error::NothingToUndo);
        }
        match (entry.did, &entry.removal) {
            (Did::Given, _) => self.take_back(&entry.given, &skills),
            (Did::Taken, _) => self.give_back(&entry.withdrawn, &entry.agents, &skills),
            (_, Some(removal)) => Ok(self.bring_back(removal, &skills)),
            (_, None) => self.take_away(entry.originals, skills),
        }
    }

    fn bring_back(&self, removal: &Removal, skills: &[SkillName]) -> Undo {
        let undone = self.undo_remove(&removal.only(skills));
        let mut undo = Undo::new(Did::PutBack);
        for (name, result) in undone.skills {
            match result {
                Ok(()) => undo.skills.push(name),
                Err(error) => undo.failed.push((name, error)),
            }
        }
        match undone.deployed {
            Ok(report) => {
                for item in report.items {
                    if let Err(error) = item.result {
                        undo.missing.push((item.path, error.into()));
                    }
                }
            }
            Err(error) => undo
                .missing
                .push((self.library().device_dir(), error.into())),
        }
        undo
    }

    fn take_away(&self, originals: Vec<Trashed>, skills: Vec<SkillName>) -> Result<Undo> {
        let removal = self.remove(&skills, false)?;
        let names: BTreeSet<&str> = skills.iter().map(SkillName::as_str).collect();
        let trash = self.library().trash();
        let mut undo = Undo::new(Did::Removed);
        undo.unreadable = removal.unreadable;
        for original in originals {
            let name = original.origin.file_name().and_then(|name| name.to_str());
            if !name.is_some_and(|name| names.contains(name)) || !trash.has(&original.id) {
                continue;
            }
            if let Err(error) = trash.restore(&original.id) {
                undo.missing.push((original.origin, error.into()));
            }
        }
        undo.skills = skills;
        Ok(undo)
    }
}
