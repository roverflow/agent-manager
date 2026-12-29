//! Looking through skills.sh: what is on the shelves, and what is found as it is typed.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use am_core::sources::{Listing, Topic};
use am_core::{App, Find, Place, Shelf};
use rune::{ImageCache, Pixels, TextEdit};

use crate::add::Tab;
use crate::state::{Page, State};

/// How many cards come at a time. Rows of two to six cards come out even.
const PORTION: usize = 60;
/// Fewer letters than this would match nearly everything.
const LETTERS: usize = 2;
/// How many questions skills.sh is asked at the same time.
const QUESTIONS: usize = 3;

#[derive(Default)]
pub(crate) struct Browse {
    pub(crate) query: TextEdit,
    pub(crate) shelf: Shelf,
    /// The lists that were opened. They stay, so going back to one takes no time.
    pub(crate) shelves: HashMap<Shelf, Load>,
    /// What all of skills.sh has for what was typed.
    pub(crate) answers: HashMap<String, Load>,
    pub(crate) portions: usize,
    /// What skills do, by [`Listing::id`], for lists that do not say. `None` for one whose own
    /// page does not say either.
    pub(crate) about: HashMap<String, Option<String>>,
    /// The pictures of accounts. `None` for one that is not a picture this app can show.
    pub(crate) pictures: HashMap<String, Option<Pixels>>,
    asked: HashSet<String>,
}

pub(crate) enum Load {
    Loading,
    Ready(Vec<Find>),
    Failed(String),
}

/// The cards to show, in order.
#[derive(Default)]
pub(crate) struct Cards<'a> {
    /// From the open shelf. All of it when nothing is typed.
    pub(crate) here: Vec<&'a Find>,
    /// From the rest of skills.sh.
    pub(crate) further: Vec<&'a Find>,
}

/// Something about cards that are on screen already.
enum Detail {
    About(String, Option<String>),
    Picture(String, Option<Pixels>),
    /// Everything that could be had has come.
    Asked(Vec<String>),
}

impl Browse {
    pub(crate) fn listing(find: &Find) -> Option<&Listing> {
        match &find.place {
            Place::Listed(listing) => Some(listing),
            Place::Here(..) => None,
        }
    }

    pub(crate) fn owner(listing: &Listing) -> &str {
        listing.source.split('/').next().unwrap_or_default()
    }

    pub(crate) fn about<'a>(&'a self, find: &'a Find) -> Option<&'a str> {
        find.about.as_deref().or_else(|| {
            let id = Self::listing(find)?.id();
            self.about.get(&id)?.as_deref()
        })
    }

    pub(crate) fn typed(&self) -> Option<&str> {
        let typed = self.query.text.trim();
        (!typed.is_empty()).then_some(typed)
    }

    /// What is typed, when that is a place rather than words.
    pub(crate) fn link(&self) -> Option<&str> {
        self.typed()
            .filter(|typed| typed.contains(['/', ':']) && !typed.contains(char::is_whitespace))
    }

    /// The words to look for on all of skills.sh. A link may be private, so it is never one.
    pub(crate) fn words(&self) -> Option<&str> {
        self.typed()
            .filter(|typed| typed.chars().count() >= LETTERS && !typed.contains(['/', ':', '@']))
    }

    /// What all of skills.sh has for the words typed. They count as asked before they are.
    pub(crate) fn answer(&self) -> Option<&Load> {
        Some(self.answers.get(self.words()?).unwrap_or(&Load::Loading))
    }

    pub(crate) fn cards(&self) -> Cards<'_> {
        let Some(Load::Ready(shelf)) = self.shelves.get(&self.shelf) else {
            return Cards {
                here: Vec::new(),
                further: self.further(&[]),
            };
        };
        let here = self.matching(shelf);
        let further = self.further(&here);
        Cards { here, further }
    }

    /// Until the answer comes, what is known from the first letters of what is typed.
    fn further(&self, here: &[&Find]) -> Vec<&Find> {
        let Some(words) = self.words() else {
            return Vec::new();
        };
        let found = match self.answers.get(words) {
            Some(Load::Ready(found)) => found.iter().collect(),
            _ => {
                let shorter = words.char_indices().rev().find_map(|(at, _)| {
                    match self.answers.get(words[..at].trim()) {
                        Some(Load::Ready(found)) => Some(found),
                        _ => None,
                    }
                });
                shorter.map_or_else(Vec::new, |found| self.matching(found))
            }
        };
        let shown: HashSet<String> = here.iter().filter_map(|find| id(find)).collect();
        found
            .into_iter()
            .filter(|find| id(find).is_none_or(|id| !shown.contains(&id)))
            .collect()
    }

    /// The skills that have every word typed in their name, place or what they do.
    fn matching<'a>(&self, finds: &'a [Find]) -> Vec<&'a Find> {
        let Some(typed) = self.typed() else {
            return finds.iter().collect();
        };
        let words: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
        let fits = |find: &&Find| {
            let about = self.about(find).unwrap_or_default();
            let all = format!("{} {} {about}", find.name, find.from).to_lowercase();
            words.iter().all(|word| all.contains(word.as_str()))
        };
        finds.iter().filter(fits).collect()
    }

    pub(crate) fn room(&self) -> usize {
        (self.portions + 1) * PORTION
    }

    fn all_shelves() -> impl Iterator<Item = Shelf> {
        [Shelf::Popular, Shelf::ThisWeek, Shelf::Official]
            .into_iter()
            .chain(Topic::ALL.into_iter().map(Shelf::Topic))
    }
}

fn id(find: &Find) -> Option<String> {
    Browse::listing(find).map(Listing::id)
}

impl State {
    pub(crate) fn open_shelf(&mut self, shelf: Shelf) {
        let browse = &mut self.adding.browse;
        browse.shelf = shelf;
        browse.query = TextEdit::default();
        browse.portions = 0;
        self.load_shelf(shelf);
        self.fill_in();
    }

    /// Gets every list, so that each opens at once.
    pub(crate) fn load_shelves(&mut self) {
        for shelf in Browse::all_shelves() {
            self.load_shelf(shelf);
        }
    }

    /// Shows a list as it was saved while asking for a newer one.
    pub(crate) fn load_shelf(&mut self, shelf: Shelf) {
        let connected = self.is_connected();
        let shelves = &mut self.adding.browse.shelves;
        if !connected || matches!(shelves.get(&shelf), Some(Load::Loading | Load::Ready(_))) {
            return;
        }
        shelves.insert(shelf, Load::Loading);
        let started = self.work_each(
            move |app, send| {
                if let Ok(Some(saved)) = app.browse_saved(shelf) {
                    send(Load::Ready(saved));
                }
                send(match app.browse(shelf) {
                    Ok(finds) => Load::Ready(finds),
                    Err(error) => Load::Failed(error.to_string()),
                });
            },
            move |state, load| state.show_shelf(shelf, load),
        );
        if let Err(error) = started {
            self.show_shelf(shelf, Load::Failed(error.to_string()));
        }
    }

    /// A list that is being looked at stays as it is, so that nothing moves under the pointer.
    /// The newer one is saved, and shown next time.
    pub(crate) fn show_shelf(&mut self, shelf: Shelf, load: Load) {
        let seen = self.page == Page::Add && self.adding.browse.shelf == shelf;
        let shelves = &mut self.adding.browse.shelves;
        let shown = matches!(shelves.get(&shelf), Some(Load::Ready(_)));
        if shown && (seen || matches!(load, Load::Failed(_))) {
            return;
        }
        shelves.insert(shelf, load);
        if shelf == self.adding.browse.shelf {
            self.fill_in();
        }
    }

    /// Looks on all of skills.sh for what is typed. With enough questions on their way, what is
    /// typed by the time one is answered is asked next, and what was typed in between never.
    pub(crate) fn look_further(&mut self) {
        let browse = &mut self.adding.browse;
        let answers = browse.answers.values();
        let asked = answers.filter(|load| matches!(load, Load::Loading));
        if asked.count() >= QUESTIONS {
            return;
        }
        let Some(words) = browse.words().map(str::to_owned) else {
            return;
        };
        if browse.answers.contains_key(&words) {
            return;
        }
        browse.answers.insert(words.clone(), Load::Loading);
        let asked = words.clone();
        let started = self.work(
            move |app| app.search(&asked),
            move |state, found, _| {
                let load = match found {
                    Ok(finds) => Load::Ready(finds),
                    Err(error) => Load::Failed(error.to_string()),
                };
                state.adding.browse.answers.insert(words, load);
                state.fill_in();
                state.look_further();
            },
        );
        if let Err(error) = started {
            let load = Load::Failed(error.to_string());
            let words = self.adding.browse.words().map(str::to_owned);
            self.adding
                .browse
                .answers
                .extend(words.map(|words| (words, load)));
        }
    }

    pub(crate) fn typed(&mut self) {
        self.adding.browse.portions = 0;
        self.look_further();
        self.fill_in();
    }

    /// Return opens a link. Words need nothing, unless looking for them failed.
    pub(crate) fn submit_search(&mut self) {
        let browse = &mut self.adding.browse;
        if let Some(link) = browse.link().map(str::to_owned) {
            browse.query = TextEdit::default();
            self.adding.text = TextEdit::new(link);
            self.adding.tab = Tab::Links;
            self.find();
        } else {
            self.try_again();
        }
    }

    pub(crate) fn try_again(&mut self) {
        let browse = &mut self.adding.browse;
        browse
            .answers
            .retain(|_, load| !matches!(load, Load::Failed(_)));
        let shelf = browse.shelf;
        self.load_shelf(shelf);
        self.look_further();
    }

    /// Shows the answer to words that were typed where links go.
    pub(crate) fn show_search(&mut self, words: String, load: Load) {
        let browse = &mut self.adding.browse;
        browse.portions = 0;
        browse.query = TextEdit::new(words.as_str());
        browse.answers.insert(words, load);
        self.adding.tab = Tab::Discover;
        self.load_shelf(self.adding.browse.shelf);
        self.fill_in();
    }

    pub(crate) fn clear_search(&mut self) {
        self.adding.browse.query = TextEdit::default();
        self.adding.browse.portions = 0;
    }

    pub(crate) fn show_more(&mut self) {
        self.adding.browse.portions += 1;
        self.fill_in();
    }

    /// Gets what is missing on the cards in sight, each as it comes. Cards are of use without
    /// it, so what cannot be had is left out, and asked for again another time.
    pub(crate) fn fill_in(&mut self) {
        if !self.is_connected() {
            return;
        }
        let browse = &mut self.adding.browse;
        let cards = browse.cards();
        let shown = cards.here.into_iter().chain(cards.further);
        let shown: Vec<(Listing, bool)> = shown
            .take(browse.room())
            .filter_map(|find| Some((Browse::listing(find)?.clone(), find.about.is_some())))
            .collect();
        let owners: BTreeSet<String> = shown
            .iter()
            .map(|(listing, _)| Browse::owner(listing).to_owned())
            .filter(|owner| browse.asked.insert(owner.clone()))
            .collect();
        let silent: Vec<Listing> = shown
            .into_iter()
            .filter(|(listing, says)| !says && browse.asked.insert(listing.id()))
            .map(|(listing, _)| listing)
            .collect();
        if !owners.is_empty() {
            self.ask(move |app, send| {
                let cache = ImageCache::new(Arc::new(|| {}));
                let result = app.skills_sh().pictures(&owners, &|owner, bytes| {
                    send(Detail::Picture(owner.to_owned(), decoded(&cache, bytes)));
                });
                send(Detail::Asked(owners.into_iter().collect()));
                result
            });
        }
        if !silent.is_empty() {
            self.ask(move |app, send| {
                let result = app.skills_sh().about(&silent, &|at, about| {
                    send(Detail::About(silent[at].id(), about));
                });
                send(Detail::Asked(silent.iter().map(Listing::id).collect()));
                result
            });
        }
    }

    fn ask(
        &mut self,
        job: impl FnOnce(&App, &(dyn Fn(Detail) + Sync)) -> Result<(), am_core::sources::Error>
        + Send
        + 'static,
    ) {
        let started = self.work_each(
            |app, send| {
                if let Err(error) = job(app, send) {
                    eprintln!("could not save details about skills: {error}");
                }
            },
            Self::show_detail,
        );
        if let Err(error) = started {
            eprintln!("could not ask for details about skills: {error}");
        }
    }

    fn show_detail(&mut self, detail: Detail) {
        let browse = &mut self.adding.browse;
        match detail {
            Detail::About(id, about) => drop(browse.about.insert(id, about)),
            Detail::Picture(owner, picture) => drop(browse.pictures.insert(owner, picture)),
            Detail::Asked(all) => {
                for one in all {
                    if !browse.about.contains_key(&one) && !browse.pictures.contains_key(&one) {
                        browse.asked.remove(&one);
                    }
                }
            }
        }
    }
}

/// Accounts have PNG and JPEG pictures, whatever the address they come from says.
pub(super) fn decoded(cache: &ImageCache, bytes: Vec<u8>) -> Option<Pixels> {
    let image = cache.load(bytes);
    image.wait().is_ok().then(|| image.pixels().clone())
}
