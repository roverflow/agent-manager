//! The sidebar: what there is, where to go, and what needs the user.

use am_core::Overview;
use am_core::storage::Timestamp;
use rune::{
    Color, Current, El, FileDialogOptions, Icon, PayloadHover, ScrollPos, ScrollSpec, Spring, Tx,
    col, el, icon, row, spacer, text,
};

use crate::controls::{icon_button, pressable};
use crate::icons;
use crate::outcome::Outcome;
use crate::skills::Dragged;
use crate::state::{Page, State};
use crate::status::{self, Status, Tone};
use crate::theme::Look;

pub(crate) const WIDTH: f32 = 240.0;
const ROW: f32 = 30.0;
const HEADING: f32 = 28.0;
const GROUP_GAP: f32 = 14.0;
const FOLD: Spring = Spring::new(0.32, 0.0);
const LIST: &str = "list";

/// Where the list of agents and projects is scrolled to, as last reported.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Scroll {
    offset: f32,
    viewport: f32,
}

/// What the list hides at its edges.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Hidden {
    above: bool,
    below: bool,
    /// All the projects are below, so their heading waits at the bottom edge.
    projects: bool,
}

impl Hidden {
    fn at(scroll: Scroll, agents: f32, projects: f32, heading: f32) -> Self {
        let bottom = scroll.offset + scroll.viewport;
        let measured = scroll.viewport > 0.0;
        Self {
            above: scroll.offset > 0.5,
            below: measured && agents + projects > bottom + 0.5,
            projects: measured && agents + heading > bottom + 0.5,
        }
    }
}

/// A heading and its rows.
struct Group {
    name: &'static str,
    rows: Vec<El>,
    /// What the heading says while its rows are out of sight.
    summary: Option<Status>,
    folded: bool,
}

impl Group {
    fn new(name: &'static str, rows: Vec<(El, Option<Status>)>, folded: bool) -> Self {
        let count = rows.len();
        let mut summary = (count > 0).then(|| Status::count(count));
        let rows = rows
            .into_iter()
            .map(|(row, status)| {
                if let Some(status) = status
                    && summary.as_ref().is_none_or(|most| status.tone > most.tone)
                {
                    summary = Some(status);
                }
                row
            })
            .collect();
        Self {
            name,
            rows,
            summary,
            folded: folded && count > 0,
        }
    }

    /// Its height once nothing moves.
    fn height(&self, look: &Look) -> f32 {
        let rows = if self.folded || self.rows.is_empty() {
            0.0
        } else {
            self.rows
                .iter()
                .fold(GROUP_GAP, |height, _| height + look.px(ROW))
        };
        look.px(HEADING) + rows
    }

    /// Its name, which folds it. With no rows there is nothing to fold.
    fn fold_button(&self, out_of_sight: bool, look: &Look) -> El {
        let name = text(self.name)
            .key("label")
            .font(look.font(12.0, 400.0))
            .color(look.muted);
        let title = row()
            .key(format!("fold-{}", self.name))
            .grow(1.0)
            .min_w(0.0)
            .h(look.px(26.0))
            .pl(9.0)
            .pr(9.0)
            .gap(4.0)
            .items_center()
            .radius(6.0);
        let Some(summary) = &self.summary else {
            return title.child(name);
        };
        let quarter = std::f32::consts::FRAC_PI_2;
        let chevron = icon(&icons::CHEVRON, look.px(12.0))
            .key("chevron")
            .color(look.muted)
            .rotate(if self.folded { -quarter } else { 0.0 })
            .rotate_motion(FOLD)
            .a11y_hidden();
        let chevron = if self.folded {
            chevron
        } else {
            chevron.group_opacity(0.0, 1.0)
        };
        let shown = self.folded || out_of_sight;
        let spoken = if shown {
            format!("{}, {}", self.name, summary.text)
        } else {
            self.name.to_owned()
        };
        let title = title
            .label(spoken)
            .expanded(!self.folded)
            .hover_group()
            .hover_fill(look.hover)
            .press_fill(look.selected)
            .child(name.group_color(look.ink).a11y_hidden())
            .child(chevron)
            .child(spacer())
            .child(status_text(summary, look).opacity(if shown { 1.0 } else { 0.0 }));
        pressable(title, look, -2.0)
    }

    fn body(self) -> El {
        let gap = if self.rows.is_empty() { 0.0 } else { GROUP_GAP };
        let body = col()
            .key(format!("rows-{}", self.name))
            .w_full()
            .animated_height_auto(!self.folded, FOLD)
            .child(col().w_full().pb(gap).children(self.rows));
        if self.folded { body.inert() } else { body }
    }
}

pub(crate) fn view(state: &State, look: &Look) -> El {
    let ready = state.overview();
    let (list, below) = match ready {
        Some(overview) => list(state, overview, look),
        None => (el().key(LIST).grow(1.0), false),
    };
    col()
        .key("sidebar")
        .role("navigation")
        .label("Sidebar")
        .focus_group()
        .w(look.px(WIDTH))
        .h_full()
        .min_h(0.0)
        .pt(12.0)
        .px(8.0)
        .pb(8.0)
        .fill(look.side)
        .border_sides([0.0, 1.0, 0.0, 0.0], look.line)
        .child(brand(look))
        .child(add_skills(state, look))
        .child(library(state, ready, look))
        .child(list)
        .child(foot(state, ready, below, look))
}

fn brand(look: &Look) -> El {
    row()
        .key("brand")
        .h(look.px(28.0))
        .mb(10.0)
        .px(7.0)
        .gap(7.0)
        .items_center()
        .child(
            icon(&icons::MARK, look.px(20.0))
                .key("icon")
                .color(look.ink)
                .a11y_hidden(),
        )
        .child(
            text("Agent Manager")
                .key("label")
                .font(look.font(13.0, 600.0))
                .color(look.ink),
        )
}

/// The one solid button. On its own page it is quiet, so that page's button stands out.
fn add_skills(state: &State, look: &Look) -> El {
    let here = state.page == Page::Add;
    let ink = if here { look.ink } else { look.on_button };
    let button = row()
        .key("add")
        .label("Add skills")
        .h(look.px(34.0))
        .mb(12.0)
        .px(9.0)
        .gap(9.0)
        .items_center()
        .radius(7.0)
        .press_scale(0.98)
        .focus_selected(here)
        .child(
            icon(&icons::PLUS, look.px(16.0))
                .key("icon")
                .color(ink)
                .a11y_hidden(),
        )
        .child(
            text("Add skills")
                .key("label")
                .font(look.font(13.0, 600.0))
                .color(ink)
                .a11y_hidden(),
        );
    let button = if here {
        button.fill(look.selected).current(Current::Page)
    } else {
        button.fill(look.button).hover_fill(look.button_hover)
    };
    pressable(button, look, 2.0).on_press(|state: &mut State, _: &mut Tx| state.open_add())
}

fn library(state: &State, ready: Option<&Overview>, look: &Look) -> El {
    let backup = ready.and_then(|all| all.backup.as_ref().ok());
    let skills = ready.map(|all| status::library(all.names.len(), state.updates.len(), backup));
    let prompt = ready.and_then(|all| status::prompts(&all.prompts_to_review));
    col()
        .key("library")
        .child(
            Row {
                key: "skills",
                icon: glyph(&icons::SKILLS, look),
                name: "Skills",
                ink: look.ink,
                status: skills.as_ref(),
                tip: None,
            }
            .to(Page::Skills, state, look),
        )
        .child(
            Row {
                key: "prompt",
                icon: glyph(&icons::PROMPT, look),
                name: "Global prompt",
                ink: look.ink,
                status: prompt.as_ref(),
                tip: None,
            }
            .to(Page::Prompt, state, look),
        )
}

fn glyph(of: &'static Icon, look: &Look) -> El {
    icon(of, look.px(16.0)).color(look.ink)
}

/// A place to go: its icon, its name, and what needs the user there.
struct Row<'a> {
    key: &'a str,
    icon: El,
    name: &'a str,
    ink: Color,
    status: Option<&'a Status>,
    /// Shown when the status has nothing to explain.
    tip: Option<&'a str>,
}

impl Row<'_> {
    fn to(self, page: Page, state: &State, look: &Look) -> El {
        let here = state.page == page;
        let spoken = match self.status {
            Some(status) => format!("{}, {}", self.name, status.text),
            None => self.name.to_owned(),
        };
        let row = row()
            .key(self.key)
            .label(spoken)
            .w_full()
            .h(look.px(ROW))
            .px(9.0)
            .gap(9.0)
            .items_center()
            .radius(6.0)
            .focus_selected(here)
            .child(self.icon.key("icon").a11y_hidden())
            .child(
                text(self.name)
                    .key("label")
                    .font(look.font(13.0, if here { 600.0 } else { 400.0 }))
                    .color(self.ink)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate()
                    .help_when_truncated(self.name)
                    .a11y_hidden(),
            )
            .children(self.status.map(|status| status_text(status, look)));
        let row = if here {
            row.fill(look.selected).current(Current::Page)
        } else {
            row.hover_fill(look.hover).press_fill(look.selected)
        };
        let row = match self
            .status
            .and_then(|status| status.tip.as_deref())
            .or(self.tip)
        {
            Some(tip) => row.help(tip),
            None => row,
        };
        pressable(row, look, -2.0).on_press(move |state: &mut State, _: &mut Tx| match &page {
            Page::Prompt => state.open_prompt(),
            Page::Agent(key) => state.open_agent(key.clone()),
            Page::Project(path) => state.open_project(path.clone()),
            Page::Sync => state.open_sync(),
            Page::Settings => state.open_settings(),
            _ => state.page = page.clone(),
        })
    }
}

fn status_text(status: &Status, look: &Look) -> El {
    let weight = if status.tone == Tone::Problem {
        550.0
    } else {
        450.0
    };
    text(status.text.as_str())
        .key("status")
        .font(look.font(12.0, weight))
        .font_features([(*b"tnum", 1)])
        .color(status.tone.color(look))
        .a11y_hidden()
}

/// The part that scrolls, and whether it has more below its bottom edge.
fn list(state: &State, overview: &Overview, look: &Look) -> (El, bool) {
    let agents = Group::new("Agents", agents(state, overview, look), state.agents_folded);
    let projects = Group::new(
        "Projects",
        projects(state, overview, look),
        state.projects_folded,
    );
    let start_of_projects = if agents.rows.is_empty() {
        look.px(HEADING + ROW) + GROUP_GAP
    } else {
        agents.height(look)
    };
    let end = projects.height(look);
    let heading = look.px(HEADING);
    let hides = move |scroll| Hidden::at(scroll, start_of_projects, end, heading);
    let hidden = hides(state.scroll);

    let line = |shown: bool| if shown { look.line } else { look.side };
    let agents_heading = group_heading("agents-heading", look)
        .sticky_top(0.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], line(hidden.above))
        .child(
            agents
                .fold_button(false, look)
                .on_press(|state: &mut State, _: &mut Tx| {
                    state.agents_folded = !state.agents_folded;
                }),
        );
    let agents_section = col().key("agents").w_full().child(agents_heading);
    let agents_section = if agents.rows.is_empty() {
        agents_section.child(no_agents(look))
    } else {
        agents_section.child(agents.body())
    };

    let fold_projects = projects.fold_button(hidden.projects, look);
    let fold_projects = if projects.rows.is_empty() {
        fold_projects
    } else {
        fold_projects.on_press(move |state: &mut State, tx: &mut Tx| {
            if hidden.projects {
                state.projects_folded = false;
                tx.scroll_to(LIST, 0.0, start_of_projects);
            } else {
                state.projects_folded = !state.projects_folded;
            }
        })
    };
    let projects_heading = group_heading("projects-heading", look)
        .pr(look.px(2.0))
        .border_sides([1.0, 0.0, 0.0, 0.0], line(hidden.projects))
        .child(fold_projects)
        .child(add_projects(look));
    let projects_heading = if hidden.projects {
        projects_heading.sticky_bottom(0.0)
    } else {
        projects_heading.sticky_top(0.0)
    };

    let list = col()
        .key(LIST)
        .w_full()
        .mt(12.0)
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .on_scroll_offset_state(move |state: &mut State, at: ScrollPos, tx: &mut Tx| {
            state.scroll = Scroll {
                offset: at.offset[1],
                viewport: at.viewport[1],
            };
            if hides(state.scroll) == hidden {
                tx.live_only();
            }
        })
        .child(agents_section)
        .child(projects_heading)
        .child(projects.body());
    (list, hidden.below && !hidden.projects)
}

fn group_heading(key: &str, look: &Look) -> El {
    row()
        .key(key)
        .w_full()
        .h(look.px(HEADING))
        .items_center()
        .fill(look.side)
}

fn agents(state: &State, overview: &Overview, look: &Look) -> Vec<(El, Option<Status>)> {
    let row = |agent: &am_core::AgentOverview| {
        let status = status::skills(&agent.name, &agent.skills);
        let row = Row {
            key: &format!("agent-{}", agent.key.0),
            icon: state.logos.view(
                &agent.icon.0,
                agent.badge.as_ref().map(|b| b.0.as_str()),
                &agent.name,
                look,
            ),
            name: &agent.name,
            ink: look.ink,
            status: status.as_ref(),
            tip: None,
        };
        let row = row.to(Page::Agent(agent.key.clone()), state, look);
        (takes_skills(row, agent, state, look), status)
    };
    overview.agents.iter().map(row).collect()
}

/// Skills can be dropped on an agent to give them to it.
fn takes_skills(row: El, agent: &am_core::AgentOverview, state: &State, look: &Look) -> El {
    let (key, over) = (agent.key.clone(), agent.key.clone());
    let row = if state.skills.over.as_ref() == Some(&agent.key) {
        row.fill(look.tint).border(1.0, look.accent)
    } else {
        row
    };
    row.on_payload_hover(move |state: &mut State, hover: &PayloadHover, _: &mut Tx| {
        if !hover.over() {
            state.skills.over.take_if(|agent| *agent == over);
        } else {
            state.skills.over = Some(over.clone());
        }
    })
    .on_payload_drop_as(move |state: &mut State, dragged: &Dragged, _, _: &mut Tx| {
        state.share(&dragged.0, &key, true, false);
    })
}

fn no_agents(look: &Look) -> El {
    row()
        .key("no-agents")
        .h(look.px(ROW))
        .mb(GROUP_GAP)
        .px(9.0)
        .items_center()
        .child(
            text("None found on this computer")
                .key("label")
                .font(look.font(12.0, 400.0))
                .color(look.muted),
        )
}

fn projects(state: &State, overview: &Overview, look: &Look) -> Vec<(El, Option<Status>)> {
    let names = status::project_names(overview.projects.iter().map(|one| one.path.as_path()));
    let row = |(project, name): (&am_core::ProjectOverview, String)| {
        let status = status::skills(&name, &project.skills);
        let path = project.path.display().to_string();
        let row = Row {
            key: &format!("project-{}", path.replace('/', ":")),
            icon: glyph(&icons::FOLDER, look),
            name: &name,
            ink: look.ink,
            status: status.as_ref(),
            tip: Some(&path),
        };
        let row = row.to(Page::Project(project.path.clone()), state, look);
        (takes_project_skills(row, project, state, look), status)
    };
    overview.projects.iter().zip(names).map(row).collect()
}

/// Skills can be dropped on a project to add them to its agents.
fn takes_project_skills(
    row: El,
    project: &am_core::ProjectOverview,
    state: &State,
    look: &Look,
) -> El {
    let (target, over) = (project.path.clone(), project.path.clone());
    let row = if state.skills.over_project.as_ref() == Some(&project.path) {
        row.fill(look.tint).border(1.0, look.accent)
    } else {
        row
    };
    row.on_payload_hover(move |state: &mut State, hover: &PayloadHover, _: &mut Tx| {
        if !hover.over() {
            state.skills.over_project.take_if(|path| *path == over);
        } else {
            state.skills.over_project = Some(over.clone());
        }
    })
    .on_payload_drop_as(move |state: &mut State, dragged: &Dragged, _, _: &mut Tx| {
        state.drop_skills_on_project(&dragged.0, target.clone());
    })
}

fn add_projects(look: &Look) -> El {
    icon_button(
        "add-projects",
        "Add projects",
        &icons::PLUS,
        26.0,
        14.0,
        false,
        look,
    )
    .on_press(|_: &mut State, tx: &mut Tx| {
        let options = FileDialogOptions {
            title: "Add projects".into(),
            ..FileDialogOptions::default()
        };
        tx.open_folders(
            options,
            |state: &mut State, chosen, _: &mut Tx| match chosen {
                Ok(Some(folders)) => state.add_projects(folders),
                Ok(None) => {}
                Err(error) => state.outcome = Some(Outcome::failed(&error)),
            },
        );
    })
}

fn foot(state: &State, ready: Option<&Overview>, more: bool, look: &Look) -> El {
    let sync = ready.map_or_else(
        || Status::quiet("Sync"),
        |all| status::sync(&all.backup, Timestamp::now()),
    );
    let sync_row = Row {
        key: "sync",
        icon: icon(&icons::SYNC, look.px(16.0)).color(look.muted),
        name: &sync.text,
        ink: if state.page == Page::Sync {
            look.ink
        } else {
            sync.tone.color(look)
        },
        status: None,
        tip: sync.tip.as_deref(),
    }
    .to(Page::Sync, state, look)
    .w(0.0)
    .grow(1.0);
    let here = state.page == Page::Settings;
    let settings = icon_button("settings", "Settings", &icons::GEAR, ROW, 16.0, here, look)
        .on_press(|state: &mut State, _: &mut Tx| state.open_settings());
    row()
        .key("foot")
        .w_full()
        .pt(8.0)
        .gap(2.0)
        .items_center()
        .border_sides(
            [1.0, 0.0, 0.0, 0.0],
            if more { look.line } else { look.side },
        )
        .child(sync_row)
        .child(settings)
}
