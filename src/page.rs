//! The area on the right: routes to the active screen.

use rune::{El, Tx, col, el};

use crate::controls::{heading, line, main_button};
use crate::state::{Content, Page, State};
use crate::theme::Look;
use crate::{add, agent, project, prompt, settings, skills, sync};

pub(crate) fn view(state: &State, look: &Look) -> El {
    let page = col()
        .key("page")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .pt(26.0)
        .px(28.0)
        .fill(look.page);
    match &state.content {
        Content::Loading => page,
        Content::Failed(error) => page.child(failed(error, look)),
        Content::Ready(overview) => match &state.page {
            Page::Add => add::view(state, overview, look),
            Page::Skills => skills::view(state, overview, look),
            Page::Prompt => prompt::view(state, look),
            Page::Agent(_) => agent::view(state, look),
            Page::Project(_) => project::view(state, look),
            Page::Sync => sync::view(state, look),
            Page::Settings => settings::view(state, look),
        },
    }
}

fn failed(error: &str, look: &Look) -> El {
    col()
        .gap(look.px(8.0))
        .items_start()
        .child(heading("Can't open your library", look))
        .child(line(error, look).selectable(true))
        .child(el().h(look.px(6.0)))
        .child(
            main_button("try-again", "Try again", true, look)
                .on_press(|state: &mut State, _: &mut Tx| state.refresh()),
        )
}
