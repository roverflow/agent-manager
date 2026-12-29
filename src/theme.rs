//! Colours, type and sizes.
//!
//! Each grey has one job, as in the slate scale of Radix Colors, and in the dark they share one
//! hue. What is closer to the reader is lighter: sidebar, page, card, control. Green says that something is on, is
//! there already, or waits for you, and nothing else is green.

use am_core::{Appearance, TextSize};
use rune::tok::TextStyle;
use rune::{Color, Cx};

/// How everything is drawn in one frame.
#[derive(Clone, Copy)]
pub(crate) struct Look {
    pub(crate) side: Color,
    pub(crate) page: Color,
    /// What holds things together on a page: a card, a list, a field.
    pub(crate) card: Color,
    /// What can be pressed, and what lies on top of everything else.
    pub(crate) control: Color,
    pub(crate) hover: Color,
    pub(crate) selected: Color,
    /// Around cards, and between parts.
    pub(crate) line: Color,
    /// Around what can be pressed or typed in.
    pub(crate) edge: Color,
    pub(crate) ink: Color,
    pub(crate) muted: Color,
    pub(crate) button: Color,
    pub(crate) button_hover: Color,
    pub(crate) on_button: Color,
    pub(crate) accent: Color,
    /// Behind the accent colour.
    pub(crate) tint: Color,
    pub(crate) on_accent: Color,
    pub(crate) warning: Color,
    pub(crate) danger: Color,
    pub(crate) shade: Color,
    /// The size of the window.
    pub(crate) window: (f32, f32),
    scale: f32,
}

fn dark() -> Look {
    Look {
        side: Color::srgb(0x10_1214),
        page: Color::srgb(0x18_1A1D),
        card: Color::srgb(0x23_2528),
        control: Color::srgb(0x2B_2D31),
        hover: Color::srgb(0x33_363A),
        selected: Color::srgb(0x3B_3F44),
        line: Color::srgb(0x3B_3F44),
        edge: Color::srgb(0x4C_5057),
        ink: Color::srgb(0xED_EEF0),
        muted: Color::srgb(0xB2_B6BC),
        button: Color::srgb(0xED_EEF0),
        button_hover: Color::srgb(0xFF_FFFF),
        on_button: Color::srgb(0x18_1A1D),
        accent: Color::srgb(0x34_D399),
        tint: Color::srgb(0x0B_3B2C),
        on_accent: Color::srgb(0x06_281C),
        warning: Color::srgb(0xF5_B14C),
        danger: Color::srgb(0xFF_8080),
        shade: Color::srgb(0x00_0000).alpha(0.5),
        window: (0.0, 0.0),
        scale: 1.0,
    }
}

fn light() -> Look {
    Look {
        side: Color::srgb(0xF0_F0F3),
        page: Color::srgb(0xF9_F9FB),
        card: Color::srgb(0xFF_FFFF),
        control: Color::srgb(0xFF_FFFF),
        hover: Color::srgb(0xE8_E8EC),
        selected: Color::srgb(0xE0_E1E6),
        line: Color::srgb(0xD9_D9E0),
        edge: Color::srgb(0xCD_CED6),
        ink: Color::srgb(0x1C_2024),
        muted: Color::srgb(0x60_646C),
        button: Color::srgb(0x1C_2024),
        button_hover: Color::srgb(0x36_3A3F),
        on_button: Color::srgb(0xFF_FFFF),
        accent: Color::srgb(0x04_6B4E),
        tint: Color::srgb(0xD6_F1E3),
        on_accent: Color::srgb(0xFF_FFFF),
        warning: Color::srgb(0x8A_4B00),
        danger: Color::srgb(0xC4_231F),
        shade: Color::srgb(0x00_0000).alpha(0.14),
        window: (0.0, 0.0),
        scale: 1.0,
    }
}

impl Look {
    pub(crate) fn new<S>(cx: &Cx<S>, appearance: Appearance, text_size: TextSize) -> Self {
        let is_dark = match appearance {
            Appearance::System => cx.system_dark(),
            Appearance::Light => false,
            Appearance::Dark => true,
        };
        let mut look = if is_dark { dark() } else { light() };
        look.window = cx.window_size();
        if cx.system_increased_contrast() {
            look.line = look.muted;
            look.edge = look.muted;
            look.muted = look.ink;
        }
        look.scale = (cx.system_text_scale() * text_size.factor()).clamp(0.8, 1.6);
        look
    }

    /// A length that grows with the user's text size.
    pub(crate) fn px(&self, points: f32) -> f32 {
        points * self.scale
    }

    pub(crate) fn font(&self, size: f32, weight: f32) -> TextStyle {
        TextStyle::new(self.px(size), weight)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(one: Color, other: Color) -> f32 {
        let (one, other) = (one.luminance(), other.luminance());
        (one.max(other) + 0.05) / (one.min(other) + 0.05)
    }

    #[test]
    fn every_text_can_be_read_on_everything_it_is_written_on() {
        for look in [dark(), light()] {
            let below = [
                look.side,
                look.page,
                look.card,
                look.control,
                look.hover,
                look.selected,
            ];
            for text in [look.ink, look.muted, look.accent, look.warning] {
                for surface in below {
                    let found = contrast(text, surface);
                    assert!(found >= 4.5, "{} on {}: {found}", text.hex(), surface.hex());
                }
            }
            let pairs = [
                (look.danger, look.page),
                (look.danger, look.card),
                (look.danger, look.control),
                (look.accent, look.tint),
                (look.on_accent, look.accent),
                (look.on_button, look.button),
                (look.on_button, look.button_hover),
            ];
            for (text, surface) in pairs {
                let found = contrast(text, surface);
                assert!(found >= 4.5, "{} on {}: {found}", text.hex(), surface.hex());
            }
        }
    }

    #[test]
    fn neighbouring_surfaces_can_be_told_apart() {
        let steps = |look: Look| {
            [
                (look.side, look.page),
                (look.page, look.card),
                (look.control, look.hover),
                (look.hover, look.selected),
            ]
        };
        for (lower, upper) in steps(dark()).into_iter().chain(steps(light())) {
            let found = contrast(lower, upper);
            assert!(
                found >= 1.05,
                "{} and {}: {found}",
                lower.hex(),
                upper.hex()
            );
        }
        for look in [dark(), light()] {
            assert!(contrast(look.line, look.page) >= 1.3);
            assert!(contrast(look.edge, look.card) >= 1.5);
        }
    }
}
