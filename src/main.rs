//! Agent Manager: one place to manage skills and prompts across coding agents.

#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod add;
mod agent;
mod controls;
mod icons;
mod logos;
mod outcome;
mod page;
mod project;
mod prompt;
mod scenes;
mod settings;
mod sidebar;
mod skills;
mod state;
mod status;
mod sync;
#[cfg(test)]
mod tests;
mod theme;
mod view;

use rune::{App, AppSpec, Key, KeyEvent, Tx};

use crate::state::{Page, State};

const WINDOW: (f32, f32) = (1100.0, 720.0);
const SMALLEST: (f32, f32) = (640.0, 420.0);

/// Figtree is under the SIL Open Font License, in `assets/fonts/Figtree-OFL.txt`.
const FONT: &[u8] = include_bytes!("../assets/fonts/Figtree.ttf");

fn spec() -> AppSpec<State> {
    AppSpec {
        fonts: &[FONT],
        families: ("Figtree", "ui-monospace"),
        scenes: scenes::ALL,
        on_key: Some(key),
        min_size: Some(SMALLEST),
        ..AppSpec::new("Agent Manager", WINDOW, State::default, view::view)
    }
}

/// Keys that nothing else on the page has a use for.
fn key(state: &mut State, key: &KeyEvent, _: &mut Tx) -> bool {
    if key.key == Key::Escape {
        return match state.page {
            Page::Skills => state.skills.step_back(),
            Page::Prompt => state.prompt.step_back(),
            Page::Agent(_) => state.agent.step_back(),
            Page::Project(_) => state.project.step_back(),
            Page::Sync => state.sync.step_back(),
            Page::Settings => state.settings.step_back(),
            Page::Add => false,
        };
    }
    if state.page == Page::Prompt && key.is_command('s') {
        if key.mods.shift {
            state.sync_all_behind_prompts();
        } else {
            state.save_prompt();
        }
        return true;
    }
    if matches!(state.page, Page::Project(_))
        && state.project.tab == project::ProjectTab::Instructions
        && state.project.prompt_draft.is_some()
        && key.is_command('s')
    {
        state.save_project_prompt(false);
        return true;
    }
    false
}

fn main() {
    rune::set_app_id(env!("CARGO_PKG_NAME"));
    #[cfg(windows)]
    rune::set_app_icon_resource(1);
    let app = App::new(spec());
    let handle = app.handle();
    app.on_ready(move |_| {
        let own = handle.clone();
        handle.update(|state: &mut State, _| state.connect(own));
    })
    .on_focus(|state, focused, _| {
        if focused {
            state.refresh();
        }
    })
    .run();
}
