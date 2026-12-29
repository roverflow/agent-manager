use std::path::PathBuf;

use am_agents::{Agent, AgentSettings};
use am_deploy::How;
use am_storage::Trashed;
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::error::Result;

/// Which colour theme the app uses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    /// Follow the operating system.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

/// Relative text scale chosen in Settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextSize {
    /// Slightly more compact text.
    Small,
    /// Standard size.
    #[default]
    Default,
    /// Larger text.
    Large,
}

impl TextSize {
    /// Multiplier applied on top of the system text scale.
    #[must_use]
    pub const fn factor(self) -> f32 {
        match self {
            Self::Small => 0.92,
            Self::Default => 1.0,
            Self::Large => 1.15,
        }
    }
}

/// What the user chose on this machine. It is not part of a backup.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Which agents to manage, and where they are.
    pub agents: AgentSettings,
    /// The projects to look after, as absolute paths in the user's order.
    pub projects: Vec<PathBuf>,
    /// Give agents a copy of each skill instead of a link.
    pub copy: bool,
    /// Light, dark, or system theme.
    pub appearance: Appearance,
    /// Text scale adjustment.
    pub text_size: TextSize,
}

impl Settings {
    /// How skills reach agents.
    #[must_use]
    pub fn how(&self) -> How {
        if self.copy { How::Copy } else { How::Link }
    }
}

/// Everything the Settings screen needs in one read.
#[derive(Debug, Clone)]
pub struct SettingsOverview {
    /// Current saved settings.
    pub settings: Settings,
    /// Every known agent, resolved against this machine's environment.
    pub agents: Vec<Agent>,
    /// Items currently in the trash, newest first.
    pub trash: Vec<Trashed>,
    /// Where the library lives on disk.
    pub library_dir: PathBuf,
    /// The user's home folder, for compact path display.
    pub home: PathBuf,
}

impl App {
    /// Reads settings, all resolved agents, and the trash in one call.
    ///
    /// # Errors
    /// When settings or the trash cannot be read.
    pub fn settings_overview(&self) -> Result<SettingsOverview> {
        let settings = (*self.settings()?).clone();
        let agents = self.agents()?;
        let trash = self.library().trash().list()?;
        Ok(SettingsOverview {
            settings,
            agents,
            trash,
            library_dir: self.library().backup_dir(),
            home: self.home().to_path_buf(),
        })
    }

    /// Puts one item from the trash back where it came from.
    ///
    /// # Errors
    /// When the item is missing or its original path is occupied.
    pub fn restore_trash(&self, id: &am_storage::TrashId) -> Result<Trashed> {
        Ok(self.library().trash().restore(id)?)
    }

    /// Permanently deletes every item in the trash and returns how many were removed.
    ///
    /// # Errors
    /// When an item cannot be deleted.
    pub fn empty_trash(&self) -> Result<usize> {
        Ok(self.library().trash().empty()?)
    }
}
