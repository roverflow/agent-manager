//! What a finished piece of work says.

use std::fmt::Display;
use std::path::Path;

use am_core::agents::AgentKey;
use am_core::deploy::{Conflict, Error as DeployError, Reason, Report};
use am_core::library::{Error as LibraryError, SkillName};
use am_core::sources::Error as SourcesError;
use am_core::{ActionId, Added, Adopted, Did, Error, Removal, Shared, Undo, Updated};

use rune::{El, LiveRegion, ScrollSpec, Tx, col, row, text};

use crate::add::SIDES;
use crate::controls::{icon_button, line, text_button};
use crate::icons;
use crate::state::State;
use crate::status::several;
use crate::theme::Look;

/// What the Undo button in an [`Outcome`] reverses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UndoKind {
    Skill(ActionId),
    Prompt(u64),
    ProjectPrompt(u64),
    Block,
}

/// The result in a sentence, then each thing that went differently.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub(crate) text: String,
    pub(crate) problems: Vec<String>,
    /// What the Undo button undoes.
    pub(crate) undo: Option<UndoKind>,
}

impl Outcome {
    pub(crate) fn failed(error: &impl Display) -> Self {
        Self {
            text: "That didn't work".into(),
            problems: vec![error.to_string()],
            undo: None,
        }
    }

    pub(crate) fn added(added: Result<Added, Error>, agents: usize) -> Self {
        let added = match added {
            Ok(added) => added,
            Err(Error::Sources(SourcesError::Cancelled)) => {
                return Self {
                    text: "Stopped. Nothing was added.".into(),
                    ..Self::default()
                };
            }
            Err(error) => return Self::failed(&error),
        };
        let mut problems: Vec<String> = added
            .failed
            .iter()
            .map(|(name, error)| format!("{name} wasn't added: {error}"))
            .collect();
        problems.extend(added.kept.iter().map(kept));
        problems.extend(failures(&added.given));
        let skills = named(&added.skills);
        let text = match (added.skills.len(), agents) {
            (0, _) => "Nothing was added".into(),
            (_, 0) => format!("Added {skills} to your library"),
            _ => format!("Added {skills} to {}", several(agents, "agent", "agents")),
        };
        Self {
            text,
            problems,
            undo: added.action.map(UndoKind::Skill),
        }
    }

    pub(crate) fn imported(adopted: Result<Adopted, Error>) -> Self {
        let adopted = match adopted {
            Ok(adopted) => adopted,
            Err(error) => return Self::failed(&error),
        };
        let mut problems: Vec<String> = adopted
            .skipped
            .iter()
            .map(|(path, error)| {
                let path = path.display();
                match error {
                    Error::Library(LibraryError::Exists(name)) => {
                        format!("{path} stays as it is: your library has a different {name}")
                    }
                    error => format!("{path} stays as it is: {error}"),
                }
            })
            .collect();
        problems.extend(adopted.replaced.iter().flat_map(failures));
        Self {
            text: format!(
                "Imported {}",
                several(adopted.skills.len(), "skill", "skills")
            ),
            problems,
            undo: adopted.action.map(UndoKind::Skill),
        }
    }

    pub(crate) fn not_added(name: &SkillName, error: &impl Display) -> Self {
        Self {
            text: format!("{name} wasn't added"),
            problems: vec![error.to_string()],
            undo: None,
        }
    }

    /// `None` when it went as anyone can see: a single agent's mark that was pressed.
    pub(crate) fn shared(
        agent: &AgentKey,
        called: &str,
        give: bool,
        quiet: bool,
        shared: Result<Shared, Error>,
    ) -> Option<Self> {
        let shared = match shared {
            Ok(shared) => shared,
            Err(error) => return Some(Self::failed(&error)),
        };
        let mut problems: Vec<String> = shared.kept.iter().map(kept).collect();
        problems.extend(shared.edited.iter().map(|path| edited(path)));
        let failed = shared.failed.iter();
        problems.extend(failed.map(|(path, error)| format!("{}: {error}", path.display())));
        if quiet && problems.is_empty() {
            return None;
        }
        let also = shared.agents.iter().filter(|other| *other != agent).count();
        if also > 0 {
            problems.push(format!(
                "{} the same folder, so this changed there too",
                several(also, "other agent reads", "other agents read")
            ));
        }
        let skills = named(&shared.skills);
        let text = match (shared.skills.is_empty(), give) {
            (true, _) => "Nothing changed".into(),
            (_, true) => format!("Gave {skills} to {called}"),
            (_, false) => format!("Took {skills} from {called}"),
        };
        Some(Self {
            text,
            problems,
            undo: shared.action.map(UndoKind::Skill),
        })
    }

    pub(crate) fn removed(names: &[SkillName], removal: Result<Removal, Error>) -> Self {
        let removal = match removal {
            Ok(removal) => removal,
            Err(error) => return Self::failed(&error),
        };
        let mut problems: Vec<String> = removal.edited.iter().map(|path| edited(path)).collect();
        problems.extend(removal.unreadable.iter().map(|dir| unreadable(dir)));
        Self {
            text: format!("Removed {}", named(names)),
            problems,
            undo: removal.action.map(UndoKind::Skill),
        }
    }

    pub(crate) fn updated(updated: Result<Updated, Error>) -> Self {
        let updated = match updated {
            Ok(updated) => updated,
            Err(error) => return Self::failed(&error),
        };
        let failed = updated.failed.iter();
        let mut problems: Vec<String> = failed
            .map(|(name, error)| format!("{name} wasn't updated: {error}"))
            .collect();
        problems.extend(updated.copies.iter().flat_map(failures));
        let text = match (updated.changed.len(), updated.unchanged.len()) {
            (0, 0) => "Nothing was updated".into(),
            (0, _) => format!("{} already up to date", named(&updated.unchanged)),
            _ => format!("Updated {}", named(&updated.changed)),
        };
        Self {
            text,
            problems,
            undo: None,
        }
    }

    pub(crate) fn undone(undo: Result<Undo, Error>, action: ActionId) -> Self {
        let undo = match undo {
            Ok(undo) => undo,
            Err(Error::Deploy(DeployError::Conflicts(conflicts))) => {
                return Self {
                    text: "Nothing was undone, because these were changed by hand".into(),
                    problems: conflicts
                        .iter()
                        .map(|conflict| conflict.path.display().to_string())
                        .collect(),
                    undo: Some(UndoKind::Skill(action)),
                };
            }
            Err(error) => return Self::failed(&error),
        };
        let skills = named(&undo.skills);
        let text = match undo.did {
            _ if undo.skills.is_empty() => "Nothing was undone".into(),
            Did::Removed => format!("Undone. {skills} moved to the trash."),
            Did::Given => format!("Undone. Gave back {skills}."),
            Did::Taken => format!("Undone. Took back {skills}."),
            Did::Added | Did::Imported | Did::PutBack | Did::Updated => {
                format!("Put back {skills}")
            }
        };
        let mut problems: Vec<String> = undo
            .failed
            .iter()
            .map(|(name, error)| format!("{name}: {error}"))
            .collect();
        problems.extend(
            undo.missing
                .iter()
                .map(|(path, error)| format!("{}: {error}", path.display())),
        );
        problems.extend(undo.unreadable.iter().map(|dir| unreadable(dir)));
        Self {
            text,
            problems,
            undo: None,
        }
    }
}

impl Outcome {
    /// Below a page, until it is hidden. `history` is whether to point at the History tab.
    pub(crate) fn bar(&self, history: bool, look: &Look) -> El {
        let undo = self.undo.map(|kind| {
            text_button("undo", "Undo", look).on_press(move |state: &mut State, _: &mut Tx| {
                match kind {
                    UndoKind::Skill(action) => state.undo(action),
                    UndoKind::Prompt(token) => state.undo_prompt(token),
                    UndoKind::ProjectPrompt(token) => state.undo_project_prompt(token),
                    UndoKind::Block => state.undo_removed_block(),
                }
            })
        });
        let history = (matches!(self.undo, Some(UndoKind::Skill(_))) && history).then(|| {
            text_button("see-history", "History", look)
                .on_press(|state: &mut State, _: &mut Tx| state.open_history())
        });
        let hide = icon_button(
            "hide-outcome",
            "Hide",
            &icons::CLOSE,
            26.0,
            14.0,
            false,
            look,
        )
        .on_press(|state: &mut State, _: &mut Tx| state.outcome = None);
        let problems = self.problems.iter().map(|words| problem(words, look));
        col()
            .key("outcome")
            .w_full()
            .live_region(LiveRegion::Polite)
            .fill(look.control)
            .border_sides([1.0, 0.0, 0.0, 0.0], look.line)
            .px(SIDES)
            .py(look.px(9.0))
            .gap(look.px(4.0))
            .child(
                row()
                    .w_full()
                    .min_h(look.px(26.0))
                    .items_center()
                    .gap(6.0)
                    .child(
                        text(self.text.as_str())
                            .key("said")
                            .font(look.font(13.0, 600.0))
                            .color(look.ink)
                            .grow(1.0)
                            .min_w(0.0)
                            .wrap(),
                    )
                    .children(undo)
                    .children(history)
                    .child(hide),
            )
            .children((!self.problems.is_empty()).then(|| {
                col()
                    .key("problems")
                    .w_full()
                    .max_h(look.px(120.0))
                    .scroll(ScrollSpec::default())
                    .child(col().w_full().children(problems))
            }))
    }
}

pub(crate) fn problem(words: &str, look: &Look) -> El {
    line(words, look).color(look.warning).selectable(true)
}

/// One or two skills by name, and more as a number.
pub(crate) fn named(skills: &[SkillName]) -> String {
    match skills {
        [one] => one.to_string(),
        [one, two] => format!("{one} and {two}"),
        skills => several(skills.len(), "skill", "skills"),
    }
}

fn edited(path: &Path) -> String {
    let path = path.display();
    format!("{path} had changes made by hand. Undo brings them back.")
}

fn unreadable(dir: &Path) -> String {
    let dir = dir.display();
    format!("{dir} can't be opened, so links may be left there")
}

fn kept(conflict: &Conflict) -> String {
    let path = conflict.path.display();
    match &conflict.reason {
        Reason::Unreadable(_) => format!("{path} can't be opened, so nothing was put there"),
        Reason::Foreign | Reason::Edited | Reason::Folder | Reason::Shared(_) => {
            format!("{path} was already there and stays as it is")
        }
    }
}

fn failures(report: &Report) -> impl Iterator<Item = String> {
    report.items.iter().filter_map(|item| {
        let error = item.result.as_ref().err()?;
        Some(format!("{}: {error}", item.path.display()))
    })
}
