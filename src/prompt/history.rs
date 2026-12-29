//! Snapshot history list and unified line diff rendering for the agent inspector.

use am_core::prompts::{FileState, Snapshot};
use am_core::storage::Timestamp;
use rune::{Color, El, Tx, col, row, spacer, text};

use crate::controls::{line, side_button, text_button};
use crate::prompt::diff::{self, LineKind, Row};
use crate::prompt::{SnapshotText, SnapshotsLoad};
use crate::state::State;
use crate::status::{ago, several};
use crate::theme::Look;

pub(super) fn history_tab(state: &State, file: &FileState, surface: Color, look: &Look) -> El {
    let Some(loaded) = state.prompt.snapshots.get(&file.path) else {
        return empty_history("Loading saved snapshots…", surface, look);
    };
    match loaded {
        SnapshotsLoad::Loading => empty_history("Loading saved snapshots…", surface, look),
        SnapshotsLoad::Failed(error) => col()
            .key("history-failed")
            .w_full()
            .px(14.0)
            .py(look.px(16.0))
            .radius(9.0)
            .fill(surface)
            .border(1.0, look.line)
            .child(line(error, look).color(look.danger).selectable(true)),
        SnapshotsLoad::Ready(list) if list.is_empty() => empty_history(
            "No snapshots yet. Every sync saves the previous version of this file before writing.",
            surface,
            look,
        ),
        SnapshotsLoad::Ready(list) => {
            let now = Timestamp::now();
            let rows = list
                .iter()
                .enumerate()
                .map(|(at, snapshot)| snapshot_row(state, file, snapshot, at, now, surface, look));
            col()
                .key("history-tab")
                .w_full()
                .gap(look.px(10.0))
                .child(line(
                    "Up to 50 previous versions of this file are kept locally.",
                    look,
                ))
                .child(
                    col()
                        .w_full()
                        .radius(9.0)
                        .fill(surface)
                        .border(1.0, look.line)
                        .clip_x()
                        .children(rows),
                )
        }
    }
}

fn empty_history(words: &str, surface: Color, look: &Look) -> El {
    col()
        .key("history-empty")
        .w_full()
        .px(16.0)
        .py(look.px(24.0))
        .radius(9.0)
        .fill(surface)
        .border(1.0, look.line)
        .child(line(words, look))
}

fn snapshot_row(
    state: &State,
    file: &FileState,
    snapshot: &Snapshot,
    at: usize,
    now: Timestamp,
    surface: Color,
    look: &Look,
) -> El {
    let open = state.prompt.open_snapshot == Some(at);
    let when = ago(snapshot.at(), now);
    let detail = if snapshot.digest().is_some() {
        "Saved file"
    } else {
        "No file existed"
    };
    let cmp_snap = snapshot.clone();
    let restore_snap = snapshot.clone();
    let seen = file.disk.digest().cloned();

    let compare = text_button(&format!("snap-compare-{at}"), "Compare", look)
        .h(look.px(26.0))
        .px(8.0)
        .on_press(move |state: &mut State, _: &mut Tx| {
            state.toggle_snapshot_compare(at, cmp_snap.clone());
        });
    let compare = if open {
        compare.fill(look.selected)
    } else {
        compare
    };

    let restore = side_button(
        &format!("snap-restore-{at}"),
        "Restore",
        !state.prompt.syncing,
        look,
    )
    .h(look.px(26.0))
    .px(9.0);
    let restore = if state.prompt.syncing {
        restore
    } else {
        restore.on_press(move |state: &mut State, _: &mut Tx| {
            state.restore_prompt_snapshot(restore_snap.clone(), seen.clone());
        })
    };

    let diff_el = open.then(|| snapshot_diff(state, file, snapshot, surface, look));

    let item = col()
        .w_full()
        .child(
            row()
                .w_full()
                .min_h(look.px(42.0))
                .px(12.0)
                .py(look.px(8.0))
                .gap(8.0)
                .items_center()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(look.px(1.0))
                        .child(
                            text(when)
                                .font(look.font(12.5, 550.0))
                                .font_features([(*b"tnum", 1)])
                                .color(look.ink),
                        )
                        .child(text(detail).font(look.font(11.5, 400.0)).color(look.muted)),
                )
                .child(compare)
                .child(restore),
        )
        .children(diff_el);

    if at == 0 {
        item
    } else {
        item.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
    }
}

fn snapshot_diff(
    state: &State,
    file: &FileState,
    snapshot: &Snapshot,
    surface: Color,
    look: &Look,
) -> El {
    let current = file.disk.text().unwrap_or("");
    let content = match snapshot.digest() {
        None => Ok(""),
        Some(digest) => match state.prompt.snapshot_texts.get(digest.as_str()) {
            Some(SnapshotText::Ready(text)) => Ok(text.as_str()),
            Some(SnapshotText::Failed(error)) => Err(error.as_str()),
            Some(SnapshotText::Loading) | None => {
                return col()
                    .w_full()
                    .px(12.0)
                    .pb(12.0)
                    .child(line("Loading snapshot…", look));
            }
        },
    };
    let inner = match content {
        Ok(old_text) => diff_view(
            "snapshot-diff",
            current,
            old_text,
            "Current vs. snapshot",
            surface,
            look,
        ),
        Err(error) => line(error, look).color(look.danger),
    };
    col()
        .w_full()
        .px(12.0)
        .pb(12.0)
        .pt(8.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], look.line.alpha(0.6))
        .child(inner)
}

pub(super) fn diff_view(
    key: &str,
    old: &str,
    new: &str,
    heading: &str,
    surface: Color,
    look: &Look,
) -> El {
    let (rows, stats) = diff::unified(old, new);
    let summary = row()
        .gap(8.0)
        .items_center()
        .children((stats.added > 0).then(|| {
            text(format!("+{}", stats.added))
                .font(look.font(11.5, 600.0).mono())
                .color(look.accent)
        }))
        .children((stats.removed > 0).then(|| {
            text(format!("-{}", stats.removed))
                .font(look.font(11.5, 600.0).mono())
                .color(look.danger)
        }));

    let body = if rows.is_empty() {
        col()
            .w_full()
            .px(12.0)
            .py(look.px(12.0))
            .child(line("No text differences.", look))
    } else {
        col()
            .w_full()
            .py(look.px(4.0))
            .children(rows.into_iter().map(|entry| diff_row(entry, look)))
    };

    col()
        .key(key)
        .w_full()
        .gap(look.px(8.0))
        .child(
            row()
                .w_full()
                .items_center()
                .child(text(heading).font(look.font(12.0, 600.0)).color(look.muted))
                .child(spacer())
                .child(summary),
        )
        .child(
            col()
                .w_full()
                .radius(9.0)
                .fill(surface)
                .border(1.0, look.line)
                .clip_x()
                .child(body),
        )
}

fn diff_row(entry: Row, look: &Look) -> El {
    match entry {
        Row::Skipped(count) => row()
            .w_full()
            .px(10.0)
            .py(look.px(4.0))
            .fill(look.hover.alpha(0.45))
            .child(
                text(format!("{} unchanged", several(count, "line", "lines")))
                    .font(look.font(11.0, 500.0))
                    .color(look.muted),
            ),
        Row::Line(line_data) => {
            let (sign, fill, sign_color, text_color) = match line_data.kind {
                LineKind::Same => (" ", look.page.alpha(0.0), look.muted, look.muted),
                LineKind::Removed => ("-", look.danger.alpha(0.13), look.danger, look.ink),
                LineKind::Added => ("+", look.accent.alpha(0.13), look.accent, look.ink),
            };
            let number = line_data
                .new_num
                .or(line_data.old_num)
                .map_or_else(String::new, |n| n.to_string());
            let content = if line_data.text.is_empty() {
                " "
            } else {
                line_data.text.as_str()
            };
            row()
                .w_full()
                .px(8.0)
                .py(look.px(2.0))
                .gap(6.0)
                .items_start()
                .fill(fill)
                .child(
                    text(number)
                        .w(look.px(24.0))
                        .shrink_by(0.0)
                        .font(look.font(11.0, 450.0).mono())
                        .color(look.muted),
                )
                .child(
                    text(sign)
                        .w(look.px(10.0))
                        .shrink_by(0.0)
                        .font(look.font(12.0, 600.0).mono())
                        .color(sign_color),
                )
                .child(
                    text(content)
                        .font(look.font(12.0, 400.0).mono().lh(look.px(17.5)))
                        .color(text_color)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap()
                        .selectable(true),
                )
        }
    }
}
