//! What the user writes, the text each agent gets out of it, and the way back: which part
//! an edit made in an agent's file belongs to.

use std::collections::BTreeMap;

use am_agents::AgentKey;
use serde::{Deserialize, Serialize};

/// The global prompt as the user wrote it. It is the same on every machine.
///
/// A new one has an empty base and a few blocks to switch on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prompt {
    /// What every agent gets first.
    pub base: String,
    /// Named texts that follow the base, in this order.
    pub blocks: Vec<Block>,
    /// What one agent gets on top or instead.
    #[serde(default)]
    pub additions: BTreeMap<AgentKey, Addition>,
}

/// A named text that can be switched on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    /// Differs from every other block's.
    pub id: String,
    /// The name to show. It is not part of the text.
    pub name: String,
    /// The text.
    pub content: String,
    /// Whether agents get it.
    pub enabled: bool,
}

/// What one agent gets besides, or in place of, the shared text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Addition {
    /// On top or instead.
    pub mode: Mode,
    /// The text.
    pub text: String,
}

/// How an [`Addition`] combines with the shared text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// After the base and the blocks.
    #[default]
    Append,
    /// Instead of them.
    Replace,
}

/// The part of the prompt that a change made in an agent's file belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// The base.
    Base,
    /// The block with this id.
    Block(String),
    /// The agent's own addition.
    Addition,
}

const STARTERS: [(&str, &str, &str); 3] = [
    (
        "coding-standards",
        "Coding Standards",
        "## Coding standards

- Follow the style of the file you are in before any general rule.
- Make the smallest change that solves the problem. Leave unrelated code alone.
- Reuse the helpers and components that are there. Ask before adding a dependency.
- Comment only what the code cannot say.",
    ),
    (
        "verification",
        "Verification",
        "## Verification

- Run the tests, the linter and the type checker for what you changed.
- For a bug fix, add a test that fails without the fix.
- Report what you ran and its result. Say so when something was not checked.",
    ),
    (
        "git-hygiene",
        "Git Hygiene",
        "## Git hygiene

- Commit or push only when asked.
- Keep one topic per commit, with a message that says why.
- Never discard uncommitted work or rewrite shared history.",
    ),
];

impl Default for Prompt {
    fn default() -> Self {
        Self {
            base: String::new(),
            blocks: STARTERS
                .map(|(id, name, content)| Block {
                    id: id.into(),
                    name: name.into(),
                    content: content.into(),
                    enabled: false,
                })
                .into(),
            additions: BTreeMap::new(),
        }
    }
}

/// The exact content of an agent's file: empty, or the parts a blank line apart and one
/// line end after the last.
#[must_use]
pub fn render(prompt: &Prompt, agent: &AgentKey) -> String {
    let parts = parts(prompt, agent);
    let mut text = join(parts.iter().map(|(_, text)| text.as_str()));
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

/// About how many tokens a text is. Every model counts its own way, so this is only a
/// stable estimate: one for four characters, and one for each Chinese, Japanese or Korean
/// character or emoji.
#[must_use]
pub fn estimate_tokens(text: &str) -> usize {
    let (wide, other) = text.chars().fold((0_usize, 0_usize), |(wide, other), c| {
        if c >= '\u{2e80}' {
            (wide + 1, other)
        } else {
            (wide, other + 1)
        }
    });
    wide + other.div_ceil(4)
}

/// A byte order mark, line endings and blank lines around a text are the editor's, not the
/// author's.
pub(crate) fn normalize(text: &str) -> String {
    const BYTE_ORDER_MARK: char = '\u{feff}';
    let text = text.replace("\r\n", "\n");
    let text = text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(&text);
    text.trim_end_matches(|c: char| c.is_whitespace() || c == BYTE_ORDER_MARK)
        .trim_start_matches('\n')
        .to_string()
}

fn parts(prompt: &Prompt, agent: &AgentKey) -> Vec<(Part, String)> {
    let addition = prompt.additions.get(agent);
    let mut parts = Vec::new();
    if addition.is_none_or(|addition| addition.mode == Mode::Append) {
        parts.push((Part::Base, &prompt.base));
        let blocks = prompt.blocks.iter().filter(|block| block.enabled);
        parts.extend(blocks.map(|block| (Part::Block(block.id.clone()), &block.content)));
    }
    parts.extend(addition.map(|addition| (Part::Addition, &addition.text)));
    parts
        .into_iter()
        .map(|(part, text)| (part, normalize(text)))
        .filter(|(_, text)| !text.is_empty())
        .collect()
}

fn join<'a>(texts: impl IntoIterator<Item = &'a str>) -> String {
    let texts: Vec<&str> = texts
        .into_iter()
        .filter(|text| !text.trim().is_empty())
        .collect();
    texts.join("\n\n")
}

/// Finds the one part to change, and its new text, so that the agent gets `edited`.
/// `None` when the edits touch more than one.
pub(crate) fn changed_part(
    prompt: &Prompt,
    agent: &AgentKey,
    edited: &str,
) -> Option<(Part, String)> {
    let parts = parts(prompt, agent);
    let edited = normalize(edited);
    parts.iter().enumerate().find_map(|(at, (part, _))| {
        let (before, after) = (&parts[..at], &parts[at + 1..]);
        if edited == join(before.iter().chain(after).map(|(_, text)| text.as_str())) {
            return Some((part.clone(), String::new()));
        }
        let rest = before.iter().try_fold(edited.as_str(), |s, (_, text)| {
            s.strip_prefix(text)?.strip_prefix("\n\n")
        })?;
        let text = after.iter().rev().try_fold(rest, |s, (_, text)| {
            s.strip_suffix(text)?.strip_suffix("\n\n")
        })?;
        Some((part.clone(), normalize(text)))
    })
}

pub(crate) fn set_part(prompt: &mut Prompt, agent: &AgentKey, part: &Part, text: String) {
    match part {
        Part::Base => prompt.base = text,
        Part::Block(id) => {
            if let Some(block) = prompt.blocks.iter_mut().find(|block| block.id == *id) {
                block.content = text;
            }
        }
        Part::Addition => prompt.additions.entry(agent.clone()).or_default().text = text,
    }
}

/// Adds `text` to `base`, unless one already has all the lines of the other.
pub(crate) fn merge(base: &str, text: &str) -> String {
    let base = normalize(base);
    let lines = |text: &str| format!("\n{text}\n");
    if lines(&base).contains(&lines(text)) {
        base
    } else if lines(text).contains(&lines(&base)) {
        text.to_string()
    } else {
        join([base.as_str(), text])
    }
}
