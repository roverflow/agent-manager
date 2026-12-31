//! The skills in the library: finding them, choosing which agents have them, updating and
//! removing them.

mod changes;
mod details;
mod pick_bar;
mod row;
#[cfg(test)]
mod tests;
mod view;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

use am_core::SkillOverview;
use am_core::agents::AgentKey;
use am_core::library::SkillName;
use rune::{El, TextEdit, icon, row, text};

pub(crate) use changes::{Changes, Dragged, Held};
pub(crate) use view::view;

use crate::controls::pressable;
use crate::icons;
use crate::state::{Content, State};
use crate::theme::Look;

/// Which skills are listed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Shown {
    #[default]
    All,
    ToUpdate,
    Unused,
    Tagged(String),
}

/// What the page holds. It stays when the user looks at another page meanwhile.
#[derive(Default)]
pub(crate) struct Skills {
    pub(crate) query: TextEdit,
    pub(crate) shown: Shown,
    pub(crate) picked: BTreeSet<SkillName>,
    /// The skill whose details are beside the list.
    pub(crate) open: Option<SkillName>,
    /// The agent in the sidebar that skills are being dragged over.
    pub(crate) over: Option<AgentKey>,
    /// The project in the sidebar that skills are being dragged over.
    pub(crate) over_project: Option<PathBuf>,
    pub(crate) changes: Changes,
    pub(crate) updating: BTreeSet<SkillName>,
}

impl State {
    pub(crate) fn skill(&self, name: &SkillName) -> Option<&SkillOverview> {
        let skills = &self.overview()?.skills;
        skills.iter().find(|skill| skill.name == *name)
    }

    /// Lets go of what is no longer there.
    pub(crate) fn tidy_skills(&mut self) {
        let Content::Ready(overview) = &self.content else {
            return;
        };
        let names: BTreeSet<&SkillName> = overview.skills.iter().map(|one| &one.name).collect();
        let skills = &mut self.skills;
        skills.picked.retain(|name| names.contains(name));
        skills.open.take_if(|name| !names.contains(name));
        self.updates.retain(|name| names.contains(name));
        if let Shown::Tagged(tag) = &skills.shown
            && !overview.skills.iter().any(|one| one.tags.contains(tag))
        {
            skills.shown = Shown::All;
        }
        skills.changes.were_read();
    }

    fn is_shown(&self, skill: &SkillOverview, shown: &Shown) -> bool {
        match shown {
            Shown::All => true,
            Shown::ToUpdate => self.updates.contains(&skill.name),
            Shown::Unused => self.is_unused(skill),
            Shown::Tagged(tag) => skill.tags.contains(tag),
        }
    }

    fn is_unused(&self, skill: &SkillOverview) -> bool {
        let agents = self.overview().map(|overview| &overview.agents);
        let mut agents = agents.into_iter().flatten();
        agents.all(|agent| self.held(skill, &agent.key) == Held::No)
    }

    /// Positions in the overview of the skills to list.
    fn listed(&self) -> Rc<[usize]> {
        let query = self.skills.query.text.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let skills = self.overview().map(|overview| &overview.skills);
        let fits = |skill: &SkillOverview| {
            self.is_shown(skill, &self.skills.shown) && words.iter().all(|word| says(skill, word))
        };
        skills
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, skill)| fits(skill))
            .map(|(at, _)| at)
            .collect()
    }

    /// The ticked skills that are listed, so that nothing out of sight ever changes.
    fn picks(&self, listed: &[usize]) -> Vec<SkillName> {
        if self.skills.picked.is_empty() {
            return Vec::new();
        }
        let Some(overview) = self.overview() else {
            return Vec::new();
        };
        listed
            .iter()
            .filter_map(|at| overview.skills.get(*at))
            .map(|skill| &skill.name)
            .filter(|name| self.skills.picked.contains(name))
            .cloned()
            .collect()
    }

    fn toggle_pick(&mut self, name: &SkillName) {
        if !self.skills.picked.remove(name) {
            self.skills.picked.insert(name.clone());
        }
    }

    /// Ticks everything listed, or none of it when all of it is ticked. What is ticked out of
    /// sight stays so.
    fn toggle_all(&mut self) {
        let listed = self.listed();
        let ticked = self.picks(&listed);
        if ticked.len() == listed.len() {
            self.skills.picked.retain(|name| !ticked.contains(name));
            return;
        }
        let Some(overview) = self.overview() else {
            return;
        };
        let names: Vec<SkillName> = listed
            .iter()
            .filter_map(|at| overview.skills.get(*at))
            .map(|skill| skill.name.clone())
            .collect();
        self.skills.picked.extend(names);
    }
}

pub(crate) fn accent_update_button(
    key: &str,
    words: &str,
    height: f32,
    font_size: f32,
    icon_size: f32,
    look: &Look,
) -> El {
    let button = row()
        .key(key)
        .label(words)
        .h(look.px(height))
        .px(11.0)
        .gap(6.0)
        .shrink_by(0.0)
        .items_center()
        .radius(7.0)
        .fill(look.tint)
        .border(1.0, look.accent.alpha(0.55))
        .hover_border(look.accent)
        .press_scale(0.98)
        .child(
            icon(&icons::ARROW_UP, look.px(icon_size))
                .key("icon")
                .color(look.accent)
                .a11y_hidden(),
        )
        .child(
            text(words)
                .key("label")
                .font(look.font(font_size, 600.0))
                .color(look.accent)
                .a11y_hidden(),
        );
    pressable(button, look, 2.0)
}

pub(crate) fn remove_button(key: &str, help: &str, look: &Look) -> El {
    let button = row()
        .key(key)
        .label("Remove")
        .help(help)
        .h(look.px(30.0))
        .px(11.0)
        .gap(6.0)
        .shrink_by(0.0)
        .items_center()
        .radius(7.0)
        .fill(look.control)
        .border(1.0, look.edge)
        .hover_fill(look.hover)
        .hover_border(look.danger.alpha(0.6))
        .press_fill(look.selected)
        .child(
            icon(&icons::TRASH, look.px(13.0))
                .key("icon")
                .color(look.danger)
                .a11y_hidden(),
        )
        .child(
            text("Remove")
                .key("label")
                .font(look.font(12.5, 500.0))
                .color(look.danger)
                .a11y_hidden(),
        );
    pressable(button, look, 2.0)
}

fn says(skill: &SkillOverview, word: &str) -> bool {
    let has = |text: &str| text.to_lowercase().contains(word);
    has(skill.name.as_str())
        || has(&skill.about)
        || skill.from.as_deref().is_some_and(has)
        || skill.tags.iter().any(|tag| has(tag))
}
