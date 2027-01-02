use std::fs;
use std::path::Path;

use crate::model::{AgentKey, ProjectPrompt, Reading, Scope};
use crate::specs;

/// Maximum directory depth when scanning a project's rules folder (1 = direct child).
const RULE_MAX_DEPTH: usize = 4;

/// The instruction files in `project` that concern an agent, in the order it combines them.
/// Of the missing ones, those worth creating.
#[must_use]
pub fn project_prompts(agent: &AgentKey, project: &Path) -> Vec<ProjectPrompt> {
    let Some(spec) = specs::for_key(&agent.0) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for chain in spec.project_chains {
        let mut taken = false;
        for group in *chain {
            let found: Vec<String> = group
                .iter()
                .flat_map(|path| existing(project, path))
                .collect();
            for (index, path) in group.iter().enumerate() {
                if (index == 0 || scope_of(path) == Scope::Local)
                    && !path.ends_with('/')
                    && !found.iter().any(|existing| existing == path)
                {
                    files.push(ProjectPrompt {
                        path: (*path).to_owned(),
                        scope: scope_of(path),
                        reading: Reading::Missing,
                    });
                }
            }
            let reading = if taken {
                Reading::Shadowed
            } else {
                Reading::Read
            };
            taken |= !found.is_empty();
            for path in found {
                let scope = scope_of(&path);
                files.push(ProjectPrompt {
                    path,
                    scope,
                    reading,
                });
            }
        }
    }
    files.sort_by_key(|file| file.scope);
    files
}

fn scope_of(relative_path: &str) -> Scope {
    if relative_path.contains(".local.") || relative_path.contains(".override.") {
        Scope::Local
    } else {
        Scope::Project
    }
}

fn existing(project: &Path, path: &str) -> Vec<String> {
    let trimmed = path.trim_end_matches('/');
    let full = project.join(trimmed);
    if full.is_file() {
        return vec![trimmed.to_owned()];
    }
    if !path.ends_with('/') {
        return Vec::new();
    }
    let mut out = Vec::new();
    collect_rule_files(&full, trimmed, RULE_MAX_DEPTH, &mut out);
    out
}

fn collect_rule_files(dir: &Path, prefix: &str, remaining_depth: usize, out: &mut Vec<String>) {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<fs::DirEntry> = read_dir.flatten().collect();
    entries.sort_by_key(fs::DirEntry::file_name);

    for entry in entries {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let entry_path = entry.path();
        let name = entry.file_name();
        let rel = format!("{prefix}/{}", name.to_string_lossy());
        if file_type.is_dir() {
            if remaining_depth > 1 {
                collect_rule_files(&entry_path, &rel, remaining_depth - 1, out);
            }
            continue;
        }
        let is_file = file_type.is_file() || (file_type.is_symlink() && entry_path.is_file());
        if is_file
            && entry_path
                .extension()
                .is_some_and(|ext| ext == "md" || ext == "mdc")
        {
            out.push(rel);
        }
    }
}
