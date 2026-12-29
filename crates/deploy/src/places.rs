use std::fs;
use std::path::{Path, PathBuf};

use am_agents::{Agent, AgentKey};
use am_storage::{Occupant, occupant};

use crate::{Result, Unreadable, io};

/// One physical folder and the agents that read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// Resolved through the last existing ancestor.
    pub dir: PathBuf,
    /// All readers, including agents for which this is an additional folder.
    pub agents: Vec<AgentKey>,
    writers: Vec<AgentKey>,
    pub(crate) aliases: Vec<PathBuf>,
    pub(crate) nested: bool,
}

impl Place {
    /// Only these agents can request changes here.
    #[must_use]
    pub fn writers(&self) -> &[AgentKey] {
        &self.writers
    }
}

pub(crate) fn places(
    agents: &[Agent],
    project: Option<&Path>,
    unreadable: &mut Vec<Unreadable>,
) -> Vec<Place> {
    let mut configured = Vec::new();
    let mut add = |agent: &Agent, path: &Path, writable: bool| {
        let place = group(&mut configured, path);
        merge(&mut place.agents, [agent.key.clone()]);
        if writable {
            merge(&mut place.writers, [agent.key.clone()]);
        }
        place.nested |= agent.nested;
    };
    for agent in agents.iter().filter(|a| a.enabled && a.installed) {
        if let Some(project) = project {
            if let Some(relative) = &agent.project_skills_dir {
                add(agent, &project.join(relative), true);
            }
        } else {
            add(agent, &agent.skills_dir, true);
            for path in &agent.also_reads {
                add(agent, path, false);
            }
        }
    }

    let mut folders = Vec::new();
    for place in configured {
        let dir = match resolve(&place.dir) {
            Ok(dir) => dir,
            Err(error) => {
                unreadable.push(Unreadable::new(place, error));
                continue;
            }
        };
        let folder = group(&mut folders, &dir);
        merge(&mut folder.agents, place.agents);
        merge(&mut folder.writers, place.writers);
        if place.dir != dir {
            folder.aliases.push(place.dir);
        }
        folder.nested |= place.nested;
    }
    folders
}

fn group<'a>(folders: &'a mut Vec<Place>, dir: &Path) -> &'a mut Place {
    match folders.iter().position(|place| place.dir == dir) {
        Some(index) => &mut folders[index],
        None => folders.push_mut(Place {
            dir: dir.to_path_buf(),
            agents: Vec::new(),
            writers: Vec::new(),
            aliases: Vec::new(),
            nested: false,
        }),
    }
}

fn merge<T: Eq>(items: &mut Vec<T>, more: impl IntoIterator<Item = T>) {
    for item in more {
        if !items.contains(&item) {
            items.push(item);
        }
    }
}

pub(crate) fn resolve(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path).map_err(|source| io(path, source))?;
    let mut ancestor = absolute.components().as_path();
    let mut suffix = Vec::new();
    while let (Some(parent), Some(name)) = (ancestor.parent(), ancestor.file_name())
        && occupant(ancestor)? == Occupant::Absent
    {
        suffix.push(name);
        ancestor = parent;
    }
    let mut real = fs::canonicalize(ancestor).map_err(|source| io(ancestor, source))?;
    real.extend(suffix.into_iter().rev());
    Ok(real)
}
