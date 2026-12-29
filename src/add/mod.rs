//! Adding skills: from skills.sh, from links, and from what is on this computer already.

mod ahead;
mod browse;
mod browse_view;
mod history_view;
#[cfg(test)]
mod tests;
mod view;

use std::collections::BTreeSet;
use std::path::PathBuf;

use am_core::agents::AgentKey;
use am_core::sources::Cancel;
use am_core::{Added, App, Error, Find, Finds, Overview};
use rune::{TextEdit, Tx};

use crate::outcome::Outcome;
use crate::state::{Content, Page, State};

pub(crate) use ahead::Ahead;
pub(crate) use browse::{Browse, Load};
pub(crate) use view::{SIDES, field_box, view};

/// Where skills can come from. The one most people want is first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    #[default]
    Discover,
    Links,
    Computer,
    History,
}

/// What the page holds. It stays when the user looks at another page meanwhile.
#[derive(Default)]
pub(crate) struct Adding {
    pub(crate) tab: Tab,
    pub(crate) browse: Browse,
    pub(crate) ahead: Ahead,
    /// How many more portions of the history are shown.
    pub(crate) older: usize,
    /// Whether the list of agents that get new skills is open.
    pub(crate) choosing_agents: bool,
    pub(crate) text: TextEdit,
    /// Skills to pick from, and the tab they were asked for on.
    pub(crate) finds: Option<(Tab, Finds)>,
    /// Positions in the finds. Never two with the same name, since only one could be added.
    pub(crate) picked: BTreeSet<usize>,
    /// The agents that should not get them. New agents are in from the start.
    pub(crate) without: BTreeSet<AgentKey>,
    pub(crate) busy: Option<Busy>,
    /// The latest work started. What an earlier one finds is no longer wanted.
    run: u64,
}

/// Work in progress. There is one at a time.
pub(crate) struct Busy {
    pub(crate) with: Work,
    cancel: Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Work {
    Find,
    Add,
    AddOne,
    Import,
}

impl Adding {
    pub(crate) fn begin(&mut self, with: Work) -> Cancel {
        let cancel = Cancel::new();
        self.run += 1;
        self.busy = Some(Busy {
            with,
            cancel: cancel.clone(),
        });
        cancel
    }

    pub(crate) fn is_busy_with(&self, work: Work) -> bool {
        self.busy.as_ref().is_some_and(|busy| busy.with == work)
    }

    /// Shows what is at links or in folders. Everything there starts out picked, except what the
    /// library turns out to have.
    pub(crate) fn found(&mut self, tab: Tab, finds: Finds) {
        let mut names = BTreeSet::new();
        self.picked = (0..finds.skills.len())
            .filter(|at| names.insert(finds.skills[*at].name.folded()))
            .collect();
        self.finds = Some((tab, finds));
    }

    /// The skills to pick from on the open tab.
    fn skills(&self) -> &[Find] {
        match &self.finds {
            Some((tab, finds)) if *tab == self.tab => &finds.skills,
            _ => &[],
        }
    }

    /// The first of each name that the library does not have.
    fn pickable(&self, overview: &Overview) -> BTreeSet<usize> {
        let mut names = BTreeSet::new();
        self.skills()
            .iter()
            .enumerate()
            .filter(|(_, find)| !overview.has(&find.name) && names.insert(find.name.folded()))
            .map(|(at, _)| at)
            .collect()
    }

    /// What would be added now: a pick may have come into the library since.
    fn picks(&self, overview: &Overview) -> BTreeSet<usize> {
        let skills = self.skills();
        let mut names = BTreeSet::new();
        self.picked
            .iter()
            .copied()
            .filter(|at| {
                skills.get(*at).is_some_and(|find| {
                    !overview.has(&find.name) && names.insert(find.name.folded())
                })
            })
            .collect()
    }

    fn toggle(&mut self, at: usize) {
        if self.picked.remove(&at) {
            return;
        }
        let Some((tab, finds)) = &self.finds else {
            return;
        };
        if *tab != self.tab {
            return;
        }
        let Some(name) = finds.skills.get(at).map(|find| find.name.folded()) else {
            return;
        };
        self.picked
            .retain(|other| finds.skills[*other].name.folded() != name);
        self.picked.insert(at);
    }

    fn toggle_agent(&mut self, key: &AgentKey) {
        if !self.without.remove(key) {
            self.without.insert(key.clone());
        }
    }

    fn agents(&self, overview: &Overview) -> Vec<AgentKey> {
        let keys = overview.agents.iter().map(|agent| &agent.key);
        keys.filter(|key| !self.without.contains(key))
            .cloned()
            .collect()
    }

    fn start_over(&mut self) {
        self.text = TextEdit::default();
        self.finds = None;
        self.picked.clear();
    }
}

impl State {
    pub(crate) fn open_add(&mut self) {
        self.page = Page::Add;
        self.load_shelves();
        self.fill_in();
    }

    pub(crate) fn open_history(&mut self) {
        self.open_add();
        self.adding.tab = Tab::History;
    }

    /// Looks at the links typed. Words are searched for on skills.sh instead.
    fn find(&mut self) {
        let text = self.adding.text.text.trim().to_owned();
        self.find_at(Tab::Links, text);
    }

    fn find_at(&mut self, tab: Tab, text: String) {
        if text.is_empty() || self.adding.busy.is_some() {
            return;
        }
        let typed = text.clone();
        self.adding.finds = None;
        self.adding.picked.clear();
        self.start(
            Work::Find,
            move |app, cancel| app.find(&text, cancel),
            move |state, finds| {
                if finds.searched {
                    let problem = finds.problems.into_iter().next();
                    let load = problem.map_or(Load::Ready(finds.skills), |(_, error)| {
                        Load::Failed(error.to_string())
                    });
                    state.show_search(typed, load);
                } else {
                    state.adding.found(tab, finds);
                }
            },
        );
    }

    fn find_in(&mut self, folders: &[PathBuf]) {
        let lines: Vec<String> = folders
            .iter()
            .map(|folder| folder.display().to_string())
            .collect();
        self.find_at(Tab::Computer, lines.join("\n"));
    }

    fn add_picked(&mut self) {
        let Content::Ready(overview) = &self.content else {
            return;
        };
        let agents = self.adding.agents(overview);
        let skills = self.adding.skills();
        let finds: Vec<Find> = self
            .adding
            .picks(overview)
            .iter()
            .filter_map(|at| skills.get(*at).cloned())
            .collect();
        if finds.is_empty() || self.adding.busy.is_some() {
            return;
        }
        let count = agents.len();
        self.start(
            Work::Add,
            move |app, cancel| app.add(&finds, &agents, cancel),
            move |state, added| {
                if added.as_ref().is_ok_and(|added| !added.skills.is_empty()) {
                    state.adding.start_over();
                }
                state.show_added(added, count);
            },
        );
    }

    /// The names count as known at once, before the library is read again.
    fn show_added(&mut self, added: Result<Added, Error>, agents: usize) {
        if let (Content::Ready(overview), Ok(added)) = (&mut self.content, &added) {
            let names = added.skills.iter().map(|name| name.folded());
            overview.names.extend(names);
        }
        self.outcome = Some(Outcome::added(added, agents));
    }

    fn import(&mut self) {
        self.start(
            Work::Import,
            |app, _| app.adopt_all(),
            |state, adopted| state.outcome = Some(Outcome::imported(adopted)),
        );
    }

    /// A search is let go of at once. Adding says itself when it has stopped, because it may
    /// just have finished.
    fn stop(&mut self) {
        let Some(busy) = &self.adding.busy else {
            return;
        };
        busy.cancel.cancel();
        if busy.with == Work::Find {
            self.adding.run += 1;
            self.adding.busy = None;
            self.add_wanted();
        }
    }

    fn start<T: Send + 'static>(
        &mut self,
        with: Work,
        job: impl FnOnce(&App, &Cancel) -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        if self.adding.busy.is_some() {
            return;
        }
        if with != Work::AddOne {
            self.outcome = None;
        }
        let cancel = self.adding.begin(with);
        let run = self.adding.run;
        let started = self.work(
            move |app| job(app, &cancel),
            move |state, result, _: &mut Tx| {
                if state.adding.run != run {
                    return;
                }
                state.adding.busy = None;
                done(state, result);
                if with != Work::Find {
                    state.refresh();
                }
                state.add_wanted();
            },
        );
        if let Err(error) = started {
            self.adding.busy = None;
            self.outcome = Some(Outcome::failed(&error));
        }
    }
}
