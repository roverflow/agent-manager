use std::path::Path;

use am_core::agents::AgentKey;
use am_core::{AgentDetail, AgentSkill, AgentSkillState, UnreadableFolder};
use rune::{Align, El, ScrollSpec, TextEdit, Tx, col, el, icon, row, spacer, text, text_input};

use crate::add::{SIDES, field_box};
use crate::agent::panel::{add_panel, info_panel};
use crate::agent::{
    AgentFilter, AgentLoad, importable_skills, managed_skills, outdated_count, shared_count,
    updatable_count,
};
use crate::controls::{
    heading, icon_button, line, main_button, pressable, side_button, text_button,
};
use crate::icons;
use crate::outcome::Outcome;
use crate::prompt::compact_path;
use crate::sidebar;
use crate::skills::accent_update_button;
use crate::state::State;
use crate::status::several;
use crate::theme::Look;

const PANEL_WIDTH: f32 = 340.0;

pub(crate) fn view(state: &State, look: &Look) -> El {
    let page = col()
        .key("agent-page")
        .role("main")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .fill(look.page);
    let detail = match &state.agent.load {
        AgentLoad::Loading => return page.child(loading(state, look)),
        AgentLoad::Failed(error) => return page.child(failed(state, error, look)),
        AgentLoad::Ready(detail) => detail,
    };

    let page_width = look.window.0 - look.px(sidebar::WIDTH);
    let side_width = look.px(PANEL_WIDTH);
    let beside = page_width - side_width >= look.px(440.0);

    if state.agent.adding && !beside {
        return page
            .child(header(state, detail, look))
            .child(add_panel(state, detail, false, side_width, look))
            .children(state.outcome.as_ref().map(|one| one.bar(true, look)));
    }

    let workspace_room = if beside {
        (page_width - side_width - 2.0 * SIDES).max(200.0)
    } else {
        (page_width - 2.0 * SIDES).max(200.0)
    };
    let body = if beside {
        let right = if state.agent.adding {
            add_panel(state, detail, true, side_width, look)
        } else {
            info_panel(detail, true, side_width, look)
        };
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(workspace(state, detail, workspace_room, false, look))
            .child(right)
    } else {
        workspace(state, detail, workspace_room, true, look)
    };

    page.child(header(state, detail, look))
        .child(body)
        .children(state.outcome.as_ref().map(|one| one.bar(true, look)))
}

fn loading(state: &State, look: &Look) -> El {
    let name = state
        .agent
        .key
        .as_ref()
        .and_then(|key| {
            state
                .overview()?
                .agents
                .iter()
                .find(|a| a.key == *key)
                .map(|a| a.name.as_str())
        })
        .unwrap_or("Agent");
    col()
        .key("agent-loading")
        .w_full()
        .grow(1.0)
        .pt(26.0)
        .px(SIDES)
        .gap(look.px(10.0))
        .child(heading(name, look))
        .child(line("Reading skills and folders for this agent…", look))
}

fn failed(state: &State, error: &str, look: &Look) -> El {
    let retry_key = state.agent.key.clone();
    let retry = main_button("retry-agent", "Try again", retry_key.is_some(), look).mt(look.px(6.0));
    let retry = match retry_key {
        Some(key) => retry.on_press(move |state: &mut State, _: &mut Tx| {
            state.load_agent(key.clone());
        }),
        None => retry,
    };
    col()
        .key("agent-failed")
        .w_full()
        .grow(1.0)
        .pt(26.0)
        .px(SIDES)
        .gap(look.px(8.0))
        .items_start()
        .child(heading("Can't open agent", look))
        .child(line(error, look).color(look.danger).selectable(true))
        .child(retry)
}

fn header(state: &State, detail: &AgentDetail, look: &Look) -> El {
    let path_label = compact_path(&detail.skills_dir, &detail.home);
    let outdated = updatable_count(detail);

    let refresh_btn = (outdated > 0).then(|| {
        let label = format!("Update {}", several(outdated, "copy", "copies"));
        accent_update_button("refresh-agent-copies", &label, 30.0, 12.5, 12.5, look)
            .on_press(|state: &mut State, _: &mut Tx| state.refresh_current_agent_copies())
    });

    let open_dir = detail.skills_dir.clone();
    let open_btn = side_button("agent-open-folder", "Open folder", true, look)
        .h(look.px(30.0))
        .px(11.0)
        .on_press(move |state: &mut State, tx: &mut Tx| {
            if let Err(error) = tx.open_path(&open_dir) {
                state.outcome = Some(Outcome::failed(&error));
            }
        });

    let configure_btn = text_button("agent-configure", "Configure", look)
        .h(look.px(30.0))
        .help("Change path, order, or visibility in Settings")
        .on_press(|state: &mut State, _: &mut Tx| state.open_agents_settings());

    row()
        .key("agent-header")
        .w_full()
        .shrink_by(0.0)
        .pt(24.0)
        .pb(16.0)
        .px(SIDES)
        .gap(12.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
        .child(
            el().size(look.px(36.0), look.px(36.0))
                .shrink_by(0.0)
                .radius(9.0)
                .fill(look.card)
                .border(1.0, look.line)
                .center()
                .child(
                    state
                        .logos
                        .view(
                            &detail.icon.0,
                            detail.badge.as_ref().map(|b| b.0.as_str()),
                            &detail.name,
                            look,
                        )
                        .a11y_hidden(),
                ),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(look.px(2.0))
                .child(heading(&detail.name, look))
                .child(
                    text(path_label)
                        .font(look.font(12.0, 450.0).mono())
                        .color(look.muted)
                        .truncate()
                        .selectable(true),
                ),
        )
        .children(refresh_btn)
        .child(open_btn)
        .child(configure_btn)
}

fn workspace(
    state: &State,
    detail: &AgentDetail,
    room: f32,
    include_inline_info: bool,
    look: &Look,
) -> El {
    let unreadable = (!detail.unreadable.is_empty())
        .then(|| unreadable_banner(&detail.unreadable, &detail.home, look));
    let importable = importable_skills(detail);
    let has_imports = !importable.is_empty();
    let import_section = has_imports.then(|| import_card(state, detail, &importable, look));
    let skills_block = skills_section(state, detail, room, has_imports, look);
    let inline_info = include_inline_info.then(|| info_panel(detail, false, 0.0, look));

    col()
        .key("agent-workspace")
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .pt(look.px(18.0))
                .pb(28.0)
                .px(SIDES)
                .gap(look.px(20.0))
                .children(unreadable)
                .children(import_section)
                .child(skills_block)
                .children(inline_info),
        )
}

fn unreadable_banner(unreadable: &[UnreadableFolder], home: &Path, look: &Look) -> El {
    let lines = unreadable.iter().map(|one| {
        let dir = compact_path(&one.dir, home);
        line(&format!("{dir}: {}", one.error), look)
            .color(look.warning)
            .selectable(true)
    });
    col()
        .key("agent-unreadable")
        .w_full()
        .px(14.0)
        .py(look.px(10.0))
        .gap(look.px(4.0))
        .radius(10.0)
        .fill(look.card)
        .border(1.0, look.warning.alpha(0.5))
        .child(
            row()
                .gap(7.0)
                .items_center()
                .child(
                    icon(&icons::ALERT, look.px(14.0))
                        .key("icon")
                        .color(look.warning)
                        .a11y_hidden(),
                )
                .child(
                    text("A folder for this agent couldn't be opened")
                        .key("label")
                        .font(look.font(12.5, 600.0))
                        .color(look.ink),
                ),
        )
        .children(lines)
}

fn import_card(state: &State, detail: &AgentDetail, importable: &[&AgentSkill], look: &Look) -> El {
    let all_paths: Vec<_> = importable.iter().map(|skill| skill.path.clone()).collect();
    let count = importable.len();
    let import_all = main_button(
        "agent-import-all",
        &format!("Import {}", several(count, "skill", "skills")),
        !state.agent.busy,
        look,
    )
    .h(look.px(28.0))
    .px(11.0);
    let import_all = if state.agent.busy {
        import_all
    } else {
        import_all.on_press(move |state: &mut State, _: &mut Tx| {
            state.import_agent_skills(all_paths.clone());
        })
    };

    let rows = importable.iter().enumerate().map(|(at, skill)| {
        let path = skill.path.clone();
        let short = compact_path(&skill.path, &detail.home);
        let one = side_button(
            &format!("agent-import-{}", skill.name),
            "Import",
            !state.agent.busy,
            look,
        )
        .h(look.px(26.0))
        .px(10.0);
        let one = if state.agent.busy {
            one
        } else {
            one.on_press(move |state: &mut State, _: &mut Tx| {
                state.import_agent_skills(vec![path.clone()]);
            })
        };
        let item = row()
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
                    .gap(look.px(2.0))
                    .child(
                        text(skill.name.as_str())
                            .font(look.font(13.0, 550.0))
                            .color(look.ink)
                            .truncate(),
                    )
                    .child(
                        text(if skill.about.is_empty() {
                            short
                        } else {
                            skill.about.clone()
                        })
                        .font(look.font(12.0, 400.0))
                        .color(look.muted)
                        .truncate(),
                    ),
            )
            .child(one);
        if at == 0 {
            item
        } else {
            item.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
        }
    });

    col()
        .key("agent-import-card")
        .w_full()
        .radius(10.0)
        .fill(look.card)
        .border(1.0, look.accent.alpha(0.45))
        .clip_x()
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(look.px(11.0))
                .gap(12.0)
                .items_center()
                .border_sides([0.0, 0.0, 1.0, 0.0], look.line)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(look.px(1.0))
                        .child(
                            text(format!(
                                "{} ready to import",
                                several(count, "skill", "skills")
                            ))
                            .font(look.font(13.0, 600.0))
                            .color(look.ink),
                        )
                        .child(line(
                            "Move these into your library so every agent can share them. Originals go to trash.",
                            look,
                        )),
                )
                .child(import_all),
        )
        .children(rows)
}

fn skills_section(
    state: &State,
    detail: &AgentDetail,
    room: f32,
    has_imports: bool,
    look: &Look,
) -> El {
    let managed = managed_skills(detail);
    let library_count = state.overview().map_or(0, |overview| overview.skills.len());
    let can_add = library_count > 0;
    let add_btn = if state.agent.adding {
        side_button("agent-add-skills", "Add from library", true, look)
            .h(look.px(30.0))
            .px(11.0)
            .fill(look.selected)
            .on_press(|state: &mut State, _: &mut Tx| {
                state.agent.adding = false;
                state.agent.add_picked.clear();
            })
    } else if has_imports {
        let btn = side_button("agent-add-skills", "Add from library", can_add, look)
            .h(look.px(30.0))
            .px(11.0);
        if can_add {
            btn.on_press(|state: &mut State, _: &mut Tx| {
                state.agent.adding = true;
                state.agent.add_picked.clear();
                state.agent.add_query = TextEdit::default();
            })
        } else {
            btn
        }
    } else {
        let btn = main_button("agent-add-skills", "Add from library", can_add, look)
            .h(look.px(30.0))
            .px(11.0);
        if can_add {
            btn.on_press(|state: &mut State, _: &mut Tx| {
                state.agent.adding = true;
                state.agent.add_picked.clear();
                state.agent.add_query = TextEdit::default();
            })
        } else {
            btn
        }
    };

    if managed.is_empty() {
        return col()
            .key("agent-skills-empty")
            .w_full()
            .py(look.px(32.0))
            .px(20.0)
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.line)
            .items_center()
            .gap(look.px(8.0))
            .child(
                text(format!("{} has no library skills yet", detail.name))
                    .font(look.font(14.5, 620.0))
                    .color(look.ink)
                    .align(Align::Center),
            )
            .child(
                line(
                    "Add skills from your library here, or drag them onto this agent in the sidebar.",
                    look,
                )
                .align(Align::Center),
            )
            .child(add_btn.mt(look.px(4.0)));
    }

    let query = state.agent.query.text.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let listed: Vec<&AgentSkill> = managed
        .iter()
        .copied()
        .filter(|skill| match state.agent.filter {
            AgentFilter::All => true,
            AgentFilter::Own => !matches!(skill.state, AgentSkillState::Shared { .. }),
            AgentFilter::Shared => matches!(skill.state, AgentSkillState::Shared { .. }),
            AgentFilter::Outdated => {
                matches!(skill.state, AgentSkillState::Copied { outdated: true, .. })
            }
        })
        .filter(|skill| {
            words.iter().all(|word| {
                skill.name.to_lowercase().contains(word)
                    || skill.about.to_lowercase().contains(word)
            })
        })
        .collect();

    let list_body = if listed.is_empty() {
        col()
            .key("agent-skills-no-match")
            .w_full()
            .py(look.px(28.0))
            .px(16.0)
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.line)
            .items_center()
            .gap(look.px(8.0))
            .child(
                text("No matching skills")
                    .font(look.font(13.5, 600.0))
                    .color(look.ink),
            )
            .child(
                side_button("agent-reset-filter", "Show all", true, look)
                    .h(look.px(28.0))
                    .on_press(|state: &mut State, _: &mut Tx| {
                        state.agent.query = TextEdit::default();
                        state.agent.filter = AgentFilter::All;
                    }),
            )
    } else {
        let rows = listed
            .iter()
            .enumerate()
            .map(|(at, skill)| skill_row(state, detail, skill, at, look));
        col()
            .key("agent-skills-list")
            .w_full()
            .radius(10.0)
            .fill(look.card)
            .border(1.0, look.line)
            .clip_x()
            .children(rows)
    };

    let filters = filter_rail(state, detail, managed.len(), look);
    let controls = match filters {
        Some(rail) if room >= look.px(680.0) => row()
            .w_full()
            .gap(10.0)
            .items_center()
            .child(rail)
            .child(spacer())
            .child(search_input(state, look).w(look.px(200.0)).shrink_by(0.0))
            .child(add_btn),
        Some(rail) => col()
            .w_full()
            .gap(look.px(10.0))
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .items_center()
                    .child(search_input(state, look).grow(1.0).min_w(0.0))
                    .child(add_btn),
            )
            .child(rail),
        None => row()
            .w_full()
            .gap(10.0)
            .items_center()
            .child(search_input(state, look).grow(1.0).min_w(0.0))
            .child(add_btn),
    };

    col()
        .key("agent-skills-section")
        .w_full()
        .gap(look.px(10.0))
        .child(controls)
        .child(list_body)
}

fn filter_rail(state: &State, detail: &AgentDetail, total: usize, look: &Look) -> Option<El> {
    let shared = shared_count(detail);
    let own = total.saturating_sub(shared);
    let outdated = outdated_count(detail);

    let mut pills = vec![filter_pill(
        "agent-filter-all",
        "All",
        total,
        false,
        AgentFilter::All,
        state.agent.filter == AgentFilter::All,
        look,
    )];
    if shared > 0 || state.agent.filter == AgentFilter::Own {
        pills.push(filter_pill(
            "agent-filter-own",
            "Own folder",
            own,
            false,
            AgentFilter::Own,
            state.agent.filter == AgentFilter::Own,
            look,
        ));
    }
    if shared > 0 || state.agent.filter == AgentFilter::Shared {
        pills.push(filter_pill(
            "agent-filter-shared",
            "Shared",
            shared,
            false,
            AgentFilter::Shared,
            state.agent.filter == AgentFilter::Shared,
            look,
        ));
    }
    if outdated > 0 || state.agent.filter == AgentFilter::Outdated {
        pills.push(filter_pill(
            "agent-filter-outdated",
            "Outdated",
            outdated,
            outdated > 0,
            AgentFilter::Outdated,
            state.agent.filter == AgentFilter::Outdated,
            look,
        ));
    }
    if pills.len() <= 1 {
        return None;
    }

    Some(
        row()
            .key("agent-filters")
            .role("radiogroup")
            .label("Filter agent skills")
            .padding(3.0)
            .gap(2.0)
            .shrink_by(0.0)
            .items_center()
            .radius(8.0)
            .fill(look.card)
            .border(1.0, look.line)
            .children(pills),
    )
}

fn filter_pill(
    key: &str,
    name: &str,
    count: usize,
    highlight: bool,
    target: AgentFilter,
    on: bool,
    look: &Look,
) -> El {
    let ink = if on { look.accent } else { look.muted };
    let count_ink = if on || highlight {
        look.accent
    } else {
        look.muted
    };
    let pill = row()
        .key(key)
        .label(format!("{name} {count}"))
        .h(look.px(24.0))
        .px(9.0)
        .gap(5.0)
        .shrink_by(0.0)
        .items_center()
        .radius(6.0)
        .hover_group()
        .checked(on)
        .child(
            text(name)
                .key("label")
                .font(look.font(12.0, if on { 600.0 } else { 500.0 }))
                .color(ink)
                .group_color(if on { look.accent } else { look.ink })
                .a11y_hidden(),
        )
        .child(
            text(count.to_string())
                .key("status")
                .font(look.font(11.5, 550.0))
                .font_features([(*b"tnum", 1)])
                .color(count_ink)
                .a11y_hidden(),
        );
    let pill = if on {
        pill.fill(look.tint)
    } else {
        pill.hover_fill(look.hover).press_fill(look.selected)
    };
    pressable(pill, look, 1.0)
        .role("radio")
        .on_press(move |state: &mut State, _: &mut Tx| state.agent.filter = target)
}

fn search_input(state: &State, look: &Look) -> El {
    let field = text_input(&state.agent.query, look.font(12.5, 400.0))
        .single_line()
        .key("search-agent-skills")
        .label("Search agent skills")
        .placeholder("Search skills…", look.muted)
        .color(look.ink)
        .caret_color(look.ink)
        .grow(1.0)
        .min_w(0.0)
        .on_edit(|state: &mut State| &mut state.agent.query);
    let clear = (!state.agent.query.text.is_empty()).then(|| {
        icon_button(
            "clear-agent-query",
            "Clear",
            &icons::CLOSE,
            22.0,
            12.0,
            false,
            look,
        )
        .on_press(|state: &mut State, _: &mut Tx| state.agent.query = TextEdit::default())
    });
    field_box(
        row()
            .w_full()
            .h(look.px(30.0))
            .pl(9.0)
            .pr(6.0)
            .gap(6.0)
            .items_center()
            .child(
                icon(&icons::SEARCH, look.px(14.0))
                    .key("icon")
                    .color(look.muted)
                    .a11y_hidden(),
            )
            .child(field)
            .children(clear),
        look,
    )
}

fn skill_row(
    state: &State,
    detail: &AgentDetail,
    skill: &AgentSkill,
    at: usize,
    look: &Look,
) -> El {
    let (badge_words, badge_color, badge_fill) = state_badge(state, &skill.state, look);
    let badge = row()
        .h(look.px(20.0))
        .px(7.0)
        .shrink_by(0.0)
        .items_center()
        .radius(5.0)
        .fill(badge_fill)
        .border(1.0, badge_color.alpha(0.35))
        .child(
            text(badge_words)
                .font(look.font(11.0, 550.0))
                .color(badge_color),
        );

    let folder = skill.path.clone();
    let open = icon_button(
        &format!("open-agent-skill-{}", skill.name),
        &format!("Open {}", skill.name),
        &icons::OPEN,
        26.0,
        13.0,
        false,
        look,
    )
    .on_press(move |state: &mut State, tx: &mut Tx| {
        if let Err(error) = tx.open_path(&folder) {
            state.outcome = Some(Outcome::failed(&error));
        }
    });

    let can_take = matches!(
        skill.state,
        AgentSkillState::Linked | AgentSkillState::Copied { .. } | AgentSkillState::Broken
    ) && skill.library.is_some();
    let take = can_take.then(|| {
        let lib = skill.library.clone();
        text_button(&format!("take-agent-skill-{}", skill.name), "Take", look)
            .h(look.px(26.0))
            .help(format!("Remove from {} (keeps in library)", detail.name))
            .on_press(move |state: &mut State, _: &mut Tx| {
                if let Some(name) = &lib {
                    state.take_skill_from_current_agent(name.clone());
                }
            })
    });

    let subtitle = if !skill.about.is_empty() {
        skill.about.clone()
    } else if let Some(from) = &skill.from {
        from.clone()
    } else {
        compact_path(&skill.path, &detail.home)
    };

    let item = row()
        .key(format!("agent-skill-{}", skill.name))
        .w_full()
        .min_h(look.px(52.0))
        .px(14.0)
        .py(look.px(9.0))
        .gap(10.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(look.px(2.0))
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .items_center()
                        .child(
                            text(skill.name.as_str())
                                .font(look.font(13.0, 600.0))
                                .color(look.ink)
                                .truncate(),
                        )
                        .child(badge),
                )
                .child(
                    text(subtitle)
                        .font(look.font(12.0, 400.0))
                        .color(look.muted)
                        .truncate(),
                ),
        )
        .child(open)
        .children(take);
    if at == 0 {
        item
    } else {
        item.border_sides([1.0, 0.0, 0.0, 0.0], look.line)
    }
}

fn state_badge(
    state: &State,
    kind: &AgentSkillState,
    look: &Look,
) -> (String, rune::Color, rune::Color) {
    match kind {
        AgentSkillState::Linked => ("Linked".into(), look.accent, look.tint),
        AgentSkillState::Copied {
            edited: true,
            outdated: true,
        } => (
            "Edited · outdated".into(),
            look.warning,
            look.warning.alpha(0.14),
        ),
        AgentSkillState::Copied { edited: true, .. } => {
            ("Edited".into(), look.warning, look.warning.alpha(0.14))
        }
        AgentSkillState::Copied { outdated: true, .. } => {
            ("Outdated".into(), look.accent, look.tint)
        }
        AgentSkillState::Copied { .. } => ("Copied".into(), look.muted, look.page),
        AgentSkillState::Broken => ("Broken".into(), look.danger, look.danger.alpha(0.14)),
        AgentSkillState::Shared { owners } => {
            let via = owner_label(state, owners);
            (via, look.muted, look.page)
        }
        AgentSkillState::Unmanaged { .. } => ("Own skill".into(), look.muted, look.page),
    }
}

fn owner_label(state: &State, owners: &[AgentKey]) -> String {
    let found = state.overview().and_then(|overview| {
        overview
            .agents
            .iter()
            .find(|agent| owners.contains(&agent.key))
            .map(|agent| agent.name.as_str())
    });
    match found {
        Some(name) => format!("Via {name}"),
        None => "Shared folder".into(),
    }
}
