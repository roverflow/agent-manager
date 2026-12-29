//! What an agent's file holds for a prompt, and how its size in tokens is estimated.

use std::collections::BTreeMap;

use super::key;
use crate::{Addition, Block, Mode, Prompt, estimate_tokens, render};

struct Case {
    name: &'static str,
    agent: &'static str,
    base: &'static str,
    blocks: &'static [(&'static str, bool)],
    codex: Option<(Mode, &'static str)>,
    rendered: &'static str,
}

const CASES: &[Case] = &[
    Case {
        name: "base, enabled blocks and the addition, a blank line apart",
        agent: "codex",
        base: "# Me\n\nBe brief.\n\n",
        blocks: &[
            ("\n## A\n", true),
            ("## B", false),
            ("## C\r\n- one\r\n", true),
        ],
        codex: Some((Mode::Append, "Codex only")),
        rendered: "# Me\n\nBe brief.\n\n## A\n\n## C\n- one\n\nCodex only\n",
    },
    Case {
        name: "another agent's addition stays out",
        agent: "claude_code",
        base: "Base",
        blocks: &[],
        codex: Some((Mode::Append, "Codex only")),
        rendered: "Base\n",
    },
    Case {
        name: "a replacement drops the base and the blocks",
        agent: "codex",
        base: "Base",
        blocks: &[("## A", true)],
        codex: Some((Mode::Replace, "  Own text  ")),
        rendered: "  Own text\n",
    },
    Case {
        name: "blank parts leave no gap",
        agent: "codex",
        base: " \n\n",
        blocks: &[("", true), ("## B 中文", true)],
        codex: None,
        rendered: "## B 中文\n",
    },
    Case {
        name: "what an editor leaves around a text is dropped, inside it is kept",
        agent: "codex",
        base: "\u{feff}\n# Me \u{a0}\u{2028}\u{85}\u{feff}\r\n",
        blocks: &[("  a\u{feff}b\u{85}c", true)],
        codex: Some((Mode::Append, "\u{85}\u{feff} \n")),
        rendered: "# Me\n\n  a\u{feff}b\u{85}c\n",
    },
    Case {
        name: "nothing written is an empty file",
        agent: "codex",
        base: "",
        blocks: &[],
        codex: None,
        rendered: "",
    },
];

#[test]
fn renders_the_base_blocks_and_addition() {
    for case in CASES {
        let blocks = case.blocks.iter().enumerate();
        let prompt = Prompt {
            base: case.base.into(),
            blocks: blocks
                .map(|(i, &(content, enabled))| Block {
                    id: i.to_string(),
                    name: i.to_string(),
                    content: content.into(),
                    enabled,
                })
                .collect(),
            additions: BTreeMap::from_iter(case.codex.map(|(mode, text)| {
                let text = text.into();
                (key("codex"), Addition { mode, text })
            })),
        };
        assert_eq!(
            render(&prompt, &key(case.agent)),
            case.rendered,
            "{}",
            case.name
        );
    }
}

#[test]
fn estimates_tokens_by_script() {
    for (text, tokens) in [
        ("", 0),
        ("abcd", 1),
        ("abcde\n", 2),
        ("one\n\nthree", 3),
        ("提示词", 3),
        ("用 pnpm", 3),
        ("🚀", 1),
        ("éééé", 1),
    ] {
        assert_eq!(estimate_tokens(text), tokens, "{text:?}");
    }
}
