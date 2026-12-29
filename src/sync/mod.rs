//! The Sync screen: local Git snapshots, remote synchronization, conflict resolution, and
//! version restore.

#[cfg(test)]
mod tests;
mod view;

use am_core::backup::{Choice, Connection, Synced, VersionId};
use am_core::library::SkillName;
use am_core::{Error, SyncOverview};
use rune::TextEdit;

use crate::outcome::Outcome;
use crate::state::{Page, State};
use crate::status::several;

pub(crate) use view::view;

/// What has been loaded from Git for the Sync screen.
#[derive(Default)]
pub(crate) enum SyncLoad {
    #[default]
    Loading,
    Ready(Box<SyncOverview>),
    Failed(String),
}

/// Which backup operation is running in the background.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SyncWork {
    Save,
    Sync,
    Connect,
    Disconnect,
    Resolve(SkillName),
    Restore(VersionId),
}

/// What the Sync screen holds across frames and page switches.
#[derive(Default)]
pub(crate) struct SyncScreen {
    pub(crate) load: SyncLoad,
    pub(crate) busy: Option<SyncWork>,
    pub(crate) remote_input: TextEdit,
    pub(crate) editing_remote: bool,
    pub(crate) confirm_disconnect: bool,
    pub(crate) confirm_restore: Option<VersionId>,
}

impl SyncScreen {
    pub(crate) fn apply_loaded(&mut self, overview: SyncOverview) {
        if !self.editing_remote
            && let Connection::Connected(url) = &overview.status.connection
            && self.remote_input.text != *url
        {
            self.remote_input = TextEdit::new(url);
        }
        if let Some(id) = &self.confirm_restore
            && !overview.versions.iter().any(|v| v.id == *id)
        {
            self.confirm_restore = None;
        }
        self.load = SyncLoad::Ready(Box::new(overview));
    }

    /// Cancels an inline confirmation or remote edit.
    pub(crate) fn step_back(&mut self) -> bool {
        if self.confirm_restore.take().is_some() {
            return true;
        }
        if self.confirm_disconnect {
            self.confirm_disconnect = false;
            return true;
        }
        if self.editing_remote {
            self.editing_remote = false;
            return true;
        }
        false
    }
}

impl State {
    /// Opens the Sync screen and reads fresh status and history from disk.
    pub(crate) fn open_sync(&mut self) {
        self.page = Page::Sync;
        self.load_sync();
    }

    pub(crate) fn load_sync(&mut self) {
        if !self.is_connected() {
            return;
        }
        let job = |app: &am_core::App| app.sync_overview().map_err(|error| error.to_string());
        if let Err(error) = self.work(job, |state, result, _| match result {
            Ok(overview) => state.sync.apply_loaded(overview),
            Err(error) => state.sync.load = SyncLoad::Failed(error),
        }) {
            self.sync.load = SyncLoad::Failed(error.to_string());
        }
    }

    pub(crate) fn save_backup_snapshot(&mut self) {
        if self.sync.busy.is_some() || !self.is_connected() {
            return;
        }
        self.sync.busy = Some(SyncWork::Save);
        self.forget_reads();
        let job = |app: &am_core::App| {
            let result = app.backup().save("Saved snapshot").map_err(Error::from);
            let sync_ov = app.sync_overview();
            let app_ov = app.overview();
            (result, sync_ov, app_ov)
        };
        if let Err(error) = self.work(job, |state, (result, sync_ov, app_ov), _| {
            state.sync.busy = None;
            if let Ok(overview) = app_ov {
                state.show(overview);
            }
            if let Ok(overview) = sync_ov {
                state.sync.apply_loaded(overview);
            }
            state.outcome = Some(match result {
                Ok(Some(version)) => Outcome {
                    text: format!("Saved snapshot ({})", version.id.short()),
                    problems: Vec::new(),
                    undo: None,
                },
                Ok(None) => Outcome {
                    text: "Everything is already saved in the latest snapshot".into(),
                    problems: Vec::new(),
                    undo: None,
                },
                Err(error) => Outcome::failed(&error),
            });
        }) {
            self.sync.busy = None;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    pub(crate) fn connect_backup_remote(&mut self) {
        let url = self.sync.remote_input.text.trim().to_owned();
        if url.is_empty() || self.sync.busy.is_some() || !self.is_connected() {
            return;
        }
        self.sync.busy = Some(SyncWork::Connect);
        self.sync.confirm_disconnect = false;
        self.forget_reads();
        let job = move |app: &am_core::App| {
            let result = app.backup().connect(&url).map_err(Error::from);
            let sync_ov = app.sync_overview();
            let app_ov = app.overview();
            (result, sync_ov, app_ov)
        };
        if let Err(error) = self.work(job, |state, (result, sync_ov, app_ov), _| {
            state.sync.busy = None;
            if let Ok(overview) = app_ov {
                state.show(overview);
            }
            if let Ok(overview) = sync_ov {
                state.sync.editing_remote = false;
                state.sync.apply_loaded(overview);
            }
            state.outcome = Some(synced_outcome("Connected and synced", result));
        }) {
            self.sync.busy = None;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    pub(crate) fn disconnect_backup_remote(&mut self) {
        if self.sync.busy.is_some() || !self.is_connected() {
            return;
        }
        self.sync.busy = Some(SyncWork::Disconnect);
        self.sync.confirm_disconnect = false;
        self.forget_reads();
        let job = |app: &am_core::App| {
            let result = app.backup().disconnect().map_err(Error::from);
            let sync_ov = app.sync_overview();
            let app_ov = app.overview();
            (result, sync_ov, app_ov)
        };
        if let Err(error) = self.work(job, |state, (result, sync_ov, app_ov), _| {
            state.sync.busy = None;
            if let Ok(overview) = app_ov {
                state.show(overview);
            }
            if let Ok(overview) = sync_ov {
                state.sync.editing_remote = false;
                state.sync.remote_input = TextEdit::default();
                state.sync.apply_loaded(overview);
            }
            state.outcome = Some(match result {
                Ok(()) => Outcome {
                    text: "Disconnected remote. Local history stays on this computer.".into(),
                    problems: Vec::new(),
                    undo: None,
                },
                Err(error) => Outcome::failed(&error),
            });
        }) {
            self.sync.busy = None;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    pub(crate) fn run_backup_sync(&mut self) {
        if self.sync.busy.is_some() || !self.is_connected() {
            return;
        }
        self.sync.busy = Some(SyncWork::Sync);
        self.forget_reads();
        let job = |app: &am_core::App| {
            let result = app.backup().sync().map_err(Error::from);
            let sync_ov = app.sync_overview();
            let app_ov = app.overview();
            (result, sync_ov, app_ov)
        };
        if let Err(error) = self.work(job, |state, (result, sync_ov, app_ov), _| {
            state.sync.busy = None;
            if let Ok(overview) = app_ov {
                state.show(overview);
            }
            if let Ok(overview) = sync_ov {
                state.sync.apply_loaded(overview);
            }
            state.outcome = Some(synced_outcome("Synced", result));
        }) {
            self.sync.busy = None;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    pub(crate) fn resolve_backup_conflict(&mut self, name: SkillName, choice: Choice) {
        if self.sync.busy.is_some() || !self.is_connected() {
            return;
        }
        self.sync.busy = Some(SyncWork::Resolve(name.clone()));
        self.forget_reads();
        let label = name.clone();
        let job = move |app: &am_core::App| {
            let result = app.backup().resolve(&name, choice).map_err(Error::from);
            let sync_ov = app.sync_overview();
            let app_ov = app.overview();
            (result, sync_ov, app_ov)
        };
        if let Err(error) = self.work(job, move |state, (result, sync_ov, app_ov), _| {
            state.sync.busy = None;
            if let Ok(overview) = app_ov {
                state.show(overview);
            }
            if let Ok(overview) = sync_ov {
                state.sync.apply_loaded(overview);
            }
            state.outcome = Some(match result {
                Ok(()) => {
                    let how = match choice {
                        Choice::Ours => "kept local version",
                        Choice::Theirs => "used remote version",
                        Choice::Both => "kept both versions",
                    };
                    Outcome {
                        text: format!("Resolved {label} ({how})"),
                        problems: Vec::new(),
                        undo: None,
                    }
                }
                Err(error) => Outcome::failed(&error),
            });
        }) {
            self.sync.busy = None;
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    pub(crate) fn restore_backup_version(&mut self, id: VersionId, label: String) {
        if self.sync.busy.is_some() || !self.is_connected() {
            return;
        }
        self.sync.busy = Some(SyncWork::Restore(id.clone()));
        self.sync.confirm_restore = None;
        self.forget_reads();
        let job = move |app: &am_core::App| {
            let result = app.backup().restore(&id).map_err(Error::from);
            let sync_ov = app.sync_overview();
            let app_ov = app.overview();
            (result, sync_ov, app_ov)
        };
        if let Err(error) = self.work(job, move |state, (result, sync_ov, app_ov), _| {
            state.sync.busy = None;
            if let Ok(overview) = app_ov {
                state.show(overview);
            }
            if let Ok(overview) = sync_ov {
                state.sync.apply_loaded(overview);
            }
            state.outcome = Some(match result {
                Ok(()) => Outcome {
                    text: format!("Restored “{label}”. Your previous state was saved in history."),
                    problems: Vec::new(),
                    undo: None,
                },
                Err(error) => Outcome::failed(&error),
            });
        }) {
            self.sync.busy = None;
            self.outcome = Some(Outcome::failed(&error));
        }
    }
}

fn synced_outcome(verb: &str, result: Result<Synced, Error>) -> Outcome {
    let synced = match result {
        Ok(synced) => synced,
        Err(error) => return Outcome::failed(&error),
    };
    let mut parts = Vec::new();
    if !synced.sent.is_empty() {
        parts.push(format!(
            "sent {}",
            several(synced.sent.len(), "skill", "skills")
        ));
    }
    if !synced.received.is_empty() {
        parts.push(format!(
            "received {}",
            several(synced.received.len(), "skill", "skills")
        ));
    }
    let text = if parts.is_empty() {
        format!("{verb} — everything is up to date")
    } else {
        format!("{verb}: {}", parts.join(", "))
    };
    let problems = if synced.conflicts.is_empty() {
        Vec::new()
    } else {
        vec![format!(
            "{} changed on both computers and need a choice below.",
            several(synced.conflicts.len(), "skill", "skills")
        )]
    };
    Outcome {
        text,
        problems,
        undo: None,
    }
}
