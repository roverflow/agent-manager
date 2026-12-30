//! Static definitions of all built-in agents, split across two tables by size.
//!
//! Primary agents sit first in priority order (most- to least-known), followed by the
//! remaining built-in agents in registration order.

mod catalog;
mod primary;

use crate::model::{Category, NoPrompt};

/// A precedence chain of project prompt groups: the agent reads the first group that has
/// at least one existing file. A path ending in `/` is a folder of rules (or a single file
/// of the same name without the slash).
pub(crate) type Chain = &'static [&'static [&'static str]];

/// Shared filename for agents that read every markdown file inside a global rules folder.
pub(crate) const RULE_FILE: &str = "rules/agent-manager.md";

/// Shared user-level skills root read as a discovery fallback by several agents.
pub(crate) const SHARED_SKILLS: &[&str] = &[".agents/skills"];

/// Global prompt specification for an agent that reads instructions from a file.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GlobalPromptSpec {
    /// Config folder relative to home, or `""` when the file lives directly in home.
    pub(crate) root: &'static str,
    /// File path relative to `root`.
    pub(crate) file: &'static str,
    /// Environment variable with which the agent moves `root`.
    pub(crate) env_var: Option<&'static str>,
    /// Maximum length in characters before the agent truncates or ignores content.
    pub(crate) char_limit: Option<usize>,
    /// Sibling filename that takes precedence when present.
    pub(crate) override_file: Option<&'static str>,
    /// Other agents' global prompt files read in addition, relative to home.
    pub(crate) also_reads: &'static [&'static str],
}

impl GlobalPromptSpec {
    pub(crate) const fn new(root: &'static str, file: &'static str) -> Self {
        Self {
            root,
            file,
            env_var: None,
            char_limit: None,
            override_file: None,
            also_reads: &[],
        }
    }

    pub(crate) const fn env(mut self, var: &'static str) -> Self {
        self.env_var = Some(var);
        self
    }

    pub(crate) const fn char_limit(mut self, limit: usize) -> Self {
        self.char_limit = Some(limit);
        self
    }

    pub(crate) const fn override_file(mut self, file: &'static str) -> Self {
        self.override_file = Some(file);
        self
    }

    pub(crate) const fn also_reads(mut self, paths: &'static [&'static str]) -> Self {
        self.also_reads = paths;
        self
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum GlobalPrompt {
    File(GlobalPromptSpec),
    None(NoPrompt),
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Spec {
    pub(crate) key: &'static str,
    pub(crate) name: &'static str,
    pub(crate) category: Category,
    pub(crate) skills_dir: &'static str,
    pub(crate) project_skills_dir: Option<&'static str>,
    pub(crate) detect_dirs: &'static [&'static str],
    pub(crate) extra_scan_dirs: &'static [&'static str],
    pub(crate) nested: bool,
    pub(crate) prompt: GlobalPrompt,
    pub(crate) project_chains: &'static [Chain],
}

impl Spec {
    pub(crate) const fn coding(
        key: &'static str,
        name: &'static str,
        skills_dir: &'static str,
        detect_dirs: &'static [&'static str],
    ) -> Self {
        Self {
            key,
            name,
            category: Category::Coding,
            skills_dir,
            project_skills_dir: Some(skills_dir),
            detect_dirs,
            extra_scan_dirs: &[],
            nested: false,
            prompt: GlobalPrompt::None(NoPrompt::Undocumented),
            project_chains: &[],
        }
    }

    pub(crate) const fn assistant(
        key: &'static str,
        name: &'static str,
        skills_dir: &'static str,
        detect_dirs: &'static [&'static str],
    ) -> Self {
        Self {
            category: Category::Assistant,
            ..Self::coding(key, name, skills_dir, detect_dirs)
        }
    }

    pub(crate) const fn project_skills_dir(mut self, dir: &'static str) -> Self {
        self.project_skills_dir = Some(dir);
        self
    }

    pub(crate) const fn no_project_skills(mut self) -> Self {
        self.project_skills_dir = None;
        self
    }

    pub(crate) const fn extra_scan_dirs(mut self, dirs: &'static [&'static str]) -> Self {
        self.extra_scan_dirs = dirs;
        self
    }

    pub(crate) const fn nested(mut self) -> Self {
        self.nested = true;
        self
    }

    pub(crate) const fn prompt(mut self, prompt: GlobalPromptSpec) -> Self {
        self.prompt = GlobalPrompt::File(prompt);
        self
    }

    pub(crate) const fn no_prompt(mut self, reason: NoPrompt) -> Self {
        self.prompt = GlobalPrompt::None(reason);
        self
    }

    pub(crate) const fn project_chains(mut self, chains: &'static [Chain]) -> Self {
        self.project_chains = chains;
        self
    }
}

pub(crate) const COUNT: usize = primary::SPECS.len() + catalog::SPECS.len();

pub(crate) fn all() -> impl Iterator<Item = &'static Spec> {
    primary::SPECS.iter().chain(catalog::SPECS)
}

pub(crate) fn find(key: &str) -> Option<&'static Spec> {
    all().find(|spec| spec.key == key)
}

/// Resolves either a built-in agent key or a T3-hosted instance key (`t3:<spec>[:<instance>]`).
pub(crate) fn for_key(key: &str) -> Option<&'static Spec> {
    if let Some(spec) = find(key) {
        return Some(spec);
    }
    let rest = key.strip_prefix("t3:")?;
    let spec_key = rest.split_once(':').map_or(rest, |(base, _)| base);
    find(spec_key)
}
