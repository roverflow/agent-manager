use std::collections::BTreeSet;

use am_core::{AgentOverview, Find, Finds, Overview};
use rune::{
    El, FileDialogOptions, LiveRegion, ScrollSpec, TextEdit, Tx, auto_grow, col, row, spacer, text,
    text_input,
};

use crate::add::{Adding, Tab, Work, browse_view, history_view};
use crate::controls::{checkbox, heading, line, main_button, pressable, side_button, text_button};
use crate::outcome::{Outcome, problem};
use crate::state::State;
use crate::status::several;
use crate::theme::Look;

pub(crate) const SIDES: f32 = 28.0;
const ROW: f32 = 34.0;
const EXAMPLES: [&str; 3] = [
    "anthropics/skills",
    "vercel-labs/agent-skills",
    "mattpocock/skills",
];

pub(crate) fn view(state: &State, overview: &Overview, look: &Look) -> El {
    let adding = &state.adding;
    let content = col()
        .key("content")
        .w_full()
        .child(heading("Add skills", look))
        .child(tabs(adding, overview, look))
        .child(match adding.tab {
            Tab::Discover => browse_view::view(adding, overview, look),
            Tab::Links => links(adding, look),
            Tab::Computer => computer(adding, overview, look),
            Tab::History => history_view::view(state, overview, look),
        })
        .children(picks(adding, overview, look));
    let content = col()
        .key("page")
        .role("main")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(col().w_full().pt(26.0).pb(28.0).px(SIDES).child(content));
    let foot = (!adding.skills().is_empty()).then(|| foot(state, overview, look));
    let choosing = adding.choosing_agents && adding.tab == Tab::Discover;
    col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .fill(look.page)
        .child(content)
        .children(
            state
                .outcome
                .as_ref()
                .map(|outcome| outcome.bar(adding.tab != Tab::History, look)),
        )
        .children(foot)
        .children(choosing.then(|| browse_view::choose_agents(state, overview, look)))
}

fn tabs(adding: &Adding, overview: &Overview, look: &Look) -> El {
    let found = match &adding.finds {
        Some((Tab::Links, finds)) if adding.tab != Tab::Links => finds.skills.len(),
        _ => 0,
    };
    let all = [
        (Tab::Discover, "tab-discover", "Discover", 0),
        (Tab::Links, "tab-links", "From GitHub", found),
        (
            Tab::Computer,
            "tab-computer",
            "On this computer",
            overview.importable,
        ),
        (Tab::History, "tab-history", "History", 0),
    ];
    row()
        .key("tabs")
        .role("tablist")
        .w_full()
        .mt(look.px(14.0))
        .mb(look.px(20.0))
        .gap(22.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
        .children(all.map(|(tab, key, name, count)| {
            let on = adding.tab == tab;
            let ink = if on { look.ink } else { look.muted };
            let spoken = match count {
                0 => name.to_owned(),
                count => format!("{name}, {}", several(count, "skill", "skills")),
            };
            let button = row()
                .key(key)
                .label(spoken)
                .h(look.px(36.0))
                .gap(6.0)
                .items_center()
                .hover_group()
                .checked(on)
                .border_sides(
                    [0.0, 0.0, 2.0, 0.0],
                    if on {
                        look.accent
                    } else {
                        look.page.alpha(0.0)
                    },
                )
                .child(
                    text(name)
                        .key("label")
                        .font(look.font(13.0, if on { 600.0 } else { 500.0 }))
                        .color(ink)
                        .group_color(look.ink)
                        .a11y_hidden(),
                )
                .children((count > 0).then(|| {
                    text(count.to_string())
                        .key("status")
                        .font(look.font(12.0, 550.0))
                        .font_features([(*b"tnum", 1)])
                        .color(look.accent)
                        .a11y_hidden()
                }));
            pressable(button, look, 2.0)
                .role("tab")
                .on_press(move |state: &mut State, _: &mut Tx| state.adding.tab = tab)
        }))
}

/// Skills that are on this computer already, one button away.
struct Offer {
    key: &'static str,
    title: String,
    about: &'static str,
    button: &'static str,
    busy: &'static str,
    work: Work,
}

fn computer(adding: &Adding, overview: &Overview, look: &Look) -> El {
    let offers = [
        (overview.importable > 0).then(|| Offer {
            key: "import",
            title: format!(
                "{} your agents already have",
                several(overview.importable, "skill", "skills")
            ),
            about: "Moves them into your library, so you can give them to any agent. The \
                    originals go to the trash.",
            button: "Import",
            busy: "Importing…",
            work: Work::Import,
        }),
        Some(Offer {
            key: "folders",
            title: "Skills in a folder".into(),
            about: "Choose one or more folders. You'll see the skills inside and pick the ones \
                    you want.",
            button: "Choose folders",
            busy: "Looking…",
            work: Work::Find,
        }),
    ];
    let rows = offers.into_iter().flatten().enumerate().map(|(at, offer)| {
        let row = offer.row(adding, look);
        if at == 0 {
            row
        } else {
            row.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
        }
    });
    col()
        .key("computer")
        .gap(look.px(10.0))
        .child(boxed("offers", look).children(rows))
}

impl Offer {
    fn row(&self, adding: &Adding, look: &Look) -> El {
        let words = if adding.is_busy_with(self.work) {
            self.busy
        } else {
            self.button
        };
        let work = self.work;
        let free = adding.busy.is_none();
        let button = side_button(self.key, words, free, look);
        let button = if free {
            button.on_press(move |state: &mut State, tx: &mut Tx| match work {
                Work::Import => state.import(),
                Work::Find | Work::Add | Work::AddOne => choose_folders(tx),
            })
        } else {
            button
        };
        row()
            .w_full()
            .px(14.0)
            .py(look.px(12.0))
            .gap(20.0)
            .items_center()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(look.px(2.0))
                    .child(
                        text(self.title.as_str())
                            .font(look.font(13.0, 600.0))
                            .color(look.ink)
                            .wrap(),
                    )
                    .child(line(self.about, look)),
            )
            .child(button)
    }
}

pub(crate) fn boxed(key: &str, look: &Look) -> El {
    col()
        .key(key)
        .w_full()
        .radius(9.0)
        .fill(look.card)
        .border(1.0, look.line)
        .clip_x()
        .clip_y()
}

/// Looking at repositories: the links, or one of a few to start with.
fn links(adding: &Adding, look: &Look) -> El {
    let field = text_input(&adding.text, look.font(13.0, 400.0))
        .key("from")
        .label("Links to repositories")
        .placeholder("https://github.com/anthropics/skills", look.muted)
        .color(look.ink)
        .caret_color(look.ink)
        .w_full()
        .min_h(look.px(54.0))
        .px(12.0)
        .py(look.px(10.0))
        .on_edit(|state: &mut State| &mut state.adding.text)
        .on_submit(|state: &mut State, _: &mut Tx| state.find());
    let finding = adding.is_busy_with(Work::Find);
    let ready = adding.busy.is_none() && !adding.text.text.trim().is_empty();
    let words = if finding { "Looking…" } else { "Show skills" };
    let find = if adding.skills().is_empty() {
        main_button("find", words, ready, look)
    } else {
        side_button("find", words, ready, look)
    };
    let find = if ready {
        find.on_press(|state: &mut State, _: &mut Tx| state.find())
    } else {
        find
    };
    let stop = finding.then(|| {
        text_button("stop", "Stop", look)
            .h(look.px(32.0))
            .on_press(|state: &mut State, _: &mut Tx| state.stop())
    });
    let empty = adding.text.text.is_empty() && adding.busy.is_none();
    let examples = empty.then(|| {
        row()
            .key("examples")
            .flex_wrap()
            .gap(6.0)
            .items_center()
            .child(line("Or start with", look).mr(4.0))
            .children(EXAMPLES.map(|repository| {
                side_button(
                    &format!("try-{}", repository.replace('/', ":")),
                    repository,
                    true,
                    look,
                )
                .h(look.px(28.0))
                .px(10.0)
                .on_press(move |state: &mut State, _: &mut Tx| {
                    state.adding.text = TextEdit::new(repository);
                    state.find();
                })
            }))
    });
    col()
        .key("links")
        .gap(look.px(12.0))
        .child(line(
            "Paste GitHub links, one on each line. You'll see the skills inside and pick the ones you want.",
            look,
        ))
        .child(field_box(auto_grow(field, 2, 8), look))
        .child(row().gap(8.0).items_center().child(find).children(stop))
        .children(examples)
}

pub(crate) fn field_box(field: El, look: &Look) -> El {
    col()
        .key("field")
        .w_full()
        .radius(8.0)
        .fill(look.card)
        .border(1.0, look.edge)
        .hover_border(look.muted)
        .focus_within_ring(2.0, -1.0, look.accent)
        .clip_x()
        .clip_y()
        .child(field)
}

fn choose_folders(tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Choose folders with skills".into(),
        ..FileDialogOptions::default()
    };
    tx.open_folders(
        options,
        |state: &mut State, chosen, _: &mut Tx| match chosen {
            Ok(Some(folders)) => state.find_in(&folders),
            Ok(None) => {}
            Err(error) => state.outcome = Some(Outcome::failed(&error)),
        },
    );
}

/// What was found at links or in folders, to pick from.
fn picks(adding: &Adding, overview: &Overview, look: &Look) -> Option<El> {
    let finds: &Finds = match &adding.finds {
        Some((tab, finds)) if *tab == adding.tab => finds,
        _ => return None,
    };
    let count = finds.skills.len();
    let title = match count {
        0 => "No skills found there".to_owned(),
        count => format!("{} found", several(count, "skill", "skills")),
    };
    let pickable = adding.pickable(overview);
    let picked = adding.picks(overview);
    let choose = pickable.len() > 1 && !adding.is_busy_with(Work::Add);
    let toggle_all = choose.then(|| {
        let all = picked.len() == pickable.len();
        let words = if all { "Clear all" } else { "Select all" };
        text_button("toggle-all", words, look).mr(-8.0).on_press(
            move |state: &mut State, _: &mut Tx| {
                state.adding.picked = if all {
                    BTreeSet::new()
                } else {
                    pickable.clone()
                };
            },
        )
    });
    let heading = row()
        .w_full()
        .mt(look.px(20.0))
        .min_h(look.px(26.0))
        .items_center()
        .child(
            text(title)
                .key("count")
                .live_region(LiveRegion::Polite)
                .font(look.font(13.0, 600.0))
                .color(look.ink),
        )
        .child(spacer())
        .children(toggle_all);
    let rows = finds.skills.iter().enumerate().map(|(at, find)| {
        let known = overview.has(&find.name);
        found(at, find, picked.contains(&at), known, adding, look)
    });
    let problems = finds.problems.iter().map(|(typed, error)| {
        let error = error.to_string();
        if error.contains(typed.as_str()) {
            problem(&error, look)
        } else {
            problem(&format!("{typed}: {error}"), look)
        }
    });
    let results = col()
        .key("results")
        .w_full()
        .gap(look.px(8.0))
        .child(heading)
        .children(problems)
        .children((count > 0).then(|| boxed("finds", look).children(rows)));
    Some(results)
}

fn found(at: usize, find: &Find, picked: bool, known: bool, adding: &Adding, look: &Look) -> El {
    let free = !known && !adding.is_busy_with(Work::Add);
    let name = find.name.as_str();
    let aside = known.then_some("In library");
    let about = find.about.as_deref().unwrap_or(&find.from);
    let mut spoken = format!("{name}, {about}");
    if let Some(aside) = &aside {
        spoken = format!("{spoken}, {aside}");
    }
    let row = checkbox(&format!("find-{at}"), &spoken, picked, free, look)
        .w_full()
        .h(look.px(ROW))
        .px(14.0)
        .help(match &find.about {
            Some(about) => format!("{about}\n{}", find.from),
            None => find.from.clone(),
        })
        .child(
            text(name)
                .key("label")
                .font(look.font(13.0, 500.0))
                .color(if known { look.muted } else { look.ink })
                .max_w(look.px(240.0))
                .truncate()
                .a11y_hidden(),
        )
        .child(
            text(about)
                .key("about")
                .font(look.font(12.0, 400.0))
                .color(look.muted)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        )
        .children(aside.map(|aside| {
            text(aside)
                .key("status")
                .font(look.font(12.0, 450.0))
                .font_features([(*b"tnum", 1)])
                .color(look.muted)
                .shrink_by(0.0)
                .a11y_hidden()
        }));
    let row = if at == 0 {
        row
    } else {
        row.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
    };
    if free {
        row.on_press(move |state: &mut State, _: &mut Tx| state.adding.toggle(at))
    } else {
        row
    }
}

/// Who gets them and the button that does it, always in sight below a long list.
fn foot(state: &State, overview: &Overview, look: &Look) -> El {
    let adding = &state.adding;
    let adding_now = adding.is_busy_with(Work::Add);
    let agents = agent_boxes(state, overview, !adding_now, look);
    let agents = (!overview.agents.is_empty()).then(|| {
        col()
            .key("agents-to-give")
            .role("group")
            .label("Give them to")
            .gap(look.px(4.0))
            .child(
                text("Give them to")
                    .font(look.font(12.0, 400.0))
                    .color(look.muted),
            )
            .child(
                row()
                    .key("give")
                    .w_full()
                    .ml(-8.0)
                    .max_h(look.px(118.0))
                    .scroll(ScrollSpec::default())
                    .child(row().w_full().flex_wrap().gap(2.0).children(agents)),
            )
    });
    let picked = adding.picks(overview).len();
    let skills = several(picked, "skill", "skills");
    let (words, ready) = if adding_now {
        (format!("Adding {skills}…"), false)
    } else if picked == 0 {
        ("Select skills to add".into(), false)
    } else {
        (format!("Add {skills}"), adding.busy.is_none())
    };
    let button = main_button("add-picked", &words, ready, look);
    let button = if ready {
        button.on_press(|state: &mut State, _: &mut Tx| state.add_picked())
    } else {
        button
    };
    let given = adding.agents(overview).len();
    let beside = if adding_now {
        text_button("stop", "Stop", look)
            .h(look.px(32.0))
            .on_press(|state: &mut State, _: &mut Tx| state.stop())
    } else {
        let words = match given {
            0 => "to your library only".to_owned(),
            given => format!("to {}", several(given, "agent", "agents")),
        };
        text(words)
            .key("for")
            .font(look.font(13.0, 400.0))
            .color(look.muted)
    };
    col()
        .key("foot-add")
        .w_full()
        .px(SIDES)
        .py(14.0)
        .fill(look.card)
        .border_sides([1.0, 0.0, 0.0, 0.0], look.line)
        .child(
            col()
                .w_full()
                .gap(look.px(12.0))
                .children(agents)
                .child(row().gap(12.0).items_center().child(button).child(beside)),
        )
}

/// Every agent, to tick the ones that get new skills.
pub(crate) fn agent_boxes(state: &State, overview: &Overview, free: bool, look: &Look) -> Vec<El> {
    let adding = &state.adding;
    let boxed = |agent: &AgentOverview| {
        let on = !adding.without.contains(&agent.key);
        let key = agent.key.clone();
        let toggle = checkbox(
            &format!("give-{}", agent.key.0),
            &agent.name,
            on,
            free,
            look,
        )
        .h(look.px(28.0))
        .px(8.0)
        .radius(6.0)
        .gap(7.0)
        .child(
            state
                .logos
                .view(
                    &agent.icon.0,
                    agent.badge.as_ref().map(|b| b.0.as_str()),
                    &agent.name,
                    look,
                )
                .a11y_hidden(),
        )
        .child(
            text(agent.name.as_str())
                .key("label")
                .font(look.font(13.0, 400.0))
                .color(if on { look.ink } else { look.muted })
                .a11y_hidden(),
        );
        if free {
            toggle.on_press(move |state: &mut State, _: &mut Tx| state.adding.toggle_agent(&key))
        } else {
            toggle
        }
    };
    overview.agents.iter().map(boxed).collect()
}
