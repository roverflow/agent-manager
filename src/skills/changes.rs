//! Changing which agents have a skill, and removing and updating skills.
//!
//! A change shows at once and is carried out behind it. Changes are carried out one after
//! another in the order they were asked for, so that pressing fast never leaves an agent with
//! something else than what is shown.

use std::collections::{BTreeMap, VecDeque};

use am_core::agents::AgentKey;
use am_core::library::SkillName;
use am_core::sources::Cancel;
use am_core::{ActionId, App, Error, Has, Removal, Shared, SkillOverview, Undo, Updated};
use rune::Tx;

use crate::outcome::{Outcome, named};
use crate::state::State;

/// Skills on their way to an agent in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Dragged(pub(crate) Vec<SkillName>);

/// Whether an agent has a skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Held {
    No,
    Yes,
    /// Only because it reads the folder of these other agents.
    Through(Vec<AgentKey>),
}

/// Something to be done to skills.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Change {
    Share {
        skills: Vec<SkillName>,
        agent: AgentKey,
        /// The agents whose folder is the same one, so that they change with it.
        with: Vec<AgentKey>,
        /// What people call the agent.
        called: String,
        give: bool,
        /// Whether what was pressed says enough by itself.
        quiet: bool,
    },
    Remove(Vec<SkillName>),
    Undo(ActionId),
}

enum Done {
    Shared(Result<Shared, Error>),
    Removed(Result<Removal, Error>),
    Undone(Result<Undo, Error>),
}

/// What is being done, and what comes after it.
#[derive(Default)]
pub(crate) struct Changes {
    /// The first is being carried out.
    pub(super) queue: VecDeque<Change>,
    /// What agents will have, until it is read from their folders.
    expected: BTreeMap<SkillName, BTreeMap<AgentKey, bool>>,
}

impl Changes {
    pub(crate) fn is_undoing(&self, action: ActionId) -> bool {
        self.queue.contains(&Change::Undo(action))
    }

    /// The folders were read, so only what is still to be done is ahead of them.
    pub(super) fn were_read(&mut self) {
        self.expected.clear();
        for change in &self.queue {
            expect(&mut self.expected, change);
        }
    }
}

fn expect(expected: &mut BTreeMap<SkillName, BTreeMap<AgentKey, bool>>, change: &Change) {
    let Change::Share {
        skills,
        agent,
        with,
        give,
        ..
    } = change
    else {
        return;
    };
    for skill in skills {
        let expected = expected.entry(skill.clone()).or_default();
        for agent in std::iter::once(agent).chain(with) {
            expected.insert(agent.clone(), *give);
        }
    }
}

impl Change {
    fn carry_out(&self, app: &App) -> Done {
        match self {
            Self::Share {
                skills,
                agent,
                give,
                ..
            } => {
                let agent = std::slice::from_ref(agent);
                Done::Shared(if *give {
                    app.give(skills, agent)
                } else {
                    app.take(skills, agent)
                })
            }
            Self::Remove(names) => Done::Removed(remove(app, names)),
            Self::Undo(action) => Done::Undone(app.undo(*action)),
        }
    }
}

/// Edited copies go to the trash with the rest. When it stops halfway, agents get back what
/// they had.
fn remove(app: &App, names: &[SkillName]) -> Result<Removal, Error> {
    app.remove(names, true).map_err(|error| match error {
        Error::Incomplete { source, done } => {
            let undone = app.undo_remove(&done);
            let back = undone.deployed.is_ok_and(|report| {
                let mut items = report.items.iter();
                items.all(|item| item.result.is_ok())
            });
            if back {
                *source
            } else {
                Error::Incomplete { source, done }
            }
        }
        error => error,
    })
}

impl State {
    /// What goes along when the skill's row is dragged: all ticked skills when it is one.
    pub(super) fn dragged(&self, name: &SkillName) -> Dragged {
        let picks = self.picks(&self.listed());
        Dragged(if picks.contains(name) {
            picks
        } else {
            vec![name.clone()]
        })
    }

    /// What will be so once every change is carried out.
    pub(crate) fn held(&self, skill: &SkillOverview, agent: &AgentKey) -> Held {
        let has = skill.agents.get(agent);
        if let Some(Has::Through(owners)) = has {
            return Held::Through(owners.clone());
        }
        let expected = self.skills.changes.expected.get(&skill.name);
        match expected.and_then(|agents| agents.get(agent)) {
            Some(true) => Held::Yes,
            Some(false) => Held::No,
            None if has.is_some() => Held::Yes,
            None => Held::No,
        }
    }

    /// Gives the skills to the agent, or takes them from it. Only what is not so already is
    /// asked for.
    pub(crate) fn share(
        &mut self,
        skills: &[SkillName],
        agent: &AgentKey,
        give: bool,
        quiet: bool,
    ) {
        let Some(overview) = self.overview() else {
            return;
        };
        let differs = |name: &&SkillName| {
            let held = self.skill(name).map(|skill| self.held(skill, agent));
            held.is_some_and(|held| match held {
                Held::No => give,
                Held::Yes => !give,
                Held::Through(_) => false,
            })
        };
        let changed: Vec<SkillName> = skills.iter().filter(differs).cloned().collect();
        let known = overview.agents.iter().find(|one| one.key == *agent);
        let Some((called, with)) = known.map(|one| (one.name.clone(), one.shares_with.clone()))
        else {
            return;
        };
        if changed.is_empty() {
            if !quiet {
                let has = if give { "already has" } else { "doesn't have" };
                self.outcome = Some(Outcome {
                    text: format!("{called} {has} {}", named(skills)),
                    ..Outcome::default()
                });
            }
            return;
        }
        self.change(Change::Share {
            skills: changed,
            agent: agent.clone(),
            with,
            called,
            give,
            quiet,
        });
    }

    pub(crate) fn undo(&mut self, action: ActionId) {
        if !self.skills.changes.is_undoing(action) {
            self.change(Change::Undo(action));
        }
    }

    pub(super) fn remove_skills(&mut self, names: Vec<SkillName>) {
        self.change(Change::Remove(names));
    }

    fn change(&mut self, change: Change) {
        if !matches!(change, Change::Share { quiet: true, .. }) {
            self.outcome = None;
        }
        let changes = &mut self.skills.changes;
        expect(&mut changes.expected, &change);
        changes.queue.push_back(change);
        if changes.queue.len() == 1 {
            self.carry_out_next();
        }
    }

    fn carry_out_next(&mut self) {
        let Some(change) = self.skills.changes.queue.front().cloned() else {
            return;
        };
        let started = self.work(
            move |app| change.carry_out(app),
            |state, done, _: &mut Tx| state.carried_out(done),
        );
        if let Err(error) = started {
            self.skills.changes.queue.clear();
            self.skills.changes.expected.clear();
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    /// The folders are read again after the last change. Anything read before is out of date.
    fn carried_out(&mut self, done: Done) {
        let Some(change) = self.skills.changes.queue.pop_front() else {
            return;
        };
        let outcome = match (&change, done) {
            (Change::Remove(names), Done::Removed(removal)) => {
                Some(Outcome::removed(names, removal))
            }
            (Change::Undo(action), Done::Undone(undo)) => Some(Outcome::undone(undo, *action)),
            (
                Change::Share {
                    agent,
                    called,
                    give,
                    quiet,
                    ..
                },
                Done::Shared(shared),
            ) => Outcome::shared(agent, called, *give, *quiet, shared),
            _ => None,
        };
        self.outcome = outcome.or_else(|| self.outcome.take());
        if self.skills.changes.queue.is_empty() {
            self.refresh();
        } else {
            self.forget_reads();
            self.carry_out_next();
        }
    }

    /// Fetches the newest files of the skills that have an update. This may take long, so it
    /// does not hold up other changes.
    pub(super) fn update_skills(&mut self, names: &[SkillName]) {
        let names: Vec<SkillName> = names
            .iter()
            .filter(|name| self.can_update(name))
            .cloned()
            .collect();
        if names.is_empty() {
            return;
        }
        self.outcome = None;
        self.skills.updating.extend(names.iter().cloned());
        let asked = names.clone();
        let started = self.work(move |app| app.update(Some(&asked), &Cancel::new()), {
            let names = names.clone();
            move |state, updated: Result<Updated, Error>, _: &mut Tx| {
                state.skills.updating.retain(|name| !names.contains(name));
                if let Ok(updated) = &updated {
                    let newest = updated.changed.iter().chain(&updated.unchanged);
                    for name in newest {
                        state.updates.remove(name);
                    }
                }
                state.outcome = Some(Outcome::updated(updated));
                state.refresh();
            }
        });
        if let Err(error) = started {
            self.skills.updating.retain(|name| !names.contains(name));
            self.outcome = Some(Outcome::failed(&error));
        }
    }

    pub(super) fn can_update(&self, name: &SkillName) -> bool {
        self.updates.contains(name) && !self.skills.updating.contains(name)
    }
}
