//! The words that say what needs the user: how many, and what to do.

use std::path::Path;

use am_core::SkillsOverview;
use am_core::backup::{Connection, Status as Backup};
use am_core::storage::Timestamp;
use rune::Color;

use crate::theme::Look;

/// How much a status matters, least first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Tone {
    Quiet,
    Action,
    Warning,
    Problem,
}

impl Tone {
    pub(crate) fn color(self, look: &Look) -> Color {
        match self {
            Self::Quiet => look.muted,
            Self::Action => look.accent,
            Self::Warning => look.warning,
            Self::Problem => look.danger,
        }
    }
}

/// A few words at the end of a row, and the whole sentence for its tooltip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Status {
    pub(crate) text: String,
    pub(crate) tone: Tone,
    pub(crate) tip: Option<String>,
}

impl Status {
    pub(crate) fn count(count: usize) -> Self {
        Self::quiet(count.to_string())
    }

    pub(crate) fn quiet(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Quiet,
            tip: None,
        }
    }

    fn new(text: impl Into<String>, tone: Tone, tip: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone,
            tip: Some(tip.into()),
        }
    }
}

/// A number with the word for one or for more.
pub(crate) fn several(count: usize, one: &str, more: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { more })
}

/// For the library: skills that changed in two places, then updates, then just how many.
pub(crate) fn library(skills: usize, updates: usize, backup: Option<&Backup>) -> Status {
    let conflicts = backup.map_or(0, |backup| backup.conflicts.len());
    if conflicts > 0 {
        Status::new(
            format!("{conflicts} to resolve"),
            Tone::Problem,
            format!(
                "{} changed on two computers",
                several(conflicts, "skill", "skills")
            ),
        )
    } else if updates > 0 {
        Status::new(
            format!("{updates} to update"),
            Tone::Action,
            several(
                updates,
                "skill has a newer version",
                "skills have a newer version",
            ),
        )
    } else {
        Status::count(skills)
    }
}

/// For an agent or a project called `name`. `None` when nothing needs doing.
pub(crate) fn skills(name: &str, skills: &SkillsOverview) -> Option<Status> {
    if let Some(folder) = skills.unreadable.first() {
        Some(cannot_open(&folder.display().to_string()))
    } else if skills.importable > 0 {
        Some(Status::new(
            format!("{} to import", skills.importable),
            Tone::Action,
            format!(
                "{name} has {} not in your library",
                several(skills.importable, "skill that is", "skills that are")
            ),
        ))
    } else if skills.outdated > 0 {
        Some(Status::new(
            format!("{} to update", skills.outdated),
            Tone::Action,
            several(
                skills.outdated,
                "copy is older than your library",
                "copies are older than your library",
            ),
        ))
    } else {
        None
    }
}

/// For the global prompt.
pub(crate) fn prompts<E: std::fmt::Display>(to_review: &Result<usize, E>) -> Option<Status> {
    match to_review {
        Err(error) => Some(Status::new("Can't open", Tone::Problem, error.to_string())),
        Ok(0) => None,
        Ok(count) => Some(Status::new(
            format!("{count} to review"),
            Tone::Warning,
            several(
                *count,
                "agent's prompt was changed outside this app",
                "agents' prompts were changed outside this app",
            ),
        )),
    }
}

fn cannot_open(what: &str) -> Status {
    Status::new(
        "Can't open",
        Tone::Problem,
        format!("This app can't open {what}"),
    )
}

/// The line at the bottom of the sidebar.
pub(crate) fn sync<E: std::fmt::Display>(backup: &Result<Backup, E>, now: Timestamp) -> Status {
    match backup {
        Err(error) => Status::new("Can't check sync", Tone::Problem, error.to_string()),
        Ok(backup) => match (&backup.connection, backup.last_sync) {
            (Connection::NotSetUp | Connection::Local, _) => Status::quiet("Set up sync"),
            (Connection::Connected(_), None) => Status::quiet("Not synced yet"),
            (Connection::Connected(_), Some(at)) => {
                Status::quiet(format!("Synced {}", ago(at, now)))
            }
        },
    }
}

pub(crate) fn ago(at: Timestamp, now: Timestamp) -> String {
    let minutes = now.0.saturating_sub(at.0) / 60_000;
    let of = |count: u64, unit: &str| {
        let s = if count == 1 { "" } else { "s" };
        format!("{count} {unit}{s} ago")
    };
    match minutes {
        0 => "just now".into(),
        1..60 => of(minutes, "minute"),
        60..1_440 => of(minutes / 60, "hour"),
        _ => of(minutes / 1_440, "day"),
    }
}

/// Folder names, with the parent added where two are the same.
pub(crate) fn project_names<'a>(paths: impl Iterator<Item = &'a Path> + Clone) -> Vec<String> {
    let name = |path: &Path| {
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned()
    };
    paths
        .clone()
        .map(|path| {
            let own = name(path);
            let twins = paths.clone().filter(|other| name(other) == own).count();
            match path.parent() {
                Some(parent) if twins > 1 => format!("{}/{own}", name(parent)),
                _ => own,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_as_people_say_them() {
        let now = Timestamp(10 * 86_400_000);
        let since = |ms: u64| ago(Timestamp(now.0 - ms), now);
        assert_eq!(since(59_000), "just now");
        assert_eq!(since(60_000), "1 minute ago");
        assert_eq!(since(7_199_000), "1 hour ago");
        assert_eq!(since(7_200_000), "2 hours ago");
        assert_eq!(since(86_400_000), "1 day ago");
        assert_eq!(ago(Timestamp(now.0 + 5_000), now), "just now");
    }

    #[test]
    fn a_folder_that_cannot_be_read_outranks_what_could_be_imported() {
        let both = SkillsOverview {
            unreadable: vec!["/x".into()],
            importable: 3,
            outdated: 1,
        };
        let status = skills("Codex", &both).unwrap();
        assert_eq!(
            (status.text.as_str(), status.tone),
            ("Can't open", Tone::Problem)
        );
    }

    #[test]
    fn projects_with_the_same_name_show_their_parent() {
        let paths = ["/a/web", "/b/web", "/b/api"].map(Path::new);
        assert_eq!(project_names(paths.into_iter()), ["a/web", "b/web", "api"]);
    }
}
