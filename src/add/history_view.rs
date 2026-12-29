//! What was done before, newest first, each with a way back while there is one.

use am_core::storage::Timestamp;
use am_core::{Did, Overview, Past};
use rune::{El, Tx, col, icon, row, text};

use crate::add::view::boxed;
use crate::controls::{line, side_button, text_button};
use crate::icons;
use crate::outcome::named;
use crate::state::State;
use crate::status::{ago, several};
use crate::theme::Look;

const PORTION: usize = 50;

pub(crate) fn view(state: &State, overview: &Overview, look: &Look) -> El {
    let page = col().key("history").w_full().gap(look.px(10.0));
    let past = match &overview.history {
        Ok(past) if past.is_empty() => {
            return page.child(
                line(
                    "Nothing yet. What you add, import or remove is listed here, and you can undo it.",
                    look,
                )
                .key("no-history"),
            );
        }
        Ok(past) => past,
        Err(error) => {
            return page.child(
                line(&format!("Can't read the history: {error}"), look)
                    .color(look.danger)
                    .selectable(true),
            );
        }
    };
    let room = (state.adding.older + 1) * PORTION;
    let now = Timestamp::now();
    let rows = past.iter().take(room).enumerate().map(|(at, one)| {
        let row = entry(at, one, now, state, overview, look);
        if at == 0 {
            row
        } else {
            row.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
        }
    });
    let more = (past.len() > room).then(|| {
        row().w_full().center().child(
            text_button("older", "Show older", look)
                .h(look.px(34.0))
                .on_press(|state: &mut State, _: &mut Tx| state.adding.older += 1),
        )
    });
    page.child(boxed("actions", look).children(rows))
        .children(more)
}

fn entry(
    at: usize,
    past: &Past,
    now: Timestamp,
    state: &State,
    overview: &Overview,
    look: &Look,
) -> El {
    let (sign, colour, did) = match past.did {
        Did::Added => (&icons::PLUS, look.accent, "Added"),
        Did::Imported => (&icons::PLUS, look.accent, "Imported"),
        Did::Removed => (&icons::TRASH, look.danger, "Removed"),
        Did::PutBack => (&icons::BACK, look.accent, "Put back"),
        Did::Updated => (&icons::SYNC, look.muted, "Updated"),
        Did::Given => (&icons::PLUS, look.accent, "Gave"),
        Did::Taken => (&icons::MINUS, look.muted, "Took back"),
    };
    let title = format!("{did} {}", named(&past.skills));
    let about = about(past, overview);
    let words = col()
        .key("what")
        .grow(1.0)
        .min_w(0.0)
        .gap(look.px(2.0))
        .child(
            text(title.as_str())
                .key("did")
                .font(look.font(13.0, 600.0))
                .color(look.ink)
                .truncate()
                .help_when_truncated(title.as_str()),
        )
        .children((!about.is_empty()).then(|| {
            text(about.as_str())
                .key("details")
                .font(look.font(12.0, 400.0))
                .color(look.muted)
                .truncate()
                .help_when_truncated(about.as_str())
        }));
    let when = text(ago(past.at, now))
        .key("status")
        .font(look.font(12.0, 400.0))
        .font_features([(*b"tnum", 1)])
        .color(look.muted)
        .shrink_by(0.0);
    row()
        .key(format!("past-{at}"))
        .role("group")
        .label(title.as_str())
        .w_full()
        .min_h(look.px(54.0))
        .px(14.0)
        .py(look.px(8.0))
        .gap(12.0)
        .items_center()
        .child(
            icon(sign, look.px(16.0))
                .key("icon")
                .color(colour)
                .shrink_by(0.0)
                .a11y_hidden(),
        )
        .child(words)
        .child(when)
        .child(
            row()
                .w(look.px(86.0))
                .shrink_by(0.0)
                .justify_end()
                .children(way_back(at, past, state, look)),
        )
}

/// The names when the title only counts them, then who got them.
fn about(past: &Past, overview: &Overview) -> String {
    let mut parts = Vec::new();
    if !past.agents.is_empty() {
        let names: Vec<&str> = overview
            .agents
            .iter()
            .filter(|agent| past.agents.contains(&agent.key))
            .map(|agent| agent.name.as_str())
            .collect();
        let to = if past.did == Did::Taken { "From" } else { "To" };
        parts.push(if names.len() == past.agents.len() && names.len() <= 3 {
            format!("{to} {}", names.join(", "))
        } else {
            format!("{to} {}", several(past.agents.len(), "agent", "agents"))
        });
    }
    if past.skills.len() > 2 {
        let names: Vec<&str> = past.skills.iter().map(|name| name.as_str()).collect();
        parts.push(names.join(", "));
    }
    parts.join(" · ")
}

fn way_back(at: usize, past: &Past, state: &State, look: &Look) -> Option<El> {
    if past.undoable == 0 {
        return None;
    }
    let (words, left) = match past.did {
        Did::Removed => ("Put back", "can be put back"),
        Did::Given | Did::Taken => ("Undo", "can be undone"),
        _ => ("Undo", "still in your library"),
    };
    let all = past.skills.len();
    let action = past.id;
    let free = !state.skills.changes.is_undoing(action);
    let button = side_button(&format!("undo-{at}"), words, free, look)
        .h(look.px(28.0))
        .px(11.0)
        .label(format!("{words}: {}", named(&past.skills)));
    let button = if past.undoable < all {
        button.help(format!("{} of {all} {left}", past.undoable))
    } else {
        button
    };
    Some(if free {
        button.on_press(move |state: &mut State, _: &mut Tx| state.undo(action))
    } else {
        button
    })
}
