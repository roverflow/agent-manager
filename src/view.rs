//! The view. Under `rune dev`, edits to function bodies here can patch live.

use rune::{Cursor, Cx, El, row};

use crate::state::State;
use crate::theme::Look;
use crate::{page, sidebar};

pub(crate) fn view(state: &State, cx: &mut Cx<State>) -> El {
    cx.keyboard_focus_only();
    cx.press_on_return();
    cx.press_cursor(Cursor::Pointer);
    let look = Look::new(cx, state.appearance, state.text_size);
    row()
        .key("root")
        .w_full()
        .h_full()
        .items_stretch()
        .fill(look.page)
        .child(sidebar::view(state, &look))
        .child(page::view(state, &look))
}
