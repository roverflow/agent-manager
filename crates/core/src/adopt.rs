use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use am_agents::AgentKey;
use am_deploy::{Error as DeployError, Folder, How, Report, Request, State, Survey, Want, plan};
use am_library::{Error as LibraryError, NewSkill, SkillName, Source};
use am_storage::{Digest, Trashed, Tree, par_map};

use crate::app::App;
use crate::error::{Error, Result};
use crate::history::{ActionId, Deed, Did};
use crate::overview::importable;

/// What became of the skills to adopt.
#[derive(Debug, Default)]
pub struct Adopted {
    /// The skills the library has now, each once.
    pub skills: Vec<SkillName>,
    /// The paths left as they were, and why. [`LibraryError::Exists`] means that the library
    /// has a different skill of that name.
    pub skipped: Vec<(PathBuf, Error)>,
    /// What happened in the agents' folders. The originals are in the trash.
    pub replaced: Vec<Report>,
    /// For [`App::undo`], unless the library got nothing new.
    pub action: Option<ActionId>,
}

struct Pick<'a> {
    folder: &'a Folder,
    entry: PathBuf,
    name: SkillName,
    from: &'a Path,
    nested: bool,
}

impl App {
    /// Brings skills that are in agents' folders into the library and deploys them from
    /// there. `entries` are paths of [`State::Foreign`] entries in `survey`.
    ///
    /// The same skill in several folders is added once. A skill inside a category stays where
    /// it is, because the agent would otherwise see it twice.
    ///
    /// # Errors
    /// When the library or the records of copies cannot be saved.
    pub fn adopt(&self, survey: &Survey, entries: &[PathBuf]) -> Result<Adopted> {
        let mut adopted = Adopted::default();
        let mut picks = Vec::new();
        for entry in entries {
            match pick(survey, entry) {
                Ok(pick) => picks.push(pick),
                Err(error) => adopted.skipped.push((entry.clone(), error)),
            }
        }
        let mut new = BTreeSet::new();
        let snapshot = self.library().refresh()?;
        let work: Vec<_> = picks
            .iter()
            .map(|pick| {
                let add = snapshot.skill(&pick.name).is_none() && new.insert(pick.name.folded());
                (pick, add)
            })
            .collect();
        let read = par_map(&work, |(pick, add)| -> Result<(Digest, Option<NewSkill>)> {
            if !add {
                return Ok((Tree::read(pick.from)?.digest(pick.from)?, None));
            }
            let staged = self.library().stage(pick.from)?;
            let new = NewSkill {
                name: pick.name.clone(),
                source: Source::Local,
                staged,
            };
            Ok((new.staged.digest().clone(), Some(new)))
        });

        let (mut news, mut same) = (Vec::new(), Vec::new());
        for (pick, read) in picks.iter().zip(read) {
            match read {
                Ok((digest, staged)) => {
                    news.extend(staged);
                    same.push((pick, digest));
                }
                Err(error) => adopted.skipped.push((pick.entry.clone(), error)),
            }
        }
        let how = self.settings()?.how();
        let (mut new, mut failed) = (Vec::new(), BTreeMap::new());
        let names: Vec<SkillName> = news.iter().map(|new| new.name.clone()).collect();
        for (name, result) in names.into_iter().zip(self.library().add(news)?) {
            match result {
                Ok(name) => new.push(name),
                Err(LibraryError::Exists(_)) => {}
                Err(error) => {
                    failed.insert(name, error);
                }
            }
        }
        same.retain(|(pick, _)| {
            let error = failed.remove(&pick.name);
            let kept = error.is_none();
            adopted
                .skipped
                .extend(error.map(|error| (pick.entry.clone(), error.into())));
            kept
        });

        let compared = par_map(&same, |(pick, digest)| -> Result<bool> {
            let dir = self.library().skill_dir(&pick.name);
            Ok(Tree::read(&dir)?.digest(&dir)? == *digest)
        });
        let mut skills = BTreeSet::new();
        let mut links: BTreeMap<&Path, (AgentKey, Vec<_>)> = BTreeMap::new();
        for ((pick, digest), compared) in same.into_iter().zip(compared) {
            let different = || LibraryError::Exists(pick.name.clone()).into();
            if let Err(error) = compared.and_then(|same| same.then_some(()).ok_or_else(different)) {
                adopted.skipped.push((pick.entry.clone(), error));
                continue;
            }
            skills.insert(pick.name.clone());
            if let Some(writer) = pick.folder.place.writers().first()
                && !pick.nested
            {
                links
                    .entry(&pick.folder.place.dir)
                    .or_insert_with(|| (writer.clone(), Vec::new()))
                    .1
                    .push((pick.name.clone(), digest));
            }
        }
        adopted.skills = skills.into_iter().collect();
        for (dir, (agent, skills)) in links {
            match self.replace_foreign(survey, dir, agent, skills, how) {
                Ok(report) => adopted.replaced.push(report),
                Err(DeployError::Save { source, report }) => {
                    adopted.replaced.push(report);
                    let records = self.library().device_dir();
                    adopted
                        .skipped
                        .push((records, DeployError::from(source).into()));
                }
                Err(error) => adopted.skipped.push((dir.to_path_buf(), error.into())),
            }
        }
        if !new.is_empty() {
            let deed = Deed::with_originals(Did::Imported, new, originals(&adopted));
            adopted.action = Some(self.history().note(self.library(), deed));
        }
        Ok(adopted)
    }

    /// [`App::adopt`] for every skill that agents in use have, unless the library has it. The
    /// count is [`crate::Overview::importable`].
    ///
    /// # Errors
    /// As for [`App::adopt`], or when the settings cannot be read.
    pub fn adopt_all(&self) -> Result<Adopted> {
        let library = self.library().refresh()?;
        let survey = self.survey(None)?;
        let entries: Vec<PathBuf> = importable(&survey, &library)
            .map(|(path, _)| path)
            .collect();
        self.adopt(&survey, &entries)
    }

    fn replace_foreign(
        &self,
        survey: &Survey,
        dir: &Path,
        agent: AgentKey,
        skills: Vec<(SkillName, Digest)>,
        how: How,
    ) -> Result<Report, DeployError> {
        let mut plan = plan(
            survey,
            &Request {
                skills: skills.iter().map(|(name, _)| name.clone()).collect(),
                agents: vec![agent],
                want: Want::Present,
                how,
                replace: true,
                shared: false,
            },
        );
        for (name, digest) in skills {
            plan.expect(&dir.join(&name), digest);
        }
        self.deployer().apply(plan)
    }
}

fn originals(adopted: &Adopted) -> impl Iterator<Item = Trashed> {
    let items = adopted.replaced.iter().flat_map(|report| &report.items);
    items.filter_map(|item| item.trashed.clone())
}

fn pick<'a>(survey: &'a Survey, entry: &Path) -> Result<Pick<'a>> {
    survey
        .folders()
        .iter()
        .find_map(|folder| {
            let relative = entry.strip_prefix(&folder.place.dir).ok()?;
            let State::Foreign { path, nested, .. } = folder.get(relative)? else {
                return None;
            };
            let name = relative.file_name()?.to_str()?;
            Some(SkillName::new(name).map(|name| Pick {
                folder,
                entry: entry.to_path_buf(),
                name,
                from: path,
                nested: *nested,
            }))
        })
        .ok_or_else(|| Error::NotForeign(entry.to_path_buf()))?
        .map_err(Error::from)
}
