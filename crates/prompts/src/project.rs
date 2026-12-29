//! The instruction files inside one project.

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use am_agents::{Agent, AgentKey, ProjectPrompt, Reading, Scope, project_prompts};
use am_storage::{Digest, par_map};

use crate::disk::Disk;
use crate::error::{Error, Result};
use crate::sync::Prompts;
use crate::undo::Undo;

/// What one agent reads in a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentLayers {
    /// Which agent.
    pub agent: AgentKey,
    /// What it reads for every project, ahead of the rest: its global file, or the one that
    /// overrides it. `None` when it has none.
    pub global: Option<Layer>,
    /// The project's files, in the order the agent combines them.
    pub files: Vec<ProjectFile>,
}

/// A file as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layer {
    /// Where it is, or would be.
    pub path: PathBuf,
    /// What it holds.
    pub disk: Disk,
}

/// One of a project's instruction files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFile {
    /// Relative to the project, with `/`. What [`Prompts::save_project_file`] takes.
    pub relative_path: String,
    /// Who it is for.
    pub scope: Scope,
    /// Whether the agent reads it.
    pub reading: Reading,
    /// Read only while the agent works on files that match its front matter.
    pub conditional: bool,
    /// The file.
    pub layer: Layer,
}

impl Prompts {
    /// What each installed and enabled agent reads in `project`. An agent that reads nothing
    /// there is left out. A file that cannot be read shows as such.
    #[must_use]
    pub fn project(&self, agents: &[Agent], project: &Path) -> Vec<AgentLayers> {
        let active: Vec<&Agent> = agents
            .iter()
            .filter(|agent| agent.installed && agent.enabled)
            .collect();
        par_map(&active, |agent| {
            layers(agent, project_prompts(&agent.key, project), project)
        })
        .into_iter()
        .flatten()
        .collect()
    }

    /// Writes one of the files that [`Prompts::project`] lists for `agent`, keeping its line
    /// endings. `seen` is the digest of the content that was edited, or `None` for a new file.
    ///
    /// # Errors
    /// [`Error::NotInProject`] for any other path, or one that leads outside the project.
    /// [`Error::Changed`] when the file is not what was seen.
    pub fn save_project_file(
        &self,
        agent: &AgentKey,
        project: &Path,
        relative_path: &str,
        text: &str,
        seen: Option<&Digest>,
    ) -> Result<Undo> {
        let listing = project_prompts(agent, project);
        self.save_listed(&listing, project, relative_path, text, seen)
    }

    pub(crate) fn save_listed(
        &self,
        listing: &[ProjectPrompt],
        project: &Path,
        relative_path: &str,
        text: &str,
        seen: Option<&Digest>,
    ) -> Result<Undo> {
        if !listing.iter().any(|file| file.path == relative_path) {
            return Err(Error::NotInProject(relative_path.to_string()));
        }
        self.transaction(|_, _| {
            let path = contained(project, relative_path)?;
            let disk = Disk::read(&path);
            disk.expect(seen, &path)?;
            let content = disk.with_its_line_endings(text).into_bytes();
            self.write_one(path, Some(content))
        })
    }
}

pub(crate) fn layers(
    agent: &Agent,
    listing: Vec<ProjectPrompt>,
    project: &Path,
) -> Option<AgentLayers> {
    if listing.is_empty() {
        return None;
    }
    let read = |path: PathBuf| Layer {
        disk: Disk::read(&path),
        path,
    };
    let global = agent.prompt.as_ref().ok().map(|file| {
        let overriding = file.override_path.clone().map(read);
        overriding
            .filter(|layer| !layer.disk.is_blank())
            .unwrap_or_else(|| read(file.path.clone()))
    });
    let files = listing
        .into_iter()
        .map(|file| {
            let layer = read(project.join(&file.path));
            ProjectFile {
                conditional: layer.disk.text().is_some_and(is_conditional),
                relative_path: file.path,
                scope: file.scope,
                reading: file.reading,
                layer,
            }
        })
        .collect();
    Some(AgentLayers {
        agent: agent.key.clone(),
        global,
        files,
    })
}

/// The real path of a file in the project, following links and refusing any that leads out.
fn contained(project: &Path, relative_path: &str) -> Result<PathBuf> {
    let refused = || Error::NotInProject(relative_path.to_string());
    let relative = Path::new(relative_path);
    let plain = relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    if !plain || relative_path.is_empty() {
        return Err(refused());
    }
    let root = fs::canonicalize(project).map_err(|e| crate::error::io("read", project, e))?;
    let mut path = root.clone();
    for part in relative.components() {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_symlink() => {
                path = fs::canonicalize(&path).map_err(|_| refused())?;
                if !path.starts_with(&root) {
                    return Err(refused());
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(crate::error::io("inspect", &path, error).into()),
        }
    }
    Ok(path)
}

/// Whether a rule's front matter limits it to some files.
pub(crate) fn is_conditional(text: &str) -> bool {
    let Some((front_matter, _)) = text
        .strip_prefix("---")
        .and_then(|rest| rest.split_once("\n---"))
    else {
        return false;
    };
    let value = |name: &str| {
        front_matter
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
            .map(str::trim)
    };
    match value("alwaysApply") {
        Some("true") => false,
        Some("false") => true,
        _ => {
            value("paths").is_some()
                || value("globs").is_some()
                || value("applyTo").is_some_and(|glob| glob.trim_matches(['"', '\'']) != "**")
        }
    }
}
