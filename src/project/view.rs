use am_core::ProjectDetail;
use rune::{Align, El, Tx, col, el, icon, row, spacer, text};

use crate::add::SIDES;
use crate::controls::{heading, line, main_button, pressable, side_button, text_button};
use crate::icons;
use crate::outcome::Outcome;
use crate::project::{
    ProjectLoad, ProjectTab, active_prompt_files_count, project_title, prompts, skills,
    updatable_count,
};
use crate::prompt::compact_path;
use crate::skills::accent_update_button;
use crate::state::State;
use crate::status::several;
use crate::theme::Look;

pub(crate) fn view(state: &State, look: &Look) -> El {
    let page = col()
        .key("project-page")
        .role("main")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .fill(look.page);
    let detail = match &state.project.load {
        ProjectLoad::Loading => return page.child(loading(state, look)),
        ProjectLoad::Failed(error) => return page.child(failed(state, error, look)),
        ProjectLoad::Ready(detail) => detail,
    };
    if !detail.exists {
        return page
            .child(header(state, detail, look))
            .child(missing_folder(detail, look))
            .children(state.outcome.as_ref().map(|one| one.bar(false, look)));
    }

    let body = match state.project.tab {
        ProjectTab::Skills => skills::view(state, detail, look),
        ProjectTab::Instructions => prompts::view(state, detail, look),
    };

    page.child(header(state, detail, look))
        .child(body)
        .children(state.outcome.as_ref().map(|one| one.bar(true, look)))
}

fn loading(state: &State, look: &Look) -> El {
    let title = state
        .project
        .path
        .as_deref()
        .map_or_else(|| "Project".to_owned(), project_title);
    col()
        .key("project-loading")
        .w_full()
        .grow(1.0)
        .pt(26.0)
        .px(SIDES)
        .gap(look.px(10.0))
        .child(heading(&title, look))
        .child(line("Reading project skills and instruction files…", look))
}

fn failed(state: &State, error: &str, look: &Look) -> El {
    let retry_path = state.project.path.clone();
    let retry =
        main_button("retry-project", "Try again", retry_path.is_some(), look).mt(look.px(6.0));
    let retry = match retry_path {
        Some(path) => retry.on_press(move |state: &mut State, _: &mut Tx| {
            state.load_project(path.clone());
        }),
        None => retry,
    };
    col()
        .key("project-failed")
        .w_full()
        .grow(1.0)
        .pt(26.0)
        .px(SIDES)
        .gap(look.px(8.0))
        .items_start()
        .child(heading("Can't open project", look))
        .child(line(error, look).color(look.danger).selectable(true))
        .child(retry)
}

fn missing_folder(detail: &ProjectDetail, look: &Look) -> El {
    let short = compact_path(&detail.path, &detail.home);
    col()
        .key("project-missing")
        .w_full()
        .grow(1.0)
        .center()
        .px(SIDES)
        .child(
            col()
                .w_full()
                .max_w(look.px(440.0))
                .items_center()
                .gap(look.px(10.0))
                .child(
                    el().size(look.px(46.0), look.px(46.0))
                        .radius(12.0)
                        .fill(look.card)
                        .border(1.0, look.line)
                        .center()
                        .child(
                            icon(&icons::FOLDER, look.px(20.0))
                                .color(look.danger)
                                .a11y_hidden(),
                        ),
                )
                .child(heading("Project folder not found", look).align(Align::Center))
                .child(
                    text(short)
                        .font(look.font(12.5, 450.0).mono())
                        .color(look.muted)
                        .align(Align::Center)
                        .wrap()
                        .selectable(true),
                )
                .child(
                    line(
                        "This folder may have been moved, renamed, or deleted. Remove it from Agent Manager or restore the folder on disk.",
                        look,
                    )
                    .align(Align::Center),
                )
                .child(
                    side_button("remove-missing-project", "Remove from list", true, look)
                        .mt(look.px(4.0))
                        .on_press(|state: &mut State, _: &mut Tx| state.remove_current_project()),
                ),
        )
}

fn header(state: &State, detail: &ProjectDetail, look: &Look) -> El {
    let title = project_title(&detail.path);
    let path_label = compact_path(&detail.path, &detail.home);
    let outdated = updatable_count(detail);

    let refresh_btn = (outdated > 0 && detail.exists).then(|| {
        let label = format!("Update {}", several(outdated, "copy", "copies"));
        accent_update_button("refresh-project-copies", &label, 30.0, 12.5, 12.5, look)
            .on_press(|state: &mut State, _: &mut Tx| state.refresh_current_project_copies())
    });

    let open_dir = detail.path.clone();
    let open_btn = detail.exists.then(|| {
        side_button("project-open-folder", "Open folder", true, look)
            .h(look.px(30.0))
            .px(11.0)
            .on_press(move |state: &mut State, tx: &mut Tx| {
                if let Err(error) = tx.open_path(&open_dir) {
                    state.outcome = Some(Outcome::failed(&error));
                }
            })
    });

    let remove_ctrl = detail.exists.then(|| {
        if state.project.confirm_remove {
            row()
                .gap(6.0)
                .items_center()
                .child(
                    text_button("cancel-remove-project", "Cancel", look)
                        .h(look.px(30.0))
                        .on_press(|state: &mut State, _: &mut Tx| {
                            state.project.confirm_remove = false;
                        }),
                )
                .child(
                    side_button("confirm-remove-project", "Remove project", true, look)
                        .h(look.px(30.0))
                        .px(11.0)
                        .border(1.0, look.danger.alpha(0.6))
                        .on_press(|state: &mut State, _: &mut Tx| state.remove_current_project()),
                )
        } else {
            text_button("remove-project", "Remove", look)
                .h(look.px(30.0))
                .help("Remove from Agent Manager (keeps all files on disk)")
                .on_press(|state: &mut State, _: &mut Tx| {
                    state.project.confirm_remove = true;
                })
        }
    });

    let skill_count = detail.skills.len();
    let prompt_count = active_prompt_files_count(detail);
    let tabs = detail.exists.then(|| {
        let all = [
            (
                ProjectTab::Skills,
                "project-tab-skills",
                "Skills",
                skill_count,
                "skill",
                "skills",
            ),
            (
                ProjectTab::Instructions,
                "project-tab-instructions",
                "Instructions",
                prompt_count,
                "file",
                "files",
            ),
        ];
        row()
            .key("project-tabs")
            .role("tablist")
            .w_full()
            .mt(look.px(12.0))
            .gap(22.0)
            .children(all.map(|(tab, key, name, count, one, many)| {
                let on = state.project.tab == tab;
                let ink = if on { look.ink } else { look.muted };
                let spoken = if count > 0 {
                    format!("{name}, {}", several(count, one, many))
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
                    .on_press(move |state: &mut State, _: &mut Tx| state.project.tab = tab)
            }))
    });

    col()
        .key("project-header")
        .w_full()
        .shrink_by(0.0)
        .pt(24.0)
        .pb(if detail.exists { 0.0 } else { 16.0 })
        .px(SIDES)
        .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(look.px(2.0))
                        .child(heading(&title, look))
                        .child(
                            text(path_label)
                                .font(look.font(12.0, 450.0).mono())
                                .color(look.muted)
                                .truncate()
                                .selectable(true),
                        ),
                )
                .child(spacer())
                .children(refresh_btn)
                .children(open_btn)
                .children(remove_ctrl),
        )
        .children(tabs)
}
