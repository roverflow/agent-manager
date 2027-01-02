//! What can be done to all ticked skills at once, docked cleanly at the bottom of the workspace.

use am_core::library::SkillName;
use am_core::{AgentOverview, Overview};
use rune::{El, ScrollSpec, Tx, col, row, spacer, text};

use crate::add::SIDES;
use crate::controls::{Tick, checkbox, text_button};
use crate::skills::row::with_sharers;
use crate::skills::{Held, accent_update_button, remove_button};
use crate::state::State;
use crate::status::several;
use crate::theme::Look;

pub(super) fn view(state: &State, overview: &Overview, picks: &[SkillName], look: &Look) -> El {
    let to_update: Vec<SkillName> = picks
        .iter()
        .filter(|name| state.can_update(name))
        .cloned()
        .collect();
    let update = (!to_update.is_empty()).then(|| {
        let words = format!("Update {}", to_update.len());
        accent_update_button("update-picked", &words, 30.0, 12.5, 12.0, look)
            .gap(5.0)
            .on_press(move |state: &mut State, _: &mut Tx| state.update_skills(&to_update))
    });
    let gone = picks.to_vec();
    let remove = remove_button(
        "remove-picked",
        "Moves them to the trash, and takes them from every agent",
        look,
    )
    .on_press(move |state: &mut State, _: &mut Tx| state.remove_skills(gone.clone()));
    let clear = text_button("clear-picks", "Clear", look)
        .h(look.px(30.0))
        .on_press(|state: &mut State, _: &mut Tx| state.skills.picked.clear());
    let agents = (!overview.agents.is_empty()).then(|| {
        row()
            .key("picked-agents")
            .role("group")
            .label("Agents that have them")
            .w_full()
            .max_h(look.px(68.0))
            .scroll(ScrollSpec::default())
            .child(
                row().w_full().flex_wrap().gap(6.0).children(
                    overview
                        .agents
                        .iter()
                        .map(|agent| agent_box(state, agent, picks, look)),
                ),
            )
    });
    let summary = row()
        .h(look.px(24.0))
        .px(9.0)
        .items_center()
        .radius(look.px(12.0))
        .fill(look.tint)
        .child(
            text(format!(
                "{} selected",
                several(picks.len(), "skill", "skills")
            ))
            .key("picked")
            .font(look.font(12.5, 600.0))
            .font_features([(*b"tnum", 1)])
            .color(look.accent),
        );
    col()
        .key("pick-bar")
        .role("group")
        .label("Selected skills")
        .w_full()
        .px(SIDES)
        .py(look.px(12.0))
        .gap(look.px(10.0))
        .fill(look.card)
        .border_sides([1.0, 0.0, 0.0, 0.0], look.line)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(summary)
                .child(spacer())
                .children(update)
                .child(remove)
                .child(clear),
        )
        .children(agents)
}

fn agent_box(state: &State, agent: &AgentOverview, picks: &[SkillName], look: &Look) -> El {
    let skills = picks.iter().filter_map(|name| state.skill(name));
    let held: Vec<Held> = skills.map(|skill| state.held(skill, &agent.key)).collect();
    let having = held.iter().filter(|held| **held != Held::No).count();
    let tick = match having {
        0 => Tick::Off,
        having if having == held.len() => Tick::On,
        _ => Tick::Some,
    };
    let fixed = held.iter().all(|held| matches!(held, Held::Through(_)));
    let all = with_sharers(agent, state.overview());
    let help = match tick {
        Tick::Off => format!("Give them to {all}"),
        Tick::On => format!("Take them from {all}"),
        Tick::Some => format!(
            "{} has {having} of these {}. Give it the rest.",
            agent.name,
            held.len()
        ),
    };
    let active = tick != Tick::Off;
    let toggle = checkbox(
        &format!("share-{}", agent.key.0),
        &agent.name,
        tick,
        !fixed,
        look,
    )
    .help(help)
    .h(look.px(28.0))
    .px(8.0)
    .radius(7.0)
    .gap(6.0)
    .fill(if active { look.control } else { look.page })
    .border(1.0, if active { look.edge } else { look.line })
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
            .font(look.font(12.5, if active { 500.0 } else { 400.0 }))
            .color(if active { look.ink } else { look.muted })
            .a11y_hidden(),
    );
    if fixed {
        return toggle;
    }
    let (picks, agent) = (picks.to_vec(), agent.key.clone());
    toggle.on_press(move |state: &mut State, _: &mut Tx| {
        state.share(&picks, &agent, tick != Tick::On, false);
    })
}
