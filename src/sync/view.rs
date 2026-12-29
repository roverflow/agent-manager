use am_core::SyncOverview;
use am_core::backup::{Choice, Connection, Status, Version};
use am_core::storage::Timestamp;
use rune::{Color, El, ScrollSpec, Tx, col, el, icon, row, text, text_input};

use crate::add::{SIDES, field_box};
use crate::controls::{heading, line, main_button, side_button, text_button};
use crate::icons;
use crate::outcome::Outcome;
use crate::prompt::compact_path;
use crate::sidebar;
use crate::state::State;
use crate::status::{ago, several};
use crate::sync::{SyncLoad, SyncWork};
use crate::theme::Look;

pub(crate) fn view(state: &State, look: &Look) -> El {
    let page = row()
        .key("sync-page")
        .role("main")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .fill(look.page);
    let overview = match &state.sync.load {
        SyncLoad::Loading => return page.child(loading(look)),
        SyncLoad::Failed(error) => return page.child(failed(error, look)),
        SyncLoad::Ready(overview) => overview,
    };
    let page_width = look.window.0 - look.px(sidebar::WIDTH);
    let side_width = (page_width * 0.34).clamp(look.px(330.0), look.px(420.0));
    let beside = page_width - side_width >= look.px(440.0);

    let main_col = col()
        .key("sync-workspace")
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(header(state, overview, look))
        .child(workspace(state, overview, beside, look))
        .children(state.outcome.as_ref().map(|one| one.bar(false, look)));

    if !beside {
        return page.child(main_col);
    }
    page.child(main_col)
        .child(side_panel(state, overview, side_width, look))
}

fn loading(look: &Look) -> El {
    col()
        .key("sync-loading")
        .w_full()
        .grow(1.0)
        .pt(26.0)
        .px(SIDES)
        .gap(look.px(10.0))
        .child(heading("Sync", look))
        .child(line("Checking local history and remote status…", look))
}

fn failed(error: &str, look: &Look) -> El {
    col()
        .key("sync-failed")
        .w_full()
        .grow(1.0)
        .pt(26.0)
        .px(SIDES)
        .gap(look.px(8.0))
        .items_start()
        .child(heading("Can't check sync", look))
        .child(line(error, look).color(look.danger).selectable(true))
        .child(
            main_button("retry-sync", "Try again", true, look)
                .mt(look.px(6.0))
                .on_press(|state: &mut State, _: &mut Tx| state.load_sync()),
        )
}

fn header(state: &State, overview: &SyncOverview, look: &Look) -> El {
    let busy = state.sync.busy.is_some();
    let connected = matches!(overview.status.connection, Connection::Connected(_));
    let primary_label = match &state.sync.busy {
        Some(SyncWork::Sync) => "Syncing…",
        Some(SyncWork::Save) => "Saving…",
        Some(SyncWork::Connect) => "Connecting…",
        _ if connected => "Sync now",
        _ => "Save snapshot",
    };
    let primary_enabled = !busy;
    let primary =
        main_button("sync-primary", primary_label, primary_enabled, look).h(look.px(32.0));
    let primary = if primary_enabled {
        primary.on_press(move |state: &mut State, _: &mut Tx| {
            if connected {
                state.run_backup_sync();
            } else {
                state.save_backup_snapshot();
            }
        })
    } else {
        primary
    };

    let secondary = (connected && overview.status.uncommitted).then(|| {
        let btn = side_button("sync-save-local", "Save local", !busy, look).h(look.px(32.0));
        if busy {
            btn
        } else {
            btn.on_press(|state: &mut State, _: &mut Tx| state.save_backup_snapshot())
        }
    });

    row()
        .key("sync-header")
        .w_full()
        .shrink_by(0.0)
        .pt(24.0)
        .pb(16.0)
        .px(SIDES)
        .gap(12.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(look.px(2.0))
                .child(heading("Sync", look))
                .child(line(
                    "Local snapshots and Git sync for your skills and prompt.",
                    look,
                )),
        )
        .children(secondary)
        .child(primary)
}

fn workspace(state: &State, overview: &SyncOverview, beside: bool, look: &Look) -> El {
    let inline_side = (!beside).then(|| {
        col()
            .w_full()
            .gap(look.px(20.0))
            .child(remote_section(state, overview, look.card, look))
            .child(scope_section(overview, look.card, look))
    });
    col()
        .key("sync-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .pt(look.px(18.0))
                .pb(28.0)
                .px(SIDES)
                .gap(look.px(22.0))
                .child(status_card(&overview.status, look))
                .children(conflicts_section(state, &overview.status, look))
                .child(history_section(state, overview, look))
                .children(inline_side),
        )
}

fn status_card(status: &Status, look: &Look) -> El {
    let now = Timestamp::now();
    let (title, detail, tone, glyph) = if !status.conflicts.is_empty() {
        (
            format!(
                "{} need a choice",
                several(status.conflicts.len(), "skill", "skills")
            ),
            "The same skill changed on two computers. Pick which version to keep below.".to_owned(),
            look.warning,
            &icons::ALERT,
        )
    } else {
        match &status.connection {
            Connection::NotSetUp => (
                "Not backed up yet".to_owned(),
                "Save a local snapshot or connect a private Git repository to sync across machines."
                    .to_owned(),
                look.muted,
                &icons::INFO,
            ),
            Connection::Local => {
                let detail = if status.uncommitted {
                    "Uncommitted changes on this computer. Save a snapshot to record them."
                } else {
                    "History stays on this computer until you connect a Git remote."
                };
                (
                    "Local history active".to_owned(),
                    detail.to_owned(),
                    look.accent,
                    &icons::CHECK,
                )
            }
            Connection::Connected(_) => {
                let mut pending = Vec::new();
                if status.uncommitted {
                    pending.push("uncommitted edits".to_owned());
                }
                if status.ahead > 0 {
                    pending.push(format!("{} to send", several(status.ahead, "commit", "commits")));
                }
                if status.behind > 0 {
                    pending.push(format!(
                        "{} to pull",
                        several(status.behind, "update", "updates")
                    ));
                }
                if !pending.is_empty() {
                    (
                        "Changes waiting to sync".to_owned(),
                        format!("Pending: {}.", pending.join(", ")),
                        look.warning,
                        &icons::SYNC,
                    )
                } else {
                    let when = status
                        .last_sync
                        .map_or_else(|| "Not synced yet".to_owned(), |at| format!("Last synced {}", ago(at, now)));
                    ("Up to date".to_owned(), when, look.accent, &icons::CHECK)
                }
            }
        }
    };

    let highlighted = tone == look.warning;
    let border = if highlighted {
        tone.alpha(0.45)
    } else {
        look.line
    };
    let fill = if highlighted {
        tone.alpha(0.09)
    } else {
        look.card
    };

    row()
        .key("sync-status")
        .w_full()
        .px(16.0)
        .py(look.px(14.0))
        .gap(12.0)
        .items_start()
        .radius(10.0)
        .fill(fill)
        .border(1.0, border)
        .child(
            el().size(look.px(32.0), look.px(32.0))
                .radius(8.0)
                .shrink_by(0.0)
                .center()
                .fill(tone.alpha(0.14))
                .child(icon(glyph, look.px(15.0)).color(tone).a11y_hidden()),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(look.px(2.0))
                .child(
                    text(title)
                        .key("sync-status-title")
                        .font(look.font(14.0, 620.0))
                        .color(look.ink),
                )
                .child(line(&detail, look)),
        )
}

fn conflicts_section(state: &State, status: &Status, look: &Look) -> Option<El> {
    if status.conflicts.is_empty() {
        return None;
    }
    let busy = state.sync.busy.is_some();
    let rows = status.conflicts.iter().enumerate().map(|(at, name)| {
        let make = |suffix: &str, words: &str, choice: Choice| {
            let skill = name.clone();
            let btn = side_button(
                &format!("conflict-{suffix}-{}", name.as_str()),
                words,
                !busy,
                look,
            )
            .h(look.px(28.0))
            .px(10.0);
            if busy {
                btn
            } else {
                btn.on_press(move |state: &mut State, _: &mut Tx| {
                    state.resolve_backup_conflict(skill.clone(), choice);
                })
            }
        };
        let item = row()
            .key(format!("conflict-{}", name.as_str()))
            .w_full()
            .min_h(look.px(48.0))
            .px(14.0)
            .py(look.px(9.0))
            .gap(8.0)
            .items_center()
            .child(
                text(name.as_str())
                    .font(look.font(13.0, 600.0))
                    .color(look.ink)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(make("ours", "Keep local", Choice::Ours))
            .child(make("theirs", "Use remote", Choice::Theirs))
            .child(make("both", "Keep both", Choice::Both));
        if at == 0 {
            item
        } else {
            item.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
        }
    });

    Some(
        col()
            .key("sync-conflicts")
            .w_full()
            .gap(look.px(10.0))
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(
                        text("Conflicts to resolve")
                            .font(look.font(14.0, 620.0))
                            .color(look.ink),
                    )
                    .child(
                        text(status.conflicts.len().to_string())
                            .font(look.font(12.0, 600.0))
                            .font_features([(*b"tnum", 1)])
                            .color(look.warning),
                    ),
            )
            .child(
                col()
                    .w_full()
                    .radius(10.0)
                    .fill(look.card)
                    .border(1.0, look.warning.alpha(0.45))
                    .clip_x()
                    .children(rows),
            )
            .child(line(
                "Choices apply locally. Sync again to share the resolved skills with other machines.",
                look,
            )),
    )
}

fn history_section(state: &State, overview: &SyncOverview, look: &Look) -> El {
    let count = overview.versions.len();
    let body = if overview.versions.is_empty() {
        let busy = state.sync.busy.is_some();
        let save = side_button("first-snapshot", "Save first snapshot", !busy, look)
            .h(look.px(30.0))
            .px(12.0);
        let save = if busy {
            save
        } else {
            save.on_press(|state: &mut State, _: &mut Tx| state.save_backup_snapshot())
        };
        col()
            .key("sync-history-empty")
            .w_full()
            .py(look.px(28.0))
            .px(18.0)
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.line)
            .items_center()
            .gap(look.px(8.0))
            .child(
                text("No snapshots yet")
                    .font(look.font(13.5, 600.0))
                    .color(look.ink),
            )
            .child(line(
                "Snapshots record your skills, tags, presets, and global prompt in local Git history.",
                look,
            ))
            .child(save.mt(look.px(4.0)))
    } else {
        let now = Timestamp::now();
        let rows = overview
            .versions
            .iter()
            .enumerate()
            .map(|(at, version)| version_row(state, version, at, now, look));
        col()
            .key("sync-history")
            .w_full()
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.line)
            .clip_x()
            .children(rows)
    };

    col()
        .w_full()
        .gap(look.px(10.0))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text("Version history")
                        .font(look.font(14.0, 620.0))
                        .color(look.ink),
                )
                .children((count > 0).then(|| {
                    text(several(count, "snapshot", "snapshots"))
                        .font(look.font(12.0, 500.0))
                        .font_features([(*b"tnum", 1)])
                        .color(look.muted)
                })),
        )
        .child(body)
}

fn version_row(state: &State, version: &Version, at: usize, now: Timestamp, look: &Look) -> El {
    let busy = state.sync.busy.is_some();
    let confirming = state.sync.confirm_restore.as_ref() == Some(&version.id);
    let short = version.id.short().to_owned();
    let when = ago(version.at, now);

    let actions = if confirming {
        let id = version.id.clone();
        let msg = version.message.clone();
        let confirm = main_button(
            &format!("confirm-restore-{at}"),
            "Restore version",
            !busy,
            look,
        )
        .h(look.px(28.0))
        .px(10.0);
        let confirm = if busy {
            confirm
        } else {
            confirm.on_press(move |state: &mut State, _: &mut Tx| {
                state.restore_backup_version(id.clone(), msg.clone());
            })
        };
        let cancel = text_button(&format!("cancel-restore-{at}"), "Cancel", look)
            .h(look.px(28.0))
            .on_press(|state: &mut State, _: &mut Tx| state.sync.confirm_restore = None);
        row().gap(6.0).items_center().child(cancel).child(confirm)
    } else if at == 0 {
        row().items_center().child(
            text("Current")
                .font(look.font(12.0, 500.0))
                .color(look.accent),
        )
    } else {
        let id = version.id.clone();
        let restore = side_button(&format!("restore-{at}"), "Restore", !busy, look)
            .h(look.px(28.0))
            .px(10.0);
        let restore = if busy {
            restore
        } else {
            restore.on_press(move |state: &mut State, _: &mut Tx| {
                state.sync.confirm_restore = Some(id.clone());
            })
        };
        row().items_center().child(restore)
    };

    let main_row = row()
        .w_full()
        .min_h(look.px(48.0))
        .px(14.0)
        .py(look.px(9.0))
        .gap(12.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(look.px(2.0))
                .child(
                    text(version.message.as_str())
                        .font(look.font(13.0, 550.0))
                        .color(look.ink)
                        .truncate(),
                )
                .child(
                    row()
                        .gap(8.0)
                        .items_center()
                        .child(
                            text(when)
                                .font(look.font(11.5, 450.0))
                                .font_features([(*b"tnum", 1)])
                                .color(look.muted),
                        )
                        .child(
                            text(short)
                                .font(look.font(11.0, 450.0).mono())
                                .color(look.muted),
                        ),
                ),
        )
        .child(actions);

    let confirm_note = confirming.then(|| {
        row().w_full().px(14.0).pb(look.px(10.0)).child(line(
            "Current changes are saved in history first, so you can always switch back.",
            look,
        ))
    });

    let item = col()
        .key(format!("version-{at}"))
        .w_full()
        .child(main_row)
        .children(confirm_note);
    if at == 0 {
        item
    } else {
        item.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
    }
}

fn side_panel(state: &State, overview: &SyncOverview, width: f32, look: &Look) -> El {
    col()
        .key("sync-panel")
        .role("complementary")
        .label("Remote repository and backup details")
        .w(width)
        .h_full()
        .min_h(0.0)
        .shrink_by(0.0)
        .fill(look.card)
        .border_sides([0.0, 0.0, 0.0, 1.0], look.line)
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(
                    col()
                        .w_full()
                        .px(20.0)
                        .py(20.0)
                        .gap(look.px(22.0))
                        .child(remote_section(state, overview, look.page, look))
                        .child(scope_section(overview, look.page, look)),
                ),
        )
}

fn remote_section(state: &State, overview: &SyncOverview, surface: Color, look: &Look) -> El {
    let busy = state.sync.busy.is_some();
    let connected_url = match &overview.status.connection {
        Connection::Connected(url) => Some(url.as_str()),
        Connection::NotSetUp | Connection::Local => None,
    };

    let body = if let Some(url) = connected_url
        && !state.sync.editing_remote
    {
        let actions = if state.sync.confirm_disconnect {
            let confirm = side_button("confirm-disconnect", "Disconnect", !busy, look)
                .h(look.px(28.0))
                .px(10.0)
                .border(1.0, look.danger.alpha(0.55));
            let confirm = if busy {
                confirm
            } else {
                confirm.on_press(|state: &mut State, _: &mut Tx| state.disconnect_backup_remote())
            };
            let cancel = text_button("cancel-disconnect", "Cancel", look)
                .h(look.px(28.0))
                .on_press(|state: &mut State, _: &mut Tx| state.sync.confirm_disconnect = false);
            col()
                .w_full()
                .gap(look.px(8.0))
                .child(line(
                    "Disconnect this machine from the remote? Your local snapshots stay intact.",
                    look,
                ))
                .child(row().gap(8.0).items_center().child(confirm).child(cancel))
        } else {
            let change = side_button("change-remote", "Change", !busy, look)
                .h(look.px(28.0))
                .px(10.0);
            let change = if busy {
                change
            } else {
                let current = url.to_owned();
                change.on_press(move |state: &mut State, _: &mut Tx| {
                    state.sync.remote_input = rune::TextEdit::new(&current);
                    state.sync.editing_remote = true;
                })
            };
            let disconnect = text_button("disconnect-remote", "Disconnect", look)
                .h(look.px(28.0))
                .on_press(|state: &mut State, _: &mut Tx| state.sync.confirm_disconnect = true);
            row()
                .gap(8.0)
                .items_center()
                .child(change)
                .child(disconnect)
        };

        col()
            .w_full()
            .px(14.0)
            .py(look.px(12.0))
            .gap(look.px(10.0))
            .radius(9.0)
            .fill(surface)
            .border(1.0, look.line)
            .child(
                text(url)
                    .key("remote-url")
                    .font(look.font(12.0, 500.0).mono())
                    .color(look.ink)
                    .wrap()
                    .selectable(true),
            )
            .child(actions)
    } else {
        let can_connect = !state.sync.remote_input.text.trim().is_empty() && !busy;
        let field = text_input(&state.sync.remote_input, look.font(12.5, 400.0).mono())
            .single_line()
            .key("remote-input")
            .label("Git remote URL")
            .placeholder("git@github.com:you/skills.git", look.muted)
            .color(look.ink)
            .caret_color(look.ink)
            .grow(1.0)
            .min_w(0.0)
            .on_edit(|state: &mut State| &mut state.sync.remote_input)
            .on_submit(|state: &mut State, _: &mut Tx| state.connect_backup_remote());
        let input_row = row()
            .w_full()
            .h(look.px(34.0))
            .px(10.0)
            .items_center()
            .child(field);
        let connect_label = if matches!(state.sync.busy, Some(SyncWork::Connect)) {
            "Connecting…"
        } else {
            "Connect and sync"
        };
        let connect =
            main_button("connect-remote", connect_label, can_connect, look).h(look.px(30.0));
        let connect = if can_connect {
            connect.on_press(|state: &mut State, _: &mut Tx| state.connect_backup_remote())
        } else {
            connect
        };
        let cancel = state.sync.editing_remote.then(|| {
            text_button("cancel-remote-edit", "Cancel", look)
                .h(look.px(30.0))
                .on_press(|state: &mut State, _: &mut Tx| state.sync.editing_remote = false)
        });
        col()
            .w_full()
            .px(14.0)
            .py(look.px(12.0))
            .gap(look.px(10.0))
            .radius(9.0)
            .fill(surface)
            .border(1.0, look.line)
            .child(field_box(input_row, look).fill(look.control))
            .child(line(
                "Uses your Git SSH keys or credential helper. Keep tokens out of the URL.",
                look,
            ))
            .child(
                row()
                    .gap(8.0)
                    .items_center()
                    .child(connect)
                    .children(cancel),
            )
    };

    col()
        .key("sync-remote")
        .w_full()
        .gap(look.px(8.0))
        .child(
            text("Remote repository")
                .font(look.font(12.5, 600.0))
                .color(look.ink),
        )
        .child(body)
}

fn scope_section(overview: &SyncOverview, surface: Color, look: &Look) -> El {
    let dir = overview.library_dir.clone();
    let short_dir = compact_path(&overview.library_dir, &overview.home);
    let open = side_button("open-backup-folder", "Open folder", true, look)
        .h(look.px(28.0))
        .px(10.0)
        .on_press(move |state: &mut State, tx: &mut Tx| {
            if let Err(error) = tx.open_path(&dir) {
                state.outcome = Some(Outcome::failed(&error));
            }
        });

    col()
        .key("sync-scope")
        .w_full()
        .gap(look.px(8.0))
        .child(
            text("What is backed up")
                .font(look.font(12.5, 600.0))
                .color(look.ink),
        )
        .child(
            col()
                .w_full()
                .px(14.0)
                .py(look.px(12.0))
                .gap(look.px(10.0))
                .radius(9.0)
                .fill(surface)
                .border(1.0, look.line)
                .child(scope_group(
                    "Synced across computers",
                    "Skills, tags, notes, presets, and your global prompt.",
                    look,
                ))
                .child(scope_group(
                    "Stays on this computer",
                    "Enabled agents, custom paths, projects, trash, and prompt file snapshots.",
                    look,
                ))
                .child(
                    row()
                        .w_full()
                        .pt(look.px(8.0))
                        .gap(8.0)
                        .items_center()
                        .border_sides([1.0, 0.0, 0.0, 0.0], look.line)
                        .child(
                            text(short_dir)
                                .help(overview.library_dir.display().to_string())
                                .font(look.font(11.5, 450.0).mono())
                                .color(look.muted)
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate(),
                        )
                        .child(open),
                ),
        )
}

fn scope_group(title: &str, body: &str, look: &Look) -> El {
    col()
        .w_full()
        .gap(look.px(2.0))
        .child(text(title).font(look.font(12.0, 600.0)).color(look.ink))
        .child(line(body, look))
}
