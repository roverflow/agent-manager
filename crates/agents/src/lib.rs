//! What is known about each coding agent: where it reads skills and prompts, and whether it
//! is on this machine. Agents differ only in data, never in code that names one.

#![forbid(unsafe_code)]

mod model;
mod project;
mod resolve;
mod specs;
mod t3;
#[cfg(test)]
mod tests;

pub use model::{
    Agent, AgentKey, AgentSettings, Category, CustomAgent, Environment, Error, NoPrompt,
    ProjectPrompt, PromptFile, Reading, Scope,
};
pub use project::project_prompts;
pub use resolve::resolve;
