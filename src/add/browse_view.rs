use std::time::Duration;

use am_core::sources::Topic;
use am_core::{Find, Overview, Shelf};
use rune::{Align, El, ScrollSpec, Side, SurfaceFit, Tx, col, el, icon, row, text, text_input};

use crate::add::browse::Cards;
use crate::add::view::{SIDES, agent_boxes, field_box};
use crate::add::{Adding, Browse, Load};
use crate::controls::{chip, icon_button, line, pressable, side_button, text_button};
use crate::icons;
use crate::outcome::Outcome;
use crate::sidebar;
use crate::state::State;
use crate::status::several;
use crate::theme::Look;

/// A pointer that stays this long on a card is there for a reason.
const RESTED: Duration = Duration::from_millis(90);
/// Leaves room for where most skills are from.
const NARROWEST: f32 = 380.0;
/// How many cards are side by side at most.
const MOST: u8 = 12;
const GAP: f32 = 12.0;
const AGENTS: &str = "choose-agents";

const SHELVES: [(Shelf, &str, &str); 3] = [
    (
        Shelf::Popular,
        "Popular",
        "The most installed skills on skills.sh.",
    ),
    (
        Shelf::ThisWeek,
        "This week",
        "The most installed skills of the last week.",
    ),
    (
        Shelf::Official,
        "Official",
        "Made by the people behind the product they are about.",
    ),
];

const fn topic(topic: Topic) -> (&'static str, &'static str) {
    match topic {
        Topic::Design => ("Design", "For better looking and easier to use interfaces."),
        Topic::React => ("React", "For React and other frontend code."),
        Topic::NextJs => ("Next.js", "For Next.js apps and deploying them."),
        Topic::Mobile => ("Mobile", "For iOS and Android apps."),
        Topic::Databases => ("Databases", "For queries, schemas and migrations."),
        Topic::Testing => (
            "Testing",
            "For writing tests and checking that things work.",
        ),
        Topic::Workflows => ("Workflows", "For how agents plan, debug and work together."),
        Topic::Marketing => ("Marketing", "For search engines, writing and growth."),
    }
}

pub(crate) fn view(adding: &Adding, overview: &Overview, look: &Look) -> El {
    let browse = &adding.browse;
    let shown = browse.cards();
    col()
        .key("discover")
        .w_full()
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(search(browse, look))
                .child(agents_button(adding, overview, look)),
        )
        .child(shelves(browse, !shown.here.is_empty(), look))
        .children(link(browse, look))
        .child(cards(adding, overview, shown, look))
}

fn search(browse: &Browse, look: &Look) -> El {
    let field = text_input(&browse.query, look.font(13.0, 400.0))
        .single_line()
        .key("search")
        .label("Search skills")
        .placeholder("Search skills, like “pdf” or “code review”", look.muted)
        .color(look.ink)
        .caret_color(look.ink)
        .grow(1.0)
        .min_w(0.0)
        .on_edit(|state: &mut State| &mut state.adding.browse.query)
        .on_input_change(|state: &mut State, _: &mut Tx| {
            state.typed();
        })
        .on_submit(|state: &mut State, _: &mut Tx| state.submit_search());
    let clear = (!browse.query.text.is_empty()).then(|| {
        icon_button(
            "clear-search",
            "Clear",
            &icons::CLOSE,
            24.0,
            12.0,
            false,
            look,
        )
        .on_press(|state: &mut State, _: &mut Tx| state.clear_search())
    });
    let inside = row()
        .w_full()
        .h(look.px(36.0))
        .pl(11.0)
        .pr(6.0)
        .gap(8.0)
        .items_center()
        .child(
            icon(&icons::SEARCH, look.px(16.0))
                .key("icon")
                .color(look.muted)
                .a11y_hidden(),
        )
        .child(field)
        .children(clear);
    field_box(inside, look).w(0.0).grow(1.0)
}

/// Says where new skills go before anything is pressed, and is where to change it.
fn agents_button(adding: &Adding, overview: &Overview, look: &Look) -> El {
    let count = adding.agents(overview).len();
    let words = match count {
        0 => "Add to library only".to_owned(),
        count if count == overview.agents.len() && count > 1 => {
            format!("Add to all {count} agents")
        }
        count => format!("Add to {}", several(count, "agent", "agents")),
    };
    let button = row()
        .key(AGENTS)
        .label(words.as_str())
        .help("Choose which agents get the skills you add")
        .expanded(adding.choosing_agents)
        .h(look.px(36.0))
        .pl(13.0)
        .pr(9.0)
        .gap(5.0)
        .shrink_by(0.0)
        .items_center()
        .radius(8.0)
        .fill(look.control)
        .border(1.0, look.edge)
        .hover_fill(look.hover)
        .press_fill(look.selected)
        .child(
            text(words)
                .key("label")
                .font(look.font(13.0, 500.0))
                .color(look.ink)
                .a11y_hidden(),
        )
        .child(
            icon(&icons::CHEVRON, look.px(12.0))
                .key("chevron")
                .color(look.muted)
                .a11y_hidden(),
        );
    pressable(button, look, 2.0).on_press(|state: &mut State, _: &mut Tx| {
        state.adding.choosing_agents = !state.adding.choosing_agents;
    })
}

pub(crate) fn choose_agents(state: &State, overview: &Overview, look: &Look) -> El {
    let boxes = agent_boxes(state, overview, true, look)
        .into_iter()
        .map(|agent| agent.w_full().h(look.px(30.0)));
    col()
        .key("agents-panel")
        .role("dialog")
        .label("Agents that get new skills")
        .w(look.px(240.0))
        .padding(6.0)
        .radius(10.0)
        .fill(look.control)
        .border(1.0, look.edge)
        .shadow(8.0, 28.0, look.shade)
        .anchored(AGENTS, Side::Bottom, Align::End, 6.0)
        .modal(true, |state: &mut State| {
            state.adding.choosing_agents = false;
        })
        .child(
            text("New skills go to")
                .font(look.font(12.0, 400.0))
                .color(look.muted)
                .px(8.0)
                .py(6.0),
        )
        .child(
            col()
                .key("agents-list")
                .w_full()
                .max_h(look.px(315.0))
                .scroll(ScrollSpec::default())
                .children(boxes),
        )
}

fn shelves(browse: &Browse, has_here: bool, look: &Look) -> El {
    let shelf_chip = |key: String, shelf: Shelf, name: &str| {
        chip(&key, name, browse.shelf == shelf, look)
            .on_press(move |state: &mut State, _: &mut Tx| state.open_shelf(shelf))
    };
    let kinds = SHELVES
        .iter()
        .enumerate()
        .map(|(at, (shelf, name, _))| shelf_chip(format!("shelf-{at}"), *shelf, name));
    let topics = Topic::ALL
        .iter()
        .enumerate()
        .map(|(at, of)| shelf_chip(format!("topic-{at}"), Shelf::Topic(*of), topic(*of).0));
    let divider = el().w(1.0).h(look.px(16.0)).mx(3.0).fill(look.line);
    let (name, about) = match browse.shelf {
        Shelf::Topic(of) => topic(of),
        shelf => SHELVES
            .iter()
            .find(|(known, ..)| *known == shelf)
            .map_or_else(Default::default, |(_, name, about)| (*name, *about)),
    };
    let here = browse.typed().is_some() && has_here;
    let about = if here {
        Some(format!("In {name}"))
    } else {
        browse.typed().is_none().then(|| about.to_owned())
    };
    col()
        .w_full()
        .mt(look.px(14.0))
        .gap(look.px(12.0))
        .child(
            row()
                .key("shelves")
                .role("radiogroup")
                .label("What to look at")
                .w_full()
                .flex_wrap()
                .gap(5.0)
                .items_center()
                .children(kinds)
                .child(divider)
                .children(topics),
        )
        .children(about.map(|about| line(&about, look).key("about-shelf")))
}

/// A link is opened when asked to. Words are looked for as they are typed.
fn link(browse: &Browse, look: &Look) -> Option<El> {
    let words = format!("Show the skills in {}", browse.link()?);
    let button = side_button("open-link", &words, true, look)
        .min_w(0.0)
        .on_press(|state: &mut State, _: &mut Tx| state.submit_search());
    Some(
        row()
            .key("link")
            .w_full()
            .mt(look.px(12.0))
            .gap(10.0)
            .items_center()
            .child(button)
            .child(line("or press Return", look)),
    )
}

fn cards(adding: &Adding, overview: &Overview, cards: Cards<'_>, look: &Look) -> El {
    let browse = &adding.browse;
    let page = col().key("cards").w_full().mt(look.px(14.0)).gap(GAP);
    let (here, further) = (cards.here.len(), cards.further.len());
    let room = browse.room();
    let card = |(at, find)| card(at, find, adding, overview, look);
    let first = (0..).zip(cards.here).take(room).map(card).collect();
    let rest: Vec<El> = (here..)
        .zip(cards.further)
        .take_while(|(at, _)| *at < room)
        .map(card)
        .collect();
    let page = page.children(rows(first, look));
    if browse.typed().is_none() {
        return match browse.shelves.get(&browse.shelf) {
            None | Some(Load::Loading) => page.children(waiting(3, look)).busy(true),
            Some(Load::Failed(error)) => page.child(unreachable(error, look)),
            Some(Load::Ready(_)) => page.children((here > room).then(|| show_more(look))),
        };
    }
    let answer = browse.answer();
    let title = (here > 0 && (further > 0 || answer.is_some_and(is_open))).then(|| {
        line("On all of skills.sh", look)
            .key("further")
            .mt(look.px(8.0))
    });
    let page = page.children(title).children(rows(rest, look));
    match answer {
        Some(Load::Loading) if further == 0 => page.children(waiting(1, look)).busy(true),
        Some(Load::Failed(error)) => page.child(unreachable(error, look)),
        _ if here + further > room => page.child(show_more(look)),
        _ if here + further == 0 && browse.link().is_none() => page.child(
            line(
                "Nothing on skills.sh matches that. Try other words, or pick a topic above.",
                look,
            )
            .key("no-cards"),
        ),
        _ => page,
    }
}

/// Whether there is still something to say about it.
fn is_open(answer: &Load) -> bool {
    !matches!(answer, Load::Ready(_))
}

fn waiting(lines: usize, look: &Look) -> Vec<El> {
    let count = lines * across(look);
    rows((0..count).map(|_| blank_card(look)).collect(), look)
}

fn unreachable(error: &str, look: &Look) -> El {
    col()
        .key("unreachable")
        .gap(GAP)
        .items_start()
        .child(
            text("Can't reach skills.sh")
                .font(look.font(13.0, 600.0))
                .color(look.ink),
        )
        .child(line(error, look).selectable(true))
        .child(
            side_button("try-again", "Try again", true, look)
                .on_press(|state: &mut State, _: &mut Tx| state.try_again()),
        )
}

fn show_more(look: &Look) -> El {
    row().w_full().center().child(
        text_button("more", "Show more", look)
            .h(look.px(34.0))
            .on_press(|state: &mut State, _: &mut Tx| state.show_more()),
    )
}

/// How many cards fit side by side.
fn across(look: &Look) -> usize {
    let room = look.window.0 - look.px(sidebar::WIDTH) - 2.0 * SIDES;
    let fits = |across: &u8| {
        let across = f32::from(*across);
        across * look.px(NARROWEST) + (across - 1.0) * GAP <= room
    };
    (1..=MOST).rev().find(fits).unwrap_or(1).into()
}

fn rows(cards: Vec<El>, look: &Look) -> Vec<El> {
    let across = across(look);
    let mut cards = cards.into_iter();
    let mut rows = Vec::new();
    loop {
        let mut cells: Vec<El> = cards.by_ref().take(across).collect();
        if cells.is_empty() {
            return rows;
        }
        while cells.len() < across {
            cells.push(el());
        }
        let cells = cells
            .into_iter()
            .map(|cell| col().w(0.0).grow(1.0).child(cell));
        rows.push(row().w_full().gap(GAP).children(cells));
    }
}

fn frame(look: &Look) -> El {
    col()
        .h(look.px(102.0))
        .padding(14.0)
        .gap(look.px(9.0))
        .radius(10.0)
        .fill(look.card)
        .border(1.0, look.line)
}

fn blank_card(look: &Look) -> El {
    let bar = |width: f32, height: f32| {
        el().w(look.px(width))
            .h(look.px(height))
            .radius(4.0)
            .fill(look.hover)
    };
    frame(look)
        .child(
            row()
                .gap(10.0)
                .items_center()
                .child(bar(32.0, 32.0).radius(look.px(16.0)))
                .child(
                    col()
                        .gap(7.0)
                        .child(bar(120.0, 11.0))
                        .child(bar(160.0, 9.0)),
                ),
        )
        .child(bar(230.0, 10.0))
}

fn card(at: usize, find: &Find, adding: &Adding, overview: &Overview, look: &Look) -> El {
    let browse = &adding.browse;
    let name = find.name.as_str();
    let listing = Browse::listing(find);
    let owner = listing.map(Browse::owner).unwrap_or_default();
    let about = browse.about(find);
    let used = listing.and_then(|listing| {
        if browse.shelf == Shelf::ThisWeek && listing.weekly > 0 {
            Some(format!("\u{a0}· {} this week", short(listing.weekly)))
        } else {
            (listing.installs > 0).then(|| format!("\u{a0}· {} installs", short(listing.installs)))
        }
    });
    let small = |words: &str| {
        text(words)
            .font(look.font(12.0, 400.0))
            .font_features([(*b"tnum", 1)])
            .color(look.muted)
    };
    let names = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(
            text(name)
                .key("name")
                .font(look.font(13.5, 600.0))
                .color(look.ink)
                .truncate()
                .help_when_truncated(name),
        )
        .child(
            row()
                .w_full()
                .child(
                    small(&find.from)
                        .key("from-where")
                        .min_w(0.0)
                        .truncate()
                        .help_when_truncated(find.from.as_str()),
                )
                .children(used.map(|used| small(&used).key("used").shrink_by(0.0))),
        );
    let page = listing.map(|listing| {
        let url = format!("https://www.skills.sh/{}", listing.id());
        let label = format!("Read about {name} on skills.sh");
        icon_button(
            &format!("open-{at}"),
            &label,
            &icons::OPEN,
            28.0,
            14.0,
            false,
            look,
        )
        .on_press(move |state: &mut State, tx: &mut Tx| {
            if let Err(error) = tx.open_url(&url) {
                state.outcome = Some(Outcome::failed(&error));
            }
        })
    });
    let words = about.map(|about| {
        text(about)
            .key("about")
            .font(rune::tok::TextStyle {
                line_height: look.px(17.0),
                ..look.font(12.5, 400.0)
            })
            .color(look.muted)
            .w_full()
            .wrap()
            .max_lines(2)
            .help_when_truncated(about)
    });
    let considered = find.clone();
    frame(look)
        .key(format!("card-{at}"))
        .role("group")
        .label(name)
        .hover_delays(RESTED, Duration::ZERO)
        .on_hover_change(move |state: &mut State, over: bool, _: &mut Tx| {
            if over {
                state.consider(&considered);
            }
        })
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(picture(owner, browse, look))
                .child(names)
                .child(
                    row()
                        .gap(2.0)
                        .items_center()
                        .children(page)
                        .child(add_button(at, find, adding, overview, look)),
                ),
        )
        .children(words)
}

fn add_button(at: usize, find: &Find, adding: &Adding, overview: &Overview, look: &Look) -> El {
    let name = find.name.as_str();
    if overview.has(&find.name) {
        return row()
            .key(format!("has-{at}"))
            .label(format!("{name} is in your library"))
            .h(look.px(24.0))
            .px(8.0)
            .radius(look.px(12.0))
            .fill(look.tint)
            .gap(5.0)
            .items_center()
            .child(
                icon(&icons::CHECK, look.px(12.0))
                    .key("icon")
                    .color(look.accent)
                    .a11y_hidden(),
            )
            .child(
                text("In library")
                    .key("label")
                    .font(look.font(12.0, 550.0))
                    .color(look.accent)
                    .a11y_hidden(),
            );
    }
    let key = format!("add-{at}");
    if adding.ahead.wants(find) {
        return side_button(&key, "Adding…", false, look)
            .h(look.px(28.0))
            .px(11.0)
            .label(format!("Adding {name}"));
    }
    let find = find.clone();
    side_button(&key, "Add", true, look)
        .h(look.px(28.0))
        .px(13.0)
        .label(format!("Add {name}"))
        .on_press(move |state: &mut State, _: &mut Tx| state.add_one(find.clone()))
}

/// The picture of the account, or its first letter until there is one.
fn picture(owner: &str, browse: &Browse, look: &Look) -> El {
    let round = el()
        .size(look.px(32.0), look.px(32.0))
        .shrink_by(0.0)
        .radius(look.px(16.0))
        .a11y_hidden();
    match browse.pictures.get(owner) {
        Some(Some(pixels)) => round
            .pixels_fit(pixels, SurfaceFit::Fill)
            .border(1.0, look.line),
        _ => {
            let letter: String = owner.chars().take(1).flat_map(char::to_uppercase).collect();
            round
                .fill(look.selected)
                .center()
                .child(text(letter).font(look.font(13.0, 600.0)).color(look.muted))
        }
    }
}

fn short(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => format!("{}K", count / 1_000),
        _ => format!("{}.{}M", count / 1_000_000, count / 100_000 % 10),
    }
}
