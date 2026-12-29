use am_core::storage::{Timestamp, Trashed};
use am_core::{Appearance, SettingsOverview, TextSize};
use rune::{El, FileDialogOptions, ScrollSpec, Tx, col, row, spacer, text};

use crate::add::SIDES;
use crate::controls::{heading, line, main_button, pressable, side_button, text_button};
use crate::outcome::Outcome;
use crate::prompt::compact_path;
use crate::settings::{SettingsLoad, SettingsTab, agents};
use crate::state::{Content, State};
use crate::status::{ago, several};
use crate::theme::Look;

pub(crate) fn view(state: &State, look: &Look) -> El {
    let page = col()
        .key("settings-page")
        .role("main")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .fill(look.page);
    let overview = match &state.settings.load {
        SettingsLoad::Loading => return page.child(loading(look)),
        SettingsLoad::Failed(error) => return page.child(failed(error, look)),
        SettingsLoad::Ready(overview) => overview,
    };

    let tab_body = match state.settings.tab {
        SettingsTab::General => general_tab(state, overview, look),
        SettingsTab::Agents => agents::view(state, overview, look),
        SettingsTab::Trash => trash_tab(state, overview, look),
    };

    let scroll = col()
        .key("settings-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .pt(look.px(20.0))
                .pb(28.0)
                .px(SIDES)
                .child(tab_body),
        );

    page.child(header(state, overview, look))
        .child(scroll)
        .children(state.outcome.as_ref().map(|one| one.bar(false, look)))
}

fn loading(look: &Look) -> El {
    col()
        .key("settings-loading")
        .w_full()
        .grow(1.0)
        .pt(26.0)
        .px(SIDES)
        .gap(look.px(10.0))
        .child(heading("Settings", look))
        .child(line("Loading settings and agents…", look))
}

fn failed(error: &str, look: &Look) -> El {
    col()
        .key("settings-failed")
        .w_full()
        .grow(1.0)
        .pt(26.0)
        .px(SIDES)
        .gap(look.px(8.0))
        .items_start()
        .child(heading("Can't open settings", look))
        .child(line(error, look).color(look.danger).selectable(true))
        .child(
            main_button("retry-settings", "Try again", true, look)
                .mt(look.px(6.0))
                .on_press(|state: &mut State, _: &mut Tx| state.load_settings()),
        )
}

fn header(state: &State, overview: &SettingsOverview, look: &Look) -> El {
    let trash_count = overview.trash.len();
    let all = [
        (SettingsTab::General, "settings-tab-general", "General", 0),
        (SettingsTab::Agents, "settings-tab-agents", "Agents", 0),
        (
            SettingsTab::Trash,
            "settings-tab-trash",
            "Trash",
            trash_count,
        ),
    ];
    let tabs = row()
        .key("settings-tabs")
        .role("tablist")
        .w_full()
        .mt(look.px(12.0))
        .gap(22.0)
        .children(all.map(|(tab, key, name, count)| {
            let on = state.settings.tab == tab;
            let ink = if on { look.ink } else { look.muted };
            let spoken = if count > 0 {
                format!("{name}, {}", several(count, "item", "items"))
            } else {
                name.to_owned()
            };
            let button = row()
                .key(key)
                .label(spoken)
                .h(look.px(34.0))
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
                        .color(look.muted)
                        .a11y_hidden()
                }));
            pressable(button, look, 2.0)
                .role("tab")
                .on_press(move |state: &mut State, _: &mut Tx| state.settings.tab = tab)
        }));

    col()
        .key("settings-header")
        .w_full()
        .shrink_by(0.0)
        .pt(24.0)
        .px(SIDES)
        .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
        .child(heading("Settings", look))
        .child(line("Appearance, delivery, agents, and deleted skills.", look).mt(look.px(2.0)))
        .child(tabs)
}

fn general_tab(state: &State, overview: &SettingsOverview, look: &Look) -> El {
    col()
        .key("settings-general")
        .w_full()
        .max_w(look.px(780.0))
        .gap(look.px(22.0))
        .child(appearance_section(state, look))
        .child(delivery_section(overview, look))
        .child(projects_section(overview, look))
        .child(storage_section(state, overview, look))
}

fn appearance_section(state: &State, look: &Look) -> El {
    let theme_rail = segmented(
        "theme-picker",
        "Colour theme",
        [
            (
                "theme-system",
                "System",
                state.appearance == Appearance::System,
                Appearance::System,
            ),
            (
                "theme-light",
                "Light",
                state.appearance == Appearance::Light,
                Appearance::Light,
            ),
            (
                "theme-dark",
                "Dark",
                state.appearance == Appearance::Dark,
                Appearance::Dark,
            ),
        ],
        |state, choice| state.set_appearance(choice),
        look,
    );
    let size_rail = segmented(
        "text-size-picker",
        "Text size",
        [
            (
                "size-small",
                "Small",
                state.text_size == TextSize::Small,
                TextSize::Small,
            ),
            (
                "size-default",
                "Default",
                state.text_size == TextSize::Default,
                TextSize::Default,
            ),
            (
                "size-large",
                "Large",
                state.text_size == TextSize::Large,
                TextSize::Large,
            ),
        ],
        |state, choice| state.set_text_size(choice),
        look,
    );

    section(
        "Appearance",
        vec![
            setting_row(
                "Theme",
                "Match your operating system or stay in light or dark mode.",
                theme_rail,
                look,
            ),
            setting_row(
                "Text size",
                "Adjusts interface text on top of your system text scale.",
                size_rail,
                look,
            ),
        ],
        look,
    )
}

fn delivery_section(overview: &SettingsOverview, look: &Look) -> El {
    let copy = overview.settings.copy;
    let rail = segmented(
        "delivery-picker",
        "How skills reach agents",
        [
            ("delivery-link", "Symbolic links", !copy, false),
            ("delivery-copy", "Copies", copy, true),
        ],
        |state, next| state.set_copy_mode(next),
        look,
    );
    let detail = if copy {
        "Each agent gets its own copy. Use this when a tool cannot follow symbolic links."
    } else {
        "Agents link straight into your library, so updates reach every agent at once."
    };
    section(
        "Skill delivery",
        vec![setting_row("Deployment method", detail, rail, look)],
        look,
    )
}

fn projects_section(overview: &SettingsOverview, look: &Look) -> El {
    let add = side_button("settings-add-project", "Add project", true, look)
        .h(look.px(28.0))
        .px(10.0)
        .on_press(|_: &mut State, tx: &mut Tx| {
            let options = FileDialogOptions {
                title: "Add projects".into(),
                ..FileDialogOptions::default()
            };
            tx.open_folders(
                options,
                |state: &mut State, chosen, _: &mut Tx| match chosen {
                    Ok(Some(folders)) => {
                        state.add_projects(folders);
                        state.load_settings();
                    }
                    Ok(None) => {}
                    Err(error) => state.content = Content::Failed(error.to_string()),
                },
            );
        });

    let rows = if overview.settings.projects.is_empty() {
        vec![row().w_full().px(14.0).py(look.px(14.0)).child(line(
            "No projects added yet. Add project folders to manage skills per repository.",
            look,
        ))]
    } else {
        overview
            .settings
            .projects
            .iter()
            .enumerate()
            .map(|(at, path)| {
                let name = path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned();
                let short = compact_path(path, &overview.home);
                let to_remove = path.clone();
                let remove = text_button(&format!("remove-project-{at}"), "Remove", look)
                    .h(look.px(28.0))
                    .on_press(move |state: &mut State, _: &mut Tx| {
                        state.remove_tracked_project(to_remove.clone());
                    });
                row()
                    .w_full()
                    .min_h(look.px(46.0))
                    .px(14.0)
                    .py(look.px(8.0))
                    .gap(12.0)
                    .items_center()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(look.px(1.0))
                            .child(
                                text(name)
                                    .font(look.font(13.0, 550.0))
                                    .color(look.ink)
                                    .truncate(),
                            )
                            .child(
                                text(short)
                                    .font(look.font(11.5, 400.0).mono())
                                    .color(look.muted)
                                    .truncate(),
                            ),
                    )
                    .child(remove)
            })
            .collect()
    };

    col()
        .w_full()
        .gap(look.px(8.0))
        .child(
            row()
                .w_full()
                .items_center()
                .child(
                    text("Projects")
                        .font(look.font(13.5, 620.0))
                        .color(look.ink),
                )
                .child(spacer())
                .child(add),
        )
        .child(card_rows(rows, look))
}

fn storage_section(state: &State, overview: &SettingsOverview, look: &Look) -> El {
    let dir = overview.library_dir.clone();
    let short = compact_path(&overview.library_dir, &overview.home);
    let open = side_button("settings-open-library", "Open folder", true, look)
        .h(look.px(28.0))
        .px(10.0)
        .on_press(move |state: &mut State, tx: &mut Tx| {
            if let Err(error) = tx.open_path(&dir) {
                state.outcome = Some(Outcome::failed(&error));
            }
        });
    let clean = side_button("settings-clean-up", "Clean up", !state.settings.busy, look)
        .h(look.px(28.0))
        .px(10.0);
    let clean = if state.settings.busy {
        clean
    } else {
        clean.on_press(|state: &mut State, _: &mut Tx| state.clean_up_old_files())
    };
    section(
        "Storage",
        vec![
            setting_row("Library folder", &short, open, look),
            setting_row(
                "Maintenance",
                "Deletes trash older than 30 days and leftover temporary folders.",
                clean,
                look,
            ),
        ],
        look,
    )
}

fn trash_tab(state: &State, overview: &SettingsOverview, look: &Look) -> El {
    let count = overview.trash.len();
    let busy = state.settings.busy;

    let actions = if count == 0 {
        None
    } else if state.settings.confirm_empty_trash {
        let confirm = side_button("confirm-empty-trash", "Delete permanently", !busy, look)
            .h(look.px(28.0))
            .px(10.0)
            .border(1.0, look.danger.alpha(0.55));
        let confirm = if busy {
            confirm
        } else {
            confirm.on_press(|state: &mut State, _: &mut Tx| state.empty_trash())
        };
        let cancel = text_button("cancel-empty-trash", "Cancel", look)
            .h(look.px(28.0))
            .on_press(|state: &mut State, _: &mut Tx| state.settings.confirm_empty_trash = false);
        Some(row().gap(6.0).items_center().child(cancel).child(confirm))
    } else {
        let empty = side_button("empty-trash", "Empty trash", !busy, look)
            .h(look.px(28.0))
            .px(10.0);
        let empty = if busy {
            empty
        } else {
            empty
                .on_press(|state: &mut State, _: &mut Tx| state.settings.confirm_empty_trash = true)
        };
        Some(empty)
    };

    let body = if overview.trash.is_empty() {
        col()
            .key("trash-empty")
            .w_full()
            .py(look.px(32.0))
            .px(18.0)
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.line)
            .items_center()
            .gap(look.px(6.0))
            .child(
                text("Trash is empty")
                    .font(look.font(14.0, 620.0))
                    .color(look.ink),
            )
            .child(line(
                "Removed skills and replaced files stay here until you restore or clear them.",
                look,
            ))
    } else {
        let now = Timestamp::now();
        let rows: Vec<El> = overview
            .trash
            .iter()
            .map(|item| trash_row(state, overview, item, now, look))
            .collect();
        card_rows(rows, look).key("trash-list")
    };

    col()
        .key("settings-trash")
        .w_full()
        .max_w(look.px(780.0))
        .gap(look.px(12.0))
        .child(
            row()
                .w_full()
                .min_h(look.px(28.0))
                .items_center()
                .gap(8.0)
                .child(
                    text("Deleted items")
                        .font(look.font(13.5, 620.0))
                        .color(look.ink),
                )
                .children((count > 0).then(|| {
                    text(several(count, "item", "items"))
                        .font(look.font(12.0, 500.0))
                        .font_features([(*b"tnum", 1)])
                        .color(look.muted)
                }))
                .child(spacer())
                .children(actions),
        )
        .child(body)
}

fn trash_row(
    state: &State,
    overview: &SettingsOverview,
    item: &Trashed,
    now: Timestamp,
    look: &Look,
) -> El {
    let busy = state.settings.busy;
    let name = item
        .origin
        .file_name()
        .unwrap_or(item.origin.as_os_str())
        .to_string_lossy()
        .into_owned();
    let origin = compact_path(&item.origin, &overview.home);
    let when = ago(item.at, now);
    let id = item.id.clone();
    let label = name.clone();
    let restore = side_button(
        &format!("restore-trash-{}", item.id.as_str()),
        "Restore",
        !busy,
        look,
    )
    .h(look.px(28.0))
    .px(10.0);
    let restore = if busy {
        restore
    } else {
        restore.on_press(move |state: &mut State, _: &mut Tx| {
            state.restore_trashed_item(id.clone(), label.clone());
        })
    };

    row()
        .w_full()
        .min_h(look.px(50.0))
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
                    text(name)
                        .font(look.font(13.0, 550.0))
                        .color(look.ink)
                        .truncate(),
                )
                .child(
                    text(origin)
                        .font(look.font(11.5, 400.0).mono())
                        .color(look.muted)
                        .truncate(),
                ),
        )
        .child(
            text(when)
                .font(look.font(11.5, 450.0))
                .font_features([(*b"tnum", 1)])
                .color(look.muted)
                .shrink_by(0.0),
        )
        .child(restore)
}

fn section(title: &str, rows: Vec<El>, look: &Look) -> El {
    col()
        .w_full()
        .gap(look.px(8.0))
        .child(text(title).font(look.font(13.5, 620.0)).color(look.ink))
        .child(card_rows(rows, look))
}

pub(super) fn card_rows(rows: Vec<El>, look: &Look) -> El {
    let separated = rows.into_iter().enumerate().map(|(at, item)| {
        if at == 0 {
            item
        } else {
            item.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
        }
    });
    col()
        .w_full()
        .radius(10.0)
        .fill(look.card)
        .border(1.0, look.line)
        .clip_x()
        .children(separated)
}

fn setting_row(title: &str, detail: &str, control: El, look: &Look) -> El {
    row()
        .w_full()
        .min_h(look.px(54.0))
        .px(14.0)
        .py(look.px(11.0))
        .gap(16.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(look.px(2.0))
                .child(text(title).font(look.font(13.0, 550.0)).color(look.ink))
                .child(line(detail, look)),
        )
        .child(control)
}

fn segmented<T: Copy + 'static, const N: usize>(
    key: &str,
    label: &str,
    items: [(&str, &str, bool, T); N],
    choose: fn(&mut State, T),
    look: &Look,
) -> El {
    row()
        .key(key)
        .role("radiogroup")
        .label(label)
        .padding(2.0)
        .gap(2.0)
        .shrink_by(0.0)
        .items_center()
        .radius(7.0)
        .fill(look.page)
        .border(1.0, look.line)
        .children(items.map(|(item_key, words, on, value)| {
            let pill = row()
                .key(item_key)
                .label(words)
                .h(look.px(26.0))
                .px(10.0)
                .items_center()
                .radius(5.0)
                .checked(on)
                .child(
                    text(words)
                        .key("label")
                        .font(look.font(12.0, if on { 600.0 } else { 500.0 }))
                        .color(if on { look.ink } else { look.muted })
                        .a11y_hidden(),
                );
            let pill = if on {
                pill.fill(look.selected)
            } else {
                pill.hover_fill(look.hover).press_fill(look.selected)
            };
            pressable(pill, look, 1.0)
                .role("radio")
                .on_press(move |state: &mut State, _: &mut Tx| choose(state, value))
        }))
}
