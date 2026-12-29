//! Everything the app can do, for any user interface.
//!
//! [`App`] opens the parts and does what takes more than one of them, such as removing a
//! skill from the library and from every agent. For the rest, use the part itself.

#![forbid(unsafe_code)]

mod adopt;
mod agent;
mod app;
mod error;
mod find;
mod history;
mod install;
mod overview;
mod project;
mod prompt;
mod remove;
mod settings;
mod share;
mod sync;
#[cfg(test)]
mod tests;

pub use adopt::Adopted;
pub use agent::{AgentDetail, AgentPromptSummary, AgentSkill, AgentSkillState};
pub use app::{App, environment};
pub use error::{Error, Result};
pub use find::{Added, Find, Finds, Place, Shelf};
pub use history::{ActionId, Did, Past, Undo};
pub use install::{Installed, Pick, Updated};
pub use overview::{AgentOverview, Has, Overview, ProjectOverview, SkillOverview, SkillsOverview};
pub use project::{
    ProjectAgent, ProjectAgentPrompts, ProjectDetail, ProjectSkill, ProjectSkillState,
    UnreadableFolder,
};
pub use prompt::{PromptAgent, PromptOverview};
pub use remove::{Removal, Undone};
pub use settings::{Appearance, Settings, SettingsOverview, TextSize};
pub use share::Shared;
pub use sync::SyncOverview;

pub use {
    am_agents as agents, am_backup as backup, am_deploy as deploy, am_library as library,
    am_prompts as prompts, am_sources as sources, am_storage as storage,
};
