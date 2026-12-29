//! The controls that more than one screen uses.

use rune::tok::TextStyle;
use rune::{Anim, Current, El, Icon, el, icon, row, text};

use crate::icons;
use crate::theme::Look;

/// What every control shares: it answers the pointer at once, and shows a ring only to the
/// keyboard.
pub(crate) fn pressable(el: El, look: &Look, ring_offset: f32) -> El {
    el.role("button")
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .focusable(true)
        .focus_ring(2.0, ring_offset, look.accent)
}

/// The one button a screen is about. Without `enabled` it only says what it would do.
pub(crate) fn main_button(key: &str, words: &str, enabled: bool, look: &Look) -> El {
    let button = button(key, words, look).fill(if enabled { look.button } else { look.selected });
    let label = label(words, look).font(look.font(13.0, 600.0));
    if enabled {
        button
            .hover_fill(look.button_hover)
            .press_scale(0.98)
            .child(label.color(look.on_button))
    } else {
        button.disabled(true).child(label.color(look.muted))
    }
}

/// A button beside the main one, or in a row.
pub(crate) fn side_button(key: &str, words: &str, enabled: bool, look: &Look) -> El {
    let button = button(key, words, look).border(1.0, look.edge);
    let label = label(words, look);
    if enabled {
        button
            .fill(look.control)
            .hover_fill(look.hover)
            .press_fill(look.selected)
            .child(label)
    } else {
        button.disabled(true).child(label.color(look.muted))
    }
}

/// A button that looks like text, for what is rarely needed.
pub(crate) fn text_button(key: &str, words: &str, look: &Look) -> El {
    let button = button(key, words, look).h(look.px(26.0)).px(8.0);
    button
        .hover_fill(look.hover)
        .press_fill(look.selected)
        .child(label(words, look))
}

fn button(key: &str, words: &str, look: &Look) -> El {
    let button = el()
        .key(key)
        .label(words)
        .center()
        .h(look.px(32.0))
        .px(14.0)
        .shrink_by(0.0)
        .radius(7.0);
    pressable(button, look, 2.0)
}

fn label(words: &str, look: &Look) -> El {
    text(words)
        .key("label")
        .font(look.font(13.0, 500.0))
        .color(look.ink)
        .a11y_hidden()
}

/// One of a row of choices, of which one is on.
pub(crate) fn chip(key: &str, words: &str, on: bool, look: &Look) -> El {
    let chip = el()
        .key(key)
        .label(words)
        .center()
        .h(look.px(28.0))
        .px(9.0)
        .shrink_by(0.0)
        .radius(look.px(14.0))
        .checked(on);
    let chip = if on {
        chip.fill(look.tint).border(1.0, look.accent)
    } else {
        chip.fill(look.control)
            .border(1.0, look.edge)
            .hover_fill(look.hover)
            .press_fill(look.selected)
    };
    let ink = if on { look.accent } else { look.ink };
    pressable(chip, look, 2.0)
        .role("radio")
        .child(label(words, look).color(ink))
}

/// Whether a box is ticked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tick {
    Off,
    /// For some of what the box stands for.
    Some,
    On,
}

impl From<bool> for Tick {
    fn from(on: bool) -> Self {
        if on { Self::On } else { Self::Off }
    }
}

/// A row that can be ticked. Its box comes first; add the rest as children.
pub(crate) fn checkbox(
    key: &str,
    label: &str,
    tick: impl Into<Tick>,
    enabled: bool,
    look: &Look,
) -> El {
    let ticked = tick.into();
    let tick = el()
        .key("box")
        .size(look.px(15.0), look.px(15.0))
        .shrink_by(0.0)
        .center()
        .radius(4.0);
    let sign = if ticked == Tick::Some {
        &icons::MINUS
    } else {
        &icons::CHECK
    };
    let tick = if ticked == Tick::Off {
        tick.border(1.0, if enabled { look.muted } else { look.line })
    } else {
        let (fill, ink) = if enabled {
            (look.accent, look.on_accent)
        } else {
            (look.selected, look.muted)
        };
        tick.fill(fill).child(
            icon(sign, look.px(11.0))
                .key("icon")
                .color(ink)
                .a11y_hidden(),
        )
    };
    let row = row().key(key).label(label).items_center().gap(9.0);
    let row = if enabled {
        pressable(row, look, -2.0)
            .hover_fill(look.hover)
            .press_fill(look.selected)
    } else {
        row.disabled(true)
    };
    let row = row.role("checkbox");
    let row = if ticked == Tick::Some {
        row.checked_mixed()
    } else {
        row.checked(ticked == Tick::On)
    };
    row.child(tick)
}

/// A square button with only an icon, which `label` puts in words.
pub(crate) fn icon_button(
    key: &str,
    label: &str,
    of: &'static Icon,
    side: f32,
    size: f32,
    here: bool,
    look: &Look,
) -> El {
    let button = el()
        .key(key)
        .label(label)
        .help(label)
        .size(look.px(side), look.px(side))
        .center()
        .radius(6.0)
        .hover_group()
        .focus_selected(here)
        .child(
            icon(of, look.px(size))
                .key("icon")
                .color(if here { look.ink } else { look.muted })
                .group_color(look.ink)
                .a11y_hidden(),
        );
    let button = if here {
        button.fill(look.selected).current(Current::Page)
    } else {
        button.hover_fill(look.hover).press_fill(look.selected)
    };
    pressable(button, look, -2.0)
}

/// A compact on/off switch.
pub(crate) fn toggle_switch(key: &str, label: &str, on: bool, enabled: bool, look: &Look) -> El {
    let width = look.px(32.0);
    let height = look.px(18.0);
    let knob = look.px(12.0);
    let inset = look.px(3.0);
    let travel = width - knob - inset * 2.0;
    let thumb_color = if on {
        look.on_accent
    } else if enabled {
        look.muted
    } else {
        look.line
    };
    let thumb = el()
        .size(knob, knob)
        .radius(knob / 2.0)
        .fill(thumb_color)
        .ml(if on { inset + travel } else { inset })
        .a11y_hidden();
    let track = row()
        .key(key)
        .label(label)
        .help(label)
        .size(width, height)
        .shrink_by(0.0)
        .items_center()
        .radius(height / 2.0)
        .checked(on)
        .child(thumb);
    let track = if on {
        track.fill(if enabled { look.accent } else { look.selected })
    } else {
        track
            .fill(look.control)
            .border(1.0, if enabled { look.edge } else { look.line })
    };
    if enabled {
        let track = if on {
            track
        } else {
            track.hover_fill(look.hover).press_fill(look.selected)
        };
        pressable(track, look, 2.0).role("switch")
    } else {
        track.role("switch").disabled(true)
    }
}

pub(crate) fn heading(title: &str, look: &Look) -> El {
    text(title)
        .key("title")
        .role("heading")
        .font(look.font(20.0, 620.0).tracking(look.px(-0.3)))
        .color(look.ink)
        .wrap()
}

/// A sentence or more, in the quiet colour.
pub(crate) fn line(words: &str, look: &Look) -> El {
    text(words)
        .font(TextStyle {
            line_height: look.px(19.5),
            ..look.font(13.0, 400.0)
        })
        .color(look.muted)
        .wrap()
}
