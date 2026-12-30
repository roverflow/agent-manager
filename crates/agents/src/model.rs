use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Identifies an agent, such as `claude_code`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AgentKey(pub String);

/// What locations depend on. Tests pass a temporary folder as `home`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Environment {
    /// The user's home folder.
    pub home: PathBuf,
    /// Where this platform keeps configuration, if that is not `home/.config`.
    pub config_dir: Option<PathBuf>,
    /// The environment variables with which some agents move their folder.
    pub vars: BTreeMap<String, PathBuf>,
}

/// What the user changed about agents on this machine.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// Agents the user does not want to manage.
    pub disabled: BTreeSet<AgentKey>,
    /// Skill folders that are elsewhere, as absolute paths.
    pub skills_dirs: BTreeMap<AgentKey, PathBuf>,
    /// Skill folders inside projects that are elsewhere, relative to the project.
    pub project_skills_dirs: BTreeMap<AgentKey, String>,
    /// Agents the user added.
    pub custom: Vec<CustomAgent>,
    /// The agents the user put in order. Others follow.
    pub order: Vec<AgentKey>,
}

/// An agent the user added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomAgent {
    /// Differs from every other agent's.
    pub key: AgentKey,
    /// The name to show.
    pub name: String,
    /// An absolute path.
    pub skills_dir: PathBuf,
    /// Relative to a project, or `None` when it reads none there.
    #[serde(default)]
    pub project_skills_dir: Option<String>,
    /// The icon to show, by the key of the agent it belongs to.
    #[serde(default)]
    pub icon: Option<AgentKey>,
}

/// One agent on this machine, with every location worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// Its key.
    pub key: AgentKey,
    /// The name to show.
    pub name: String,
    /// Coding tool or personal assistant.
    pub category: Category,
    /// Whether it seems to be installed. Always true for one the user added.
    pub installed: bool,
    /// Whether the user wants to manage it.
    pub enabled: bool,
    /// Whether the user added it.
    pub custom: bool,
    /// The icon to show, by agent key.
    pub icon: AgentKey,
    /// Small harness mark drawn over the icon, such as `"t3"` for a T3 Code instance.
    pub badge: Option<AgentKey>,
    /// Where skills for every project go.
    pub skills_dir: PathBuf,
    /// Where skills for one project go, relative to it, or `None` when it reads none there.
    pub project_skills_dir: Option<String>,
    /// Existing folders it reads skills from besides `skills_dir`.
    pub also_reads: Vec<PathBuf>,
    /// Whether skills may be in folders within folders of `skills_dir`.
    pub nested: bool,
    /// Its global prompt.
    pub prompt: Result<PromptFile, NoPrompt>,
}

/// What kind of agent it is, for grouping.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// Writes code.
    #[default]
    Coding,
    /// A personal assistant.
    Assistant,
}

/// The file with an agent's instructions for every project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptFile {
    /// Where it is, or would be.
    pub path: PathBuf,
    /// The agent ignores what is longer, in characters.
    pub char_limit: Option<usize>,
    /// A file the agent reads instead when it exists.
    pub override_path: Option<PathBuf>,
    /// Other agents' files it reads as well.
    pub also_reads: Vec<PathBuf>,
}

/// Why an agent cannot be given a global prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoPrompt {
    /// It keeps instructions in an account or its settings, not in a file.
    InSettings,
    /// Its file holds its own identity, which it writes itself.
    Persona,
    /// Its documentation names no such file.
    Undocumented,
    /// The user added the agent, so nothing is known.
    Custom,
}

/// An instruction file in a project that concerns an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPrompt {
    /// Relative to the project, with `/` on every platform.
    pub path: String,
    /// Who it is for.
    pub scope: Scope,
    /// Whether the agent reads it.
    pub reading: Reading,
}

/// Who a project's instruction file is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Everyone who works on the project.
    Project,
    /// One person, and usually not committed.
    Local,
}

/// Whether an agent reads an instruction file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reading {
    /// It does.
    Read,
    /// It reads another file instead.
    Shadowed,
    /// It would, but the file is not there.
    Missing,
}

/// Settings that cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// Two agents have this key, or it is empty.
    #[error("an agent needs a key of its own, and \"{0}\" is not one")]
    BadKey(AgentKey),
    /// A skills folder must be an absolute path.
    #[error("{} is not an absolute path", .0.display())]
    NotAbsolute(PathBuf),
    /// A folder in a project must be relative and stay inside it.
    #[error("\"{0}\" does not stay inside the project")]
    NotInProject(String),
}

impl fmt::Display for AgentKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
