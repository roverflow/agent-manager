use std::path::PathBuf;

use am_backup::{Status as BackupStatus, Version};

use crate::app::App;
use crate::error::{Error, Result};

const HISTORY_LIMIT: usize = 50;

/// Everything the Sync screen shows in one read.
#[derive(Debug, Clone)]
pub struct SyncOverview {
    /// Local repository status and last observed remote state.
    pub status: BackupStatus,
    /// Recent snapshots, newest first.
    pub versions: Vec<Version>,
    /// The backed-up library directory on this machine.
    pub library_dir: PathBuf,
    /// The user's home folder, for shortening paths.
    pub home: PathBuf,
}

impl App {
    /// Reads backup status and recent history without contacting the remote.
    ///
    /// # Errors
    /// When Git status or history cannot be read.
    pub fn sync_overview(&self) -> Result<SyncOverview> {
        let backup = self.backup();
        let status = backup.status().map_err(Error::from)?;
        let versions = backup.versions(HISTORY_LIMIT).map_err(Error::from)?;
        Ok(SyncOverview {
            status,
            versions,
            library_dir: self.library().backup_dir(),
            home: self.home().to_path_buf(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use am_agents::Environment;
    use am_backup::Connection;
    use tempfile::TempDir;

    use super::*;
    use crate::settings::{Appearance, TextSize};

    fn test_app() -> (TempDir, App) {
        let dir = TempDir::new().unwrap();
        let home = dir.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let env = Environment {
            home,
            ..Environment::default()
        };
        let app = App::open(&dir.path().join("app"), env).unwrap();
        (dir, app)
    }

    #[test]
    fn sync_overview_tracks_local_snapshots_and_restore() {
        let (_dir, app) = test_app();
        let before = app.sync_overview().unwrap();
        assert_eq!(before.status.connection, Connection::NotSetUp);
        assert!(before.versions.is_empty());

        app.prompts()
            .edit(|prompt| prompt.base = "First prompt.".into())
            .unwrap();
        let first = app.backup().save("First snapshot").unwrap().unwrap();

        app.prompts()
            .edit(|prompt| prompt.base = "Second prompt.".into())
            .unwrap();
        app.backup().save("Second snapshot").unwrap().unwrap();

        let after = app.sync_overview().unwrap();
        assert_eq!(after.status.connection, Connection::Local);
        assert_eq!(after.versions.len(), 2);
        assert_eq!(after.versions[0].message, "Second snapshot");
        assert_eq!(first.id.short().len(), 7);

        app.backup().restore(&first.id).unwrap();
        let restored = app.prompt_overview().unwrap();
        assert_eq!(restored.prompt.base, "First prompt.");
    }

    #[test]
    fn settings_overview_persists_appearance_and_restores_trash() {
        let (dir, app) = test_app();
        app.edit_settings(|settings| {
            settings.appearance = Appearance::Dark;
            settings.text_size = TextSize::Large;
            settings.copy = true;
        })
        .unwrap();

        let sample = dir.path().join("home/old-skill");
        fs::create_dir_all(&sample).unwrap();
        fs::write(sample.join("SKILL.md"), "hello").unwrap();
        let trashed = app.library().trash().take(&sample).unwrap();

        let overview = app.settings_overview().unwrap();
        assert_eq!(overview.settings.appearance, Appearance::Dark);
        assert_eq!(overview.settings.text_size, TextSize::Large);
        assert!(overview.settings.copy);
        assert_eq!(overview.trash.len(), 1);

        app.restore_trash(&trashed.id).unwrap();
        assert!(sample.join("SKILL.md").is_file());
        assert!(app.settings_overview().unwrap().trash.is_empty());

        let another = dir.path().join("home/stale");
        fs::write(&another, "bye").unwrap();
        app.library().trash().take(&another).unwrap();
        assert_eq!(app.empty_trash().unwrap(), 1);
        assert!(app.settings_overview().unwrap().trash.is_empty());
    }
}
