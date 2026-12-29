use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use am_storage::{
    Digest, Document, Error as StorageError, Occupant, Stamp, Timestamp, Trash, Trashed, Tree,
    occupant, par_map, stage,
};
use serde::{Deserialize, Serialize};

use crate::catalog::{Catalog, Preset, Record, Source};
use crate::error::{Error, Result};
use crate::manifest::Manifest;
use crate::name::SkillName;

/// The user's skills, on disk and in memory.
///
/// Under `root`, `library/` is what a backup holds: `library.json` and `skills/<name>/`.
/// `device/` is for this machine alone.
#[derive(Debug)]
pub struct Library {
    root: PathBuf,
    catalog: Document<Catalog>,
    index: Document<Index>,
    snapshot: Mutex<Arc<Snapshot>>,
}

/// The library at one moment. It never changes; ask the [`Library`] for a newer one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Sorted by name.
    pub skills: Vec<Skill>,
    /// In the user's order.
    pub presets: Vec<Preset>,
}

/// One skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    /// Its folder name.
    pub name: SkillName,
    /// What the user recorded about it.
    pub record: Record,
    /// What its folder holds, or `None` when the folder or its `SKILL.md` is missing.
    pub content: Option<Content>,
}

/// What a skill's folder holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Content {
    /// The name the skill gives itself, if any.
    pub title: Option<String>,
    /// The description from its `SKILL.md`, or empty.
    pub description: String,
    /// Identifies the files.
    pub digest: Digest,
    /// How many files.
    pub files: usize,
    /// Their size together.
    pub bytes: u64,
}

/// What is known about folders that have not changed since. Losing it costs one full read.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Index(BTreeMap<SkillName, Indexed>);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Indexed {
    stamp: Option<Stamp>,
    content: Content,
}

/// A skill folder waiting to enter the library. Dropping it deletes it.
#[derive(Debug)]
pub struct Staged {
    dir: PathBuf,
    content: Content,
}

/// A staged skill, and what to record about it.
#[derive(Debug)]
pub struct NewSkill {
    /// The name it gets in the library.
    pub name: SkillName,
    /// Its files.
    pub staged: Staged,
    /// Where it came from.
    pub source: Source,
}

/// A removed skill, with all that is needed to bring it back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removed {
    /// Its name.
    pub name: SkillName,
    record: Option<Record>,
    presets: Vec<(String, usize)>,
    folder: Option<Trashed>,
}

impl Removed {
    /// Its files in the trash, or `None` when only a record of it was left.
    #[must_use]
    pub fn folder(&self) -> Option<&Trashed> {
        self.folder.as_ref()
    }
}

impl Content {
    fn new(manifest: Manifest, tree: &Tree, digest: Digest) -> Self {
        Self {
            title: manifest.name,
            description: manifest.description.unwrap_or_default(),
            digest,
            files: tree.entries.len(),
            bytes: tree.bytes(),
        }
    }
}

impl Snapshot {
    /// The skill of that name.
    #[must_use]
    pub fn skill(&self, name: &SkillName) -> Option<&Skill> {
        self.skills
            .binary_search_by(|skill| skill.name.cmp(name))
            .ok()
            .and_then(|index| self.skills.get(index))
    }
}

impl Staged {
    /// The folder, to look into before it enters the library. Do not change it.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Identifies the files, as [`Content::digest`] will once they are in the library.
    #[must_use]
    pub fn digest(&self) -> &Digest {
        &self.content.digest
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.dir).ok();
    }
}

impl Library {
    /// Opens the library under `root`, which is created when first written to.
    ///
    /// # Errors
    /// When the catalog is damaged or a skill cannot be read.
    pub fn open(root: &Path) -> Result<Self> {
        let index = root.join("device/index.json");
        let index = match Document::open(index.clone()) {
            Err(StorageError::Damaged { .. }) => {
                fs::remove_file(&index).map_err(|source| StorageError::Io {
                    action: "remove",
                    path: index.clone(),
                    source,
                })?;
                Document::open(index)?
            }
            result => result?,
        };
        let library = Self {
            root: root.to_path_buf(),
            catalog: Document::open(root.join("library/library.json"))?,
            index,
            snapshot: Mutex::default(),
        };
        library.refresh()?;
        Ok(library)
    }

    /// The library as last read. This only copies a pointer.
    #[must_use]
    pub fn snapshot(&self) -> Arc<Snapshot> {
        Arc::clone(&self.snapshot.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Looks for changes made outside this process. Only folders that changed are read.
    /// Returns the previous snapshot itself when nothing did.
    ///
    /// # Errors
    /// When the library cannot be read. The last snapshot stays.
    pub fn refresh(&self) -> Result<Arc<Snapshot>> {
        let mut snapshot = self.snapshot.lock().unwrap_or_else(PoisonError::into_inner);
        let names = self.folders()?;
        let index = self.index.read()?;
        let read = par_map(&names, |name| self.read_skill(name, index.0.get(name)));
        let mut fresh = Index::default();
        for (name, indexed) in names.into_iter().zip(read) {
            if let Some(indexed) = indexed? {
                fresh.0.insert(name, indexed);
            }
        }
        self.publish(&mut snapshot, &index, fresh)
    }

    /// Adds skills. One that cannot be added does not hold back the others.
    ///
    /// # Errors
    /// The outer one when the catalog cannot be saved. The inner ones are [`Error::Exists`],
    /// in the order given.
    pub fn add(&self, new: Vec<NewSkill>) -> Result<Vec<Result<SkillName>>> {
        let mut contents = Vec::new();
        let results = self.catalog.update(|catalog| {
            let mut taken: BTreeMap<String, SkillName> = self
                .folders()?
                .into_iter()
                .map(|name| (name.folded(), name))
                .collect();
            Ok::<_, Error>(
                new.into_iter()
                    .map(|new| {
                        if let Some(name) = taken.get(&new.name.folded()) {
                            return Err(Error::Exists(name.clone()));
                        }
                        self.move_in(&new)?;
                        let now = Timestamp::now();
                        let record = catalog.skills.entry(new.name.clone()).or_default();
                        record.source = new.source;
                        record.added_at = now;
                        record.updated_at = now;
                        taken.insert(new.name.folded(), new.name.clone());
                        contents.push((new.name.clone(), Some(new.staged.content.clone())));
                        Ok(new.name)
                    })
                    .collect::<Vec<_>>(),
            )
        })?;
        self.record(contents)?;
        Ok(results)
    }

    /// Replaces the files of skills, keeping their tags, notes and presets. The old files go
    /// to the trash. One that cannot be replaced does not hold back the others.
    ///
    /// # Errors
    /// The outer one when the catalog cannot be saved. The inner ones are [`Error::NoSkill`],
    /// in the order given. The old files are then still in place.
    pub fn replace(&self, new: Vec<NewSkill>) -> Result<Vec<Result<Trashed>>> {
        let mut contents = Vec::new();
        let results = self.catalog.update(|catalog| {
            Ok::<_, Error>(
                new.into_iter()
                    .map(|new| {
                        let trashed = self.swap(&new)?;
                        let record = catalog.skills.entry(new.name.clone()).or_default();
                        record.source = new.source;
                        record.updated_at = Timestamp::now();
                        contents.push((new.name, Some(new.staged.content.clone())));
                        Ok(trashed)
                    })
                    .collect::<Vec<_>>(),
            )
        })?;
        self.record(contents)?;
        Ok(results)
    }

    /// Moves skills to the trash and takes them out of every preset. It does not touch what
    /// was deployed to agents, so undeploy first.
    ///
    /// # Errors
    /// [`Error::NoSkill`] when one does not exist, or when a folder cannot be moved. Nothing
    /// is removed then.
    pub fn remove(&self, names: &[SkillName]) -> Result<Vec<Removed>> {
        let removed = self.catalog.update(|catalog| {
            for name in names {
                let gone = occupant(&self.skill_dir(name))? == Occupant::Absent;
                if gone && !catalog.skills.contains_key(name) {
                    return Err(Error::NoSkill(name.clone()));
                }
            }
            let folders = self.take_folders(names)?;
            Ok(names
                .iter()
                .zip(folders)
                .map(|(name, folder)| {
                    let mut presets = Vec::new();
                    for preset in &mut catalog.presets {
                        if let Some(at) = preset.skills.iter().position(|skill| skill == name) {
                            preset.skills.remove(at);
                            presets.push((preset.name.clone(), at));
                        }
                    }
                    Removed {
                        name: name.clone(),
                        record: catalog.skills.remove(name),
                        presets,
                        folder,
                    }
                })
                .collect::<Vec<_>>())
        })?;
        self.record(names.iter().map(|name| (name.clone(), None)).collect())?;
        Ok(removed)
    }

    /// Brings a removed skill back, with its tags, note and presets.
    ///
    /// # Errors
    /// [`Error::Exists`] when the library has one of that name again.
    pub fn restore(&self, removed: &Removed) -> Result<()> {
        self.catalog.update(|catalog| {
            if occupant(&self.skill_dir(&removed.name))? != Occupant::Absent {
                return Err(Error::Exists(removed.name.clone()));
            }
            if let Some(folder) = &removed.folder {
                self.trash().restore(&folder.id)?;
            }
            if let Some(record) = &removed.record {
                catalog.skills.insert(removed.name.clone(), record.clone());
            }
            for (name, at) in &removed.presets {
                if let Some(preset) = catalog.presets.iter_mut().find(|p| p.name == *name) {
                    let at = (*at).min(preset.skills.len());
                    preset.skills.insert(at, removed.name.clone());
                }
            }
            Ok(())
        })?;
        let indexed = self.read_skill(&removed.name, None)?;
        self.record(vec![(
            removed.name.clone(),
            indexed.map(|indexed| indexed.content),
        )])
    }

    /// Changes tags, notes, sources and presets, all at once or not at all.
    ///
    /// # Errors
    /// What `change` returns, or [`Error::PresetName`].
    pub fn edit<R, E: From<Error>>(
        &self,
        change: impl FnOnce(&mut Catalog) -> Result<R, E>,
    ) -> Result<R, E> {
        let result = self.catalog.update(|catalog| {
            let result = change(catalog).map_err(Failure::Change)?;
            catalog.check().map_err(Failure::Library)?;
            Ok(result)
        });
        let result = result.map_err(|failure| match failure {
            Failure::Change(error) => error,
            Failure::Library(error) => error.into(),
        })?;
        self.record(Vec::new())?;
        Ok(result)
    }

    /// Runs `work` while no other process or thread can change the library, for work on the
    /// files themselves, such as a git merge. Reads everything again afterwards.
    ///
    /// # Errors
    /// What `work` returns, or the failure to read the result.
    pub fn exclusively<R, E: From<Error>>(
        &self,
        work: impl FnOnce(&mut Catalog) -> Result<R, E>,
    ) -> Result<R, E> {
        let result = self.edit(work);
        self.refresh()?;
        result
    }

    /// Copies a folder next to the library, ready for [`Library::add`]. This is the slow part
    /// and needs no lock, so do it for several skills at a time.
    ///
    /// # Errors
    /// [`Error::NotASkill`], or when copying fails.
    pub fn stage(&self, from: &Path) -> Result<Staged> {
        let Some(manifest) = Manifest::read(from)? else {
            return Err(Error::NotASkill(from.to_path_buf()));
        };
        let tree = Tree::read(from)?;
        let (dir, digest) = stage(from, &self.root.join("device/staging"))?;
        Ok(Staged {
            dir,
            content: Content::new(manifest, &tree, digest),
        })
    }

    /// Where the files of a skill are.
    #[must_use]
    pub fn skill_dir(&self, name: &SkillName) -> PathBuf {
        self.skills_dir().join(name)
    }

    /// The folder that has a folder for each skill.
    #[must_use]
    pub fn skills_dir(&self) -> PathBuf {
        self.backup_dir().join("skills")
    }

    /// The folder that belongs in a backup.
    #[must_use]
    pub fn backup_dir(&self) -> PathBuf {
        self.root.join("library")
    }

    /// The folder for what concerns this machine alone.
    #[must_use]
    pub fn device_dir(&self) -> PathBuf {
        self.root.join("device")
    }

    /// Where removed files go.
    #[must_use]
    pub fn trash(&self) -> Trash {
        Trash::new(self.root.join("device/trash"))
    }

    fn take_folders(&self, names: &[SkillName]) -> Result<Vec<Option<Trashed>>> {
        let mut taken: Vec<Option<Trashed>> = Vec::with_capacity(names.len());
        for name in names {
            let dir = self.skill_dir(name);
            let result = occupant(&dir).and_then(|occupant| {
                (occupant != Occupant::Absent)
                    .then(|| self.trash().take(&dir))
                    .transpose()
            });
            match result {
                Ok(folder) => taken.push(folder),
                Err(error) => {
                    for folder in taken.iter().flatten() {
                        self.trash().restore(&folder.id)?;
                    }
                    return Err(error.into());
                }
            }
        }
        Ok(taken)
    }

    fn swap(&self, new: &NewSkill) -> Result<Trashed> {
        let dir = self.skill_dir(&new.name);
        if occupant(&dir)? == Occupant::Absent {
            return Err(Error::NoSkill(new.name.clone()));
        }
        let trash = self.trash();
        let trashed = trash.take(&dir)?;
        if let Err(error) = self.move_in(new) {
            trash.restore(&trashed.id)?;
            return Err(error);
        }
        Ok(trashed)
    }

    fn move_in(&self, new: &NewSkill) -> Result<()> {
        let to = self.skill_dir(&new.name);
        fs::create_dir_all(self.skills_dir())
            .and_then(|()| fs::rename(&new.staged.dir, &to))
            .map_err(|source| StorageError::Io {
                action: "move into place",
                path: to,
                source,
            })?;
        Ok(())
    }

    fn folders(&self) -> Result<Vec<SkillName>> {
        let dir = self.skills_dir();
        let failed = |source| StorageError::Io {
            action: "list",
            path: dir.clone(),
            source,
        };
        let items = match fs::read_dir(&dir) {
            Ok(items) => items,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(failed(error).into()),
        };
        let mut names = Vec::new();
        for item in items {
            let name = item.map_err(failed)?.file_name();
            names.extend(name.to_str().and_then(|name| SkillName::new(name).ok()));
        }
        names.sort_unstable();
        Ok(names)
    }

    fn read_skill(&self, name: &SkillName, known: Option<&Indexed>) -> Result<Option<Indexed>> {
        let dir = self.skill_dir(name);
        match fs::metadata(&dir) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Ok(None),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(StorageError::Io {
                    action: "inspect",
                    path: dir,
                    source,
                }
                .into());
            }
        }
        let tree = Tree::read(&dir)?;
        let stamp = tree.stamp();
        if let Some(known) = known
            && stamp.is_some()
            && known.stamp == stamp
        {
            return Ok(Some(known.clone()));
        }
        let Some(manifest) = Manifest::read(&dir)? else {
            return Ok(None);
        };
        Ok(Some(Indexed {
            stamp,
            content: Content::new(manifest, &tree, tree.digest(&dir)?),
        }))
    }

    /// Publishes a change made here without looking at any folder. The next refresh reads the
    /// changed ones again, because they have no stamp.
    fn record(&self, contents: Vec<(SkillName, Option<Content>)>) -> Result<()> {
        let mut snapshot = self.snapshot.lock().unwrap_or_else(PoisonError::into_inner);
        let index = self.index.read()?;
        let mut fresh = Index::clone(&index);
        for (name, content) in contents {
            match content {
                Some(content) => fresh.0.insert(
                    name,
                    Indexed {
                        stamp: None,
                        content,
                    },
                ),
                None => fresh.0.remove(&name),
            };
        }
        self.publish(&mut snapshot, &index, fresh)?;
        Ok(())
    }

    fn publish(
        &self,
        snapshot: &mut Arc<Snapshot>,
        before: &Index,
        fresh: Index,
    ) -> Result<Arc<Snapshot>> {
        if *before != fresh {
            self.index.update(|index| {
                index.clone_from(&fresh);
                Ok::<_, Error>(())
            })?;
        }
        let catalog = self.catalog.read()?;
        let mut contents = fresh.0;
        let mut skills: Vec<Skill> = catalog
            .skills
            .iter()
            .map(|(name, record)| Skill {
                name: name.clone(),
                record: record.clone(),
                content: contents.remove(name).map(|indexed| indexed.content),
            })
            .collect();
        skills.extend(contents.into_iter().map(|(name, indexed)| Skill {
            name,
            record: Record::default(),
            content: Some(indexed.content),
        }));
        skills.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        let next = Snapshot {
            skills,
            presets: catalog.presets.clone(),
        };
        if **snapshot != next {
            *snapshot = Arc::new(next);
        }
        Ok(Arc::clone(snapshot))
    }
}

enum Failure<E> {
    Change(E),
    Library(Error),
}

impl<E> From<StorageError> for Failure<E> {
    fn from(error: StorageError) -> Self {
        Self::Library(error.into())
    }
}
