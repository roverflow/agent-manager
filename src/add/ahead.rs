//! Adding with one press. The files of a skill are fetched when the pointer rests on its card,
//! so that by the time it is pressed there is often nothing left to wait for.

use std::time::{Duration, Instant};

use am_core::Find;
use am_core::sources::Cancel;

use crate::add::Work;
use crate::outcome::Outcome;
use crate::state::{Content, State};

/// How many skills nobody pressed yet are fetched at the same time.
const GUESSES: usize = 2;
/// How many skills are fetched at the same time in all.
const FETCHES: usize = 6;
/// How many fetched skills are kept.
const KEPT: usize = 12;
/// How long a fetched skill counts as the newest.
const FRESH: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub(crate) struct Ahead {
    /// Pressed, and not yet in the library.
    pub(crate) wanted: Vec<Find>,
    fetched: Vec<Fetch>,
}

struct Fetch {
    find: Find,
    since: Instant,
    /// The skill with its files, once they are here.
    ready: Option<Find>,
}

/// Whether two cards are about the same skill, and not only of the same name.
fn same(one: &Find, other: &Find) -> bool {
    one.name == other.name && one.from == other.from
}

impl Ahead {
    pub(crate) fn wants(&self, find: &Find) -> bool {
        self.wanted.iter().any(|wanted| wanted.name == find.name)
    }

    fn coming(&self) -> usize {
        self.fetched
            .iter()
            .filter(|one| one.ready.is_none())
            .count()
    }

    /// Drops what is too old, and the oldest of what is too much.
    fn tidy(&mut self) {
        let idle = |one: &Fetch| {
            one.ready.is_some() && !self.wanted.iter().any(|wanted| same(wanted, &one.find))
        };
        self.fetched
            .retain(|one| !idle(one) || one.since.elapsed() < FRESH);
        while self.fetched.len() > KEPT
            && let Some(oldest) = self.fetched.iter().position(idle)
        {
            self.fetched.remove(oldest);
        }
    }

    /// The pressed skills that are here.
    fn ready(&self) -> Vec<Find> {
        self.wanted
            .iter()
            .filter_map(|wanted| {
                let mut fetched = self.fetched.iter();
                fetched.find(|one| same(&one.find, wanted))?.ready.clone()
            })
            .collect()
    }

    fn forget(&mut self, find: &Find) {
        self.wanted.retain(|wanted| !same(wanted, find));
        self.fetched.retain(|one| !same(&one.find, find));
    }
}

impl State {
    /// The pointer rests on a skill, so it may well be pressed next.
    pub(crate) fn consider(&mut self, find: &Find) {
        let known = self
            .overview()
            .is_none_or(|overview| overview.has(&find.name));
        if !known && self.adding.ahead.coming() < GUESSES {
            self.fetch(find);
        }
    }

    /// Adds one skill. Each is added as soon as it is here, whatever others are waiting for.
    pub(crate) fn add_one(&mut self, find: Find) {
        if !self.adding.ahead.wants(&find) {
            self.adding.ahead.wanted.push(find);
            self.add_wanted();
        }
    }

    pub(crate) fn add_wanted(&mut self) {
        for find in self.adding.ahead.wanted.clone() {
            if self.adding.ahead.coming() < FETCHES {
                self.fetch(&find);
            }
        }
        let Content::Ready(overview) = &self.content else {
            return;
        };
        let finds = self.adding.ahead.ready();
        if finds.is_empty() || self.adding.busy.is_some() {
            return;
        }
        let agents = self.adding.agents(overview);
        let count = agents.len();
        self.start(
            Work::AddOne,
            move |app, cancel| {
                let added = app.add(&finds, &agents, cancel);
                (finds, added)
            },
            move |state, (finds, added)| {
                for find in &finds {
                    state.adding.ahead.forget(find);
                }
                state.show_added(added, count);
            },
        );
    }

    fn fetch(&mut self, find: &Find) {
        let ahead = &mut self.adding.ahead;
        ahead.tidy();
        if ahead.fetched.iter().any(|one| same(&one.find, find)) {
            return;
        }
        ahead.fetched.push(Fetch {
            find: find.clone(),
            since: Instant::now(),
            ready: None,
        });
        let wanted = find.clone();
        let started = self.work(
            move |app| {
                let ready = app.prepare(&wanted, &Cancel::new());
                (wanted, ready)
            },
            |state, (find, ready), _| {
                match ready {
                    Ok(ready) => state.arrived(&find, ready),
                    Err(error) => state.lost(&find, &error),
                }
                state.add_wanted();
            },
        );
        if let Err(error) = started {
            self.lost(find, &error);
        }
    }

    pub(super) fn arrived(&mut self, find: &Find, ready: Find) {
        let mut fetched = self.adding.ahead.fetched.iter_mut();
        if let Some(one) = fetched.find(|one| same(&one.find, find)) {
            one.ready = Some(ready);
        }
    }

    /// Only a skill that was pressed is worth a message.
    pub(super) fn lost(&mut self, find: &Find, error: &impl std::fmt::Display) {
        let ahead = &mut self.adding.ahead;
        let pressed = ahead.wanted.iter().any(|wanted| same(wanted, find));
        ahead.forget(find);
        if pressed {
            self.outcome = Some(Outcome::not_added(&find.name, error));
        }
    }
}
