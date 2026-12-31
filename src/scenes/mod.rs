//! Made-up states to look at and to test, so neither ever needs a real library.

mod screens;

use std::collections::BTreeSet;

use am_core::agents::{AgentKey, AgentSettings, Environment, resolve};
use am_core::backup::{Connection, Status as Backup};
use am_core::library::SkillName;
use am_core::sources::{Error as SourcesError, Listing};
use am_core::storage::Timestamp;
use am_core::{
    ActionId, AgentOverview, Did, Find, Finds, Has, Overview, Past, Place, ProjectOverview, Shelf,
    SkillOverview, SkillsOverview,
};
use rune::TextEdit;

use crate::add::{Load, Tab, Work};
use crate::outcome::{Outcome, UndoKind};
use crate::prompt::AgentTab;
use crate::scenes::screens::{
    agent_everyday, agent_problem, project_add, project_instructions, project_missing,
    project_skills, prompt_everyday, prompt_first_run, settings_scene, sync_conflicts,
    sync_connected, sync_setup,
};
use crate::settings::SettingsTab;
use crate::skills::Shown;
use crate::state::{Content, Page, State};

type Scene = (&'static str, fn(&mut State));

pub(crate) const ALL: &[Scene] = &[
    ("everyday", everyday),
    ("first-run", first_run),
    ("needs-you", needs_you),
    ("many-agents", many_agents),
    ("every-agent", every_agent),
    ("folded", |state| {
        needs_you(state);
        state.agents_folded = true;
        state.projects_folded = true;
    }),
    ("add-skills", |state| {
        everyday(state);
        state.page = Page::Add;
    }),
    ("add-discover", |state| {
        everyday(state);
        discover(state);
    }),
    ("add-narrowed", |state| {
        everyday(state);
        discover(state);
        let further =
            (0..5).filter_map(|at| listed(&format!("review-{at}"), "someone/skills", 9_000, ""));
        let further = Load::Ready(further.collect());
        state.show_search("review".into(), further);
    }),
    ("add-agents", |state| {
        many_agents(state);
        discover(state);
        state.adding.choosing_agents = true;
        state.adding.without = [AgentKey("warp".into())].into();
    }),
    ("add-search", |state| {
        everyday(state);
        state.page = Page::Add;
        let skills = (0..30).filter_map(|at| {
            let installs = 2_345_678 / (at * at * 40 + 1);
            listed(
                &format!("design-review-{at}"),
                "someone/skills",
                installs,
                "",
            )
        });
        state.show_search("design review".into(), Load::Ready(skills.collect()));
    }),
    ("add-offline", |state| {
        everyday(state);
        state.page = Page::Add;
        let error = "cannot reach https://www.skills.sh/: no internet connection";
        state.show_shelf(Shelf::Popular, Load::Failed(error.into()));
    }),
    ("add-looking", |state| {
        everyday(state);
        discover(state);
        state.show_search("review".into(), Load::Loading);
    }),
    ("add-links", |state| {
        everyday(state);
        state.page = Page::Add;
        state.adding.tab = Tab::Links;
    }),
    ("add-found", |state| {
        everyday(state);
        found(state, links());
    }),
    ("add-nothing", |state| {
        everyday(state);
        let problems = vec![(
            "anthropic/skils".into(),
            SourcesError::Git {
                command: "ls-remote".into(),
                message: "repository not found".into(),
            },
        )];
        found(
            state,
            Finds {
                problems,
                ..Finds::default()
            },
        );
    }),
    ("add-busy", |state| {
        everyday(state);
        found(state, links());
        state.adding.begin(Work::Add);
    }),
    ("add-computer", |state| {
        first_run(state);
        state.page = Page::Add;
        state.adding.tab = Tab::Computer;
        if let Content::Ready(overview) = &mut state.content {
            overview.importable = 6;
        }
    }),
    ("add-done", |state| {
        everyday(state);
        discover(state);
        state.outcome = Some(Outcome {
            text: "Added docx to 4 agents".into(),
            problems: vec![
                "/home/sam/.claude/skills/docx was already there and stays as it is".into(),
            ],
            undo: Some(UndoKind::Skill(ActionId(0))),
        });
    }),
    ("add-history", |state| {
        let mut overview = overview(42, agents(&FOUR), Vec::new(), synced(2));
        overview.history = Ok(history());
        state.show(overview);
        state.page = Page::Add;
        state.adding.tab = Tab::History;
    }),
    ("add-no-history", |state| {
        first_run(state);
        state.page = Page::Add;
        state.adding.tab = Tab::History;
    }),
    ("skills-selected", |state| {
        everyday(state);
        state.skills.picked = names(&["accessibility-audit", "api-design", "changelog"]);
    }),
    ("skills-details", |state| {
        everyday(state);
        state.skills.open = SkillName::new("api-design").ok();
    }),
    ("skills-search", |state| {
        everyday(state);
        state.skills.query = TextEdit::new("test");
        state.skills.shown = Shown::Unused;
    }),
    ("skills-no-match", |state| {
        everyday(state);
        state.skills.query = TextEdit::new("nothing like this");
    }),
    ("skills-updating", |state| {
        everyday(state);
        state.skills.updating = names(&["api-design"]);
        state.outcome = Some(Outcome {
            text: "Gave changelog to Codex".into(),
            problems: Vec::new(),
            undo: Some(UndoKind::Skill(ActionId(0))),
        });
    }),
    ("skills-crowded", |state| {
        many_agents(state);
        state.skills.picked = names(&["pdf", "api-design"]);
        state.skills.open = SkillName::new("api-design").ok();
    }),
    ("prompt-everyday", prompt_everyday),
    ("prompt-first-run", prompt_first_run),
    ("prompt-diff", |state| {
        prompt_everyday(state);
        state.inspect_prompt_agent(AgentKey("codex".into()), AgentTab::Changes);
    }),
    ("prompt-custom", |state| {
        prompt_everyday(state);
        state.prompt.open_block = Some("verification".into());
        state.inspect_prompt_agent(AgentKey("claude_code".into()), AgentTab::Custom);
    }),
    ("agent", agent_everyday),
    ("agent-problem", agent_problem),
    ("project-skills", project_skills),
    ("project-add", project_add),
    ("project-instructions", project_instructions),
    ("project-missing", project_missing),
    ("sync-setup", sync_setup),
    ("sync-connected", sync_connected),
    ("sync-conflicts", sync_conflicts),
    ("settings", |state| {
        settings_scene(state, SettingsTab::General);
    }),
    ("settings-agents", |state| {
        settings_scene(state, SettingsTab::Agents);
    }),
    ("settings-trash", |state| {
        settings_scene(state, SettingsTab::Trash);
    }),
    ("nothing-found", |state| {
        state.show(overview(0, Vec::new(), Vec::new(), Backup::default()));
    }),
    ("cannot-open", |state| {
        state.content = Content::Failed("/home/sam/.agent-manager is not a folder".into());
    }),
];

const FOUR: [(&str, &str); 4] = [
    ("claude_code", "Claude Code"),
    ("codex", "Codex"),
    ("cursor", "Cursor"),
    ("gemini_cli", "Gemini CLI"),
];

fn everyday(state: &mut State) {
    let mut agents = agents(&FOUR);
    agents[0].skills.importable = 3;
    state.updates = names(&["api-design", "incident-review"]);
    state.show(overview(
        42,
        agents,
        projects(&["api-server", "website"]),
        synced(2 * 60),
    ));
}

fn first_run(state: &mut State) {
    let mut agents = agents(&FOUR[..2]);
    agents[0].skills.importable = 14;
    agents[1].skills.importable = 9;
    state.show(overview(0, agents, Vec::new(), Backup::default()));
}

fn needs_you(state: &mut State) {
    let mut agents = agents(&FOUR);
    agents[1].skills.unreadable = vec!["/home/sam/.codex/skills".into()];
    agents[2].skills.outdated = 2;
    let backup = Backup {
        conflicts: SkillName::new("pdf").into_iter().collect(),
        ..synced(26 * 60)
    };
    let mut projects = projects(&["api-server", "a-website-with-a-very-long-name"]);
    projects[1].skills.outdated = 1;
    let mut overview = overview(42, agents, projects, backup);
    overview.prompts_to_review = Ok(1);
    state.show(overview);
}

fn many_agents(state: &mut State) {
    let mut agents = agents(&[
        FOUR[0],
        FOUR[1],
        FOUR[2],
        FOUR[3],
        ("windsurf", "Windsurf"),
        ("github_copilot", "GitHub Copilot"),
        ("opencode", "OpenCode"),
        ("amp", "Amp"),
        ("goose", "Goose"),
        ("kiro", "Kiro"),
        ("roo_code", "Roo Code"),
        ("qwen_code", "Qwen Code"),
        ("trae", "Trae"),
        ("warp", "Warp"),
        ("my_agent", "My Agent"),
        ("command_code", "Command Code"),
    ]);
    agents[2].skills.importable = 5;
    state.show(overview(
        212,
        agents,
        projects(&["api-server", "website", "mobile"]),
        synced(0),
    ));
}

/// Every agent the app knows, to check that each logo shows on both backgrounds.
fn every_agent(state: &mut State) {
    let nowhere = Environment {
        home: "/nonexistent".into(),
        ..Environment::default()
    };
    let known = resolve(&nowhere, &AgentSettings::default()).unwrap_or_default();
    let agents = known.into_iter().map(|agent| AgentOverview {
        key: agent.key,
        name: agent.name,
        icon: agent.icon,
        badge: agent.badge,
        shares_with: Vec::new(),
        skills: SkillsOverview::default(),
    });
    state.show(overview(7, agents.collect(), Vec::new(), synced(0)));
}

/// The first page of skills.sh, more or less, with one skill in the library and one on its way.
fn discover(state: &mut State) {
    state.page = Page::Add;
    let skills = [
        (
            "find-skills",
            "vercel-labs/skills",
            4_928_924,
            "Finds and installs skills for what you are doing",
        ),
        (
            "agent-browser",
            "vercel-labs/agent-browser",
            2_268_171,
            "Lets agents open pages, click, type and take screenshots in a real browser, for testing and research",
        ),
        (
            "pdf",
            "anthropics/skills",
            258_540,
            "Read, fill in, merge and split PDF files",
        ),
        (
            "frontend-design",
            "anthropics/skills",
            1_312_000,
            "Distinctive, production-quality interfaces that do not look like everyone else's",
        ),
        (
            "a-skill-with-a-name-that-is-far-too-long-for-its-card",
            "somebody-with-a-long-name/and-a-long-repository",
            912,
            "Short",
        ),
        (
            "code-review",
            "mattpocock/skills",
            1_800_000,
            "Reviews a change the way a careful colleague would",
        ),
        ("docx", "anthropics/skills", 246_002, ""),
        (
            "shadcn",
            "shadcn/ui",
            0,
            "Components, customisation and Tailwind",
        ),
    ];
    let skills: Vec<Find> = skills
        .into_iter()
        .filter_map(|(name, from, installs, about)| listed(name, from, installs, about))
        .collect();
    state.adding.ahead.wanted = skills.get(3).cloned().into_iter().collect();
    state.show_shelf(Shelf::Popular, Load::Ready(skills));
}

fn found(state: &mut State, finds: Finds) {
    state.page = Page::Add;
    state.adding.text =
        TextEdit::new("anthropics/skills\nhttps://github.com/vercel-labs/agent-skills");
    state.adding.tab = Tab::Links;
    state.adding.found(Tab::Links, finds);
}

fn links() -> Finds {
    let (one, two) = ("anthropics/skills", "vercel-labs/agent-skills");
    let long = "a-skill-with-a-name-that-is-far-too-long-for-its-row";
    let skills = [
        (
            "docx",
            "Create, read and edit Word documents, with tracked changes, comments and tables, \
             and turn other files into them",
            one,
        ),
        ("frontend-design", "Design guidance", one),
        ("pdf", "Fill in, merge and split PDF files", one),
        (long, "Something", one),
        ("react-best-practices", "Fast React and Next.js", two),
    ];
    let skills = skills
        .into_iter()
        .filter_map(|(name, about, from)| listed(name, from, 0, about));
    Finds {
        skills: skills.collect(),
        ..Finds::default()
    }
}

pub(crate) fn listed(name: &str, from: &str, installs: u64, about: &str) -> Option<Find> {
    let about = (!about.is_empty()).then(|| about.to_owned());
    Some(Find {
        name: SkillName::new(name).ok()?,
        about: about.clone(),
        from: from.into(),
        place: Place::Listed(Listing {
            source: from.into(),
            skill: name.into(),
            name: name.into(),
            installs,
            weekly: installs / 40,
            official: false,
            about,
        }),
    })
}

fn overview(
    skills: usize,
    agents: Vec<AgentOverview>,
    projects: Vec<ProjectOverview>,
    backup: Backup,
) -> Overview {
    let skills = library(skills, &agents);
    Overview {
        names: skills.iter().map(|skill| skill.name.folded()).collect(),
        skills,
        importable: 0,
        prompts_to_review: Ok(0),
        agents,
        projects,
        backup: Ok(backup),
        history: Ok(Vec::new()),
    }
}

const LIBRARY: [(&str, &str, &str); 12] = [
    (
        "accessibility-audit",
        "Finds what keeps people with a screen reader or only a keyboard from using a page, and says how to fix each problem",
        "vercel-labs/agent-skills",
    ),
    (
        "api-design",
        "Names, errors and versions for HTTP APIs that others will build on",
        "somebody-with-a-long-name/and-a-long-repository",
    ),
    (
        "changelog",
        "Turns commits into release notes that users understand",
        "",
    ),
    (
        "database-migrations",
        "Changes a live schema without downtime",
        "supabase/agent-skills",
    ),
    (
        "incident-review",
        "Writes up what happened, why, and what will change",
        "",
    ),
    (
        "load-testing",
        "Finds out how much traffic a service takes before it slows down",
        "grafana/skills",
    ),
    (
        "pdf",
        "Read, fill in, merge and split PDF files",
        "anthropics/skills",
    ),
    (
        "a-skill-with-a-name-that-is-far-too-long-for-the-room-there-is-in-a-row-of-the-list",
        "Short",
        "someone/skills",
    ),
    ("release", "", ""),
    (
        "test-driven-development",
        "A failing test first, then the code that makes it pass",
        "obra/superpowers",
    ),
    (
        "translations",
        "Keeps every language of an app complete and natural",
        "",
    ),
    (
        "writing-tests",
        "Tests that fail when the behaviour they are for breaks",
        "mattpocock/skills",
    ),
];

/// Skills as they are after a while: most agents have some, a few have none of them, and one
/// agent reads another's folder.
fn library(count: usize, agents: &[AgentOverview]) -> Vec<SkillOverview> {
    let more = (1..).map(|at| (format!("skill-{at}"), "Something useful", "someone/skills"));
    let known = LIBRARY
        .iter()
        .map(|(name, about, from)| ((*name).to_owned(), *about, *from));
    let mut skills: Vec<SkillOverview> = known
        .chain(more)
        .take(count)
        .enumerate()
        .filter_map(|(at, (name, about, from))| {
            let has = |(nth, agent): (usize, &AgentOverview)| {
                let given = at % 5 != 4 && (at + nth) % 3 != 1;
                let has = if at == 1 && nth == 3 {
                    Has::Through(vec![agents[0].key.clone()])
                } else {
                    Has::Own
                };
                (given || at == 1).then(|| (agent.key.clone(), has))
            };
            let from = (!from.is_empty()).then(|| from.to_owned());
            Some(SkillOverview {
                about: about.into(),
                page: from
                    .as_ref()
                    .map(|from| format!("https://github.com/{from}")),
                from,
                tags: Vec::new(),
                dir: format!("/home/sam/.agent-manager/library/skills/{name}").into(),
                files: (name != "release").then_some(3),
                added_at: Timestamp(Timestamp::now().0.saturating_sub(400_000_000)),
                updated_at: Timestamp(Timestamp::now().0.saturating_sub(90_000_000)),
                agents: agents.iter().enumerate().filter_map(has).collect(),
                name: SkillName::new(name).ok()?,
            })
        })
        .collect();
    skills.sort_by(|one, other| one.name.cmp(&other.name));
    for (skill, tag) in skills.iter_mut().zip(["work", "work", "writing"]) {
        skill.tags.push(tag.into());
    }
    skills
}

fn names(names: &[&str]) -> BTreeSet<SkillName> {
    let names = names.iter().filter_map(|name| SkillName::new(*name).ok());
    names.collect()
}

fn history() -> Vec<Past> {
    const DAY: u64 = 24 * 60;
    let four = || {
        FOUR.iter()
            .map(|(key, _)| AgentKey((*key).into()))
            .collect()
    };
    let one = || vec![AgentKey("claude_code".into())];
    let many: Vec<String> = (1..40).map(|at| format!("skill-{at}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let pair = ["docx", "pdf"];
    let three = ["code-review", "frontend-design", "design-review-1"];
    let past = |minutes: u64, did, skills: &[&str], agents, undoable| Past {
        id: ActionId(minutes),
        at: Timestamp(Timestamp::now().0.saturating_sub(minutes * 60_000)),
        did,
        skills: skills
            .iter()
            .filter_map(|name| SkillName::new(*name).ok())
            .collect(),
        agents,
        undoable,
    };
    vec![
        past(0, Did::Added, &pair, four(), 2),
        past(4, Did::Removed, &["old-notes"], Vec::new(), 1),
        past(50, Did::Added, &three, one(), 2),
        past(3 * 60, Did::PutBack, &["old-notes"], Vec::new(), 0),
        past(5 * 60, Did::Updated, &["pdf"], Vec::new(), 0),
        past(DAY, Did::Imported, &["code-review"], Vec::new(), 1),
        past(2 * DAY, Did::Imported, &many, Vec::new(), 39),
        past(9 * DAY, Did::Added, &["find-skills"], four(), 0),
        past(30 * DAY, Did::Removed, &pair, Vec::new(), 0),
        past(31 * DAY, Did::Given, &["pdf"], one(), 1),
        past(32 * DAY, Did::Taken, &["pdf"], one(), 1),
    ]
}

fn agents(known: &[(&str, &str)]) -> Vec<AgentOverview> {
    known
        .iter()
        .map(|(key, name)| AgentOverview {
            key: AgentKey((*key).into()),
            name: (*name).into(),
            icon: AgentKey((*key).into()),
            badge: None,
            shares_with: Vec::new(),
            skills: SkillsOverview::default(),
        })
        .collect()
}

fn projects(names: &[&str]) -> Vec<ProjectOverview> {
    names
        .iter()
        .map(|name| ProjectOverview {
            path: format!("/home/sam/code/{name}").into(),
            skills: SkillsOverview::default(),
        })
        .collect()
}

fn synced(minutes_ago: u64) -> Backup {
    Backup {
        connection: Connection::Connected("git@example.com:sam/skills.git".into()),
        last_sync: Some(Timestamp(
            Timestamp::now().0.saturating_sub(minutes_ago * 60_000),
        )),
        ..Backup::default()
    }
}
