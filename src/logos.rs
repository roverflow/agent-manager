//! The logos of the agents, by agent key.

use std::collections::HashMap;

use rune::{El, Icon, Pixels, SurfaceFit, el, icon, image::png_rgba_bytes, text};

use crate::theme::Look;

enum Art {
    Svg(Icon),
    Png(&'static [u8]),
}

macro_rules! svg {
    ($key:literal) => {
        (
            $key,
            Art::Svg(Icon::svg(
                $key,
                include_str!(concat!("../assets/agents/", $key, ".svg")),
            )),
        )
    };
}

macro_rules! png {
    ($key:literal) => {
        (
            $key,
            Art::Png(include_bytes!(concat!("../assets/agents/", $key, ".png"))),
        )
    };
}

static ART: &[(&str, Art)] = &[
    png!("adal"),
    svg!("amp"),
    png!("antigravity"),
    svg!("augment"),
    png!("bob"),
    svg!("claude_code"),
    png!("cline"),
    svg!("codebuddy"),
    svg!("codex"),
    svg!("command_code"),
    png!("continue"),
    png!("cortex"),
    png!("crush"),
    png!("cursor"),
    png!("deepagents"),
    svg!("deepseek_harness"),
    svg!("droid"),
    svg!("firebender"),
    png!("freebuff"),
    svg!("gemini_cli"),
    png!("github_copilot"),
    svg!("gitlab_duo"),
    png!("goose"),
    svg!("grok"),
    png!("hermes"),
    png!("iflow"),
    png!("junie"),
    svg!("kilo_code"),
    svg!("kimi"),
    svg!("kiro"),
    png!("kode"),
    png!("mcpjam"),
    png!("minimax_code"),
    svg!("mistral_vibe"),
    png!("mux"),
    png!("neovate"),
    svg!("omp_agent"),
    svg!("openclaw"),
    png!("opencode"),
    png!("openhands"),
    svg!("pi"),
    png!("pochi"),
    svg!("qoder"),
    png!("qwen_code"),
    png!("replit"),
    svg!("roo_code"),
    svg!("t3"),
    svg!("trae"),
    svg!("trae_cn"),
    svg!("warp"),
    svg!("windsurf"),
    png!("workbuddy"),
    svg!("zcode"),
    png!("zencoder"),
];

/// Pictures in one colour. They are drawn in the colour of the text instead, as the drawings in
/// `currentColor` are, so they show on either background.
const ONE_COLOUR: &[&str] = &["goose", "mux", "neovate"];

/// Decoded once, since the sidebar is rebuilt on every change.
pub(crate) struct Logos(HashMap<&'static str, Pixels>);

impl Default for Logos {
    fn default() -> Self {
        Self(
            ART.iter()
                .filter_map(|(key, art)| match art {
                    Art::Png(bytes) => Some((*key, pixels(bytes)?)),
                    Art::Svg(_) => None,
                })
                .collect(),
        )
    }
}

impl Logos {
    /// The logo of an agent, or its initials when it has none. An agent with a `badge` shows the
    /// logo of the agent it belongs to in the bottom-right corner.
    pub(crate) fn view(&self, key: &str, badge: Option<&str>, name: &str, look: &Look) -> El {
        let Some(badge_key) = badge else {
            return self.base(key, name, look);
        };
        let size = look.px(16.0);
        let pill = look.px(10.0);
        let glyph = look.px(7.0);
        let offset = size - pill + look.px(2.0);
        let mark = match ART.iter().find(|(known, _)| *known == badge_key) {
            Some((_, Art::Svg(art))) => icon(art, glyph).color(look.on_button),
            _ => text(initials(badge_key))
                .font(look.font(6.0, 700.0))
                .color(look.on_button),
        };
        el().size(size, size)
            .shrink_by(0.0)
            .child(self.base(key, name, look))
            .child(
                el().absolute(offset, offset)
                    .size(pill, pill)
                    .radius(look.px(3.0))
                    .fill(look.ink)
                    .border(1.0, look.card)
                    .center()
                    .child(mark),
            )
    }

    fn base(&self, key: &str, name: &str, look: &Look) -> El {
        let size = look.px(16.0);
        let key = match key {
            "workbuddy_overseas" => "workbuddy",
            key => key,
        };
        let art = ART.iter().find(|(known, _)| *known == key);
        if let Some((_, Art::Svg(art))) = art {
            icon(art, size).color(look.ink)
        } else if let Some((key, Art::Png(_))) = art
            && let Some(pixels) = self.0.get(key)
        {
            let picture = el().size(size, size).pixels_fit(pixels, SurfaceFit::Fit);
            if ONE_COLOUR.contains(key) {
                picture.pixels_tint(look.ink)
            } else {
                picture
            }
        } else {
            el().size(size, size)
                .radius(look.px(4.0))
                .fill(look.selected)
                .center()
                .child(
                    text(initials(name))
                        .font(look.font(8.0, 600.0))
                        .color(look.muted),
                )
        }
    }
}

fn pixels(png: &[u8]) -> Option<Pixels> {
    let (width, height, rgba) = png_rgba_bytes(png)?;
    Some(Pixels::from_rgba(width, height, rgba))
}

/// Two letters: "Rovo CLI" is RC, "Aider" is AI.
fn initials(name: &str) -> String {
    let mut words = name
        .split_whitespace()
        .filter_map(|word| word.chars().next());
    let letters: String = match (words.next(), words.next()) {
        (Some(first), Some(second)) => [first, second].into_iter().collect(),
        _ => name.trim().chars().take(2).collect(),
    };
    letters.to_uppercase()
}
