//! Fixtures for the Global prompt, Project, Sync, and Settings screens.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use am_core::agents::{Agent, AgentKey, Category, CustomAgent, NoPrompt, Reading, Scope};
use am_core::backup::{Status as Backup, Version, VersionId};
use am_core::library::SkillName;
use am_core::prompts::{
    Addition, AgentLayers, Block, Disk, FileState, Layer, Mode, Part, ProjectFile, Prompt,
    Status as PromptStatus, render,
};
use am_core::storage::{Digest, Timestamp, TrashId, Trashed};
use am_core::{
    AgentDetail, AgentPromptSummary, AgentSkill, AgentSkillState, ProjectAgent,
    ProjectAgentPrompts, ProjectDetail, ProjectSkill, ProjectSkillState, PromptAgent,
    PromptOverview, Settings, SettingsOverview, SyncOverview, UnreadableFolder,
};

use crate::project::ProjectTab;
use crate::scenes::{everyday, first_run, needs_you, synced};
use crate::settings::SettingsTab;
use crate::state::{Content, Page, State};

pub(super) fn prompt_everyday(state: &mut State) {
    everyday(state);
    if let Content::Ready(overview) = &mut state.content {
        overview.prompts_to_review = Ok(1);
    }
    state.page = Page::Prompt;
    let base = "Prefer small, focused changes that match the surrounding codebase.\n\
                Ask before adding dependencies or running irreversible commands.\n\
                Explain what you changed and what you ran to verify it."
        .to_owned();
    let mut blocks = Prompt::default().blocks;
    blocks[0].enabled = true;
    blocks[1].enabled = true;
    let mut additions = BTreeMap::new();
    additions.insert(
        AgentKey("claude_code".into()),
        Addition {
            mode: Mode::Append,
            text: "Keep explanations terse unless a trade-off needs calling out.".into(),
        },
    );
    let prompt = Prompt {
        base,
        blocks,
        additions,
    };
    let claude_text = render(&prompt, &AgentKey("claude_code".into()));
    let codex_rendered = render(&prompt, &AgentKey("codex".into()));
    let codex_disk = codex_rendered.replace(
        "Explain what you changed and what you ran to verify it.",
        "Always include exact command output in your final summary.\nNever modify lockfiles unless asked.",
    );
    let cursor_old = "Prefer small, focused changes.\n".to_owned();
    let now = Timestamp::now();
    let agents = vec![
        PromptAgent {
            key: AgentKey("claude_code".into()),
            name: "Claude Code".into(),
            icon: AgentKey("claude_code".into()),
            badge: None,
            active: true,
            enabled: true,
            file: Ok(prompt_file_state(
                "/home/sam/.claude/CLAUDE.md",
                PromptStatus::Synced,
                Disk::Text {
                    digest: Digest::of(claude_text.as_bytes()),
                    text: claude_text,
                },
                Some(now),
                None,
                None,
            )),
        },
        PromptAgent {
            key: AgentKey("codex".into()),
            name: "Codex".into(),
            icon: AgentKey("codex".into()),
            badge: None,
            active: true,
            enabled: true,
            file: Ok(FileState {
                also_reads: vec![AgentKey("claude_code".into())],
                ..prompt_file_state(
                    "/home/sam/.codex/AGENTS.md",
                    PromptStatus::Drifted,
                    Disk::Text {
                        digest: Digest::of(codex_disk.as_bytes()),
                        text: codex_disk,
                    },
                    Some(now),
                    Some(Part::Base),
                    None,
                )
            }),
        },
        PromptAgent {
            key: AgentKey("cursor".into()),
            name: "Cursor".into(),
            icon: AgentKey("cursor".into()),
            badge: None,
            active: true,
            enabled: true,
            file: Ok(prompt_file_state(
                "/home/sam/.cursor/rules/global.mdc",
                PromptStatus::NotSynced,
                Disk::Text {
                    digest: Digest::of(cursor_old.as_bytes()),
                    text: cursor_old,
                },
                Some(now),
                None,
                Some(8_000),
            )),
        },
        PromptAgent {
            key: AgentKey("gemini_cli".into()),
            name: "Gemini CLI".into(),
            icon: AgentKey("gemini_cli".into()),
            badge: None,
            active: true,
            enabled: false,
            file: Ok(prompt_file_state(
                "/home/sam/.gemini/GEMINI.md",
                PromptStatus::NotSynced,
                Disk::Missing,
                None,
                None,
                None,
            )),
        },
        PromptAgent {
            key: AgentKey("warp".into()),
            name: "Warp".into(),
            icon: AgentKey("warp".into()),
            badge: None,
            active: true,
            enabled: false,
            file: Err(NoPrompt::InSettings),
        },
        PromptAgent {
            key: AgentKey("windsurf".into()),
            name: "Windsurf".into(),
            icon: AgentKey("windsurf".into()),
            badge: None,
            active: false,
            enabled: false,
            file: Ok(prompt_file_state(
                "/home/sam/.codeium/windsurf/memories/global_rules.md",
                PromptStatus::NotSynced,
                Disk::Missing,
                None,
                None,
                None,
            )),
        },
        PromptAgent {
            key: AgentKey("t3:antigravity".into()),
            name: "Antigravity".into(),
            icon: AgentKey("antigravity".into()),
            badge: Some(AgentKey("t3".into())),
            active: true,
            enabled: true,
            file: Ok(prompt_file_state(
                "/home/sam/.t3/userdata/providers/antigravity/ac0a3dfd/AGENTS.md",
                PromptStatus::Synced,
                Disk::Text {
                    digest: Digest::of(codex_rendered.as_bytes()),
                    text: codex_rendered,
                },
                Some(now),
                None,
                None,
            )),
        },
    ];
    state.prompt.apply_loaded(
        PromptOverview {
            prompt: Arc::new(prompt),
            agents,
            home: "/home/sam".into(),
        },
        true,
    );
}

pub(super) fn prompt_first_run(state: &mut State) {
    first_run(state);
    state.page = Page::Prompt;
    let prompt = Prompt {
        base: String::new(),
        blocks: Prompt::default()
            .blocks
            .into_iter()
            .map(|block| Block {
                enabled: false,
                ..block
            })
            .collect(),
        additions: BTreeMap::new(),
    };
    let claude_existing =
        "# My Claude rules\n\n- Use Rust 2024 idioms.\n- Run cargo test before finishing.\n"
            .to_owned();
    let codex_existing = "Keep diffs minimal and avoid unrelated formatting.\n".to_owned();
    let agents = vec![
        PromptAgent {
            key: AgentKey("claude_code".into()),
            name: "Claude Code".into(),
            icon: AgentKey("claude_code".into()),
            badge: None,
            active: true,
            enabled: false,
            file: Ok(prompt_file_state(
                "/home/sam/.claude/CLAUDE.md",
                PromptStatus::External,
                Disk::Text {
                    digest: Digest::of(claude_existing.as_bytes()),
                    text: claude_existing,
                },
                None,
                None,
                None,
            )),
        },
        PromptAgent {
            key: AgentKey("codex".into()),
            name: "Codex".into(),
            icon: AgentKey("codex".into()),
            badge: None,
            active: true,
            enabled: false,
            file: Ok(prompt_file_state(
                "/home/sam/.codex/AGENTS.md",
                PromptStatus::External,
                Disk::Text {
                    digest: Digest::of(codex_existing.as_bytes()),
                    text: codex_existing,
                },
                None,
                None,
                None,
            )),
        },
    ];
    state.prompt.apply_loaded(
        PromptOverview {
            prompt: Arc::new(prompt),
            agents,
            home: "/home/sam".into(),
        },
        true,
    );
}

fn prompt_file_state(
    path: &str,
    status: PromptStatus,
    disk: Disk,
    synced_at: Option<Timestamp>,
    changed_part: Option<Part>,
    char_limit: Option<usize>,
) -> FileState {
    FileState {
        path: path.into(),
        status,
        disk,
        synced_at,
        changed_part,
        char_limit,
        over_limit: false,
        overridden_by: None,
        same_file_as: Vec::new(),
        also_reads: Vec::new(),
    }
}

pub(super) fn sync_setup(state: &mut State) {
    first_run(state);
    state.page = Page::Sync;
    state.sync.apply_loaded(SyncOverview {
        status: Backup::default(),
        versions: Vec::new(),
        library_dir: "/home/sam/.agent-manager/library".into(),
        home: "/home/sam".into(),
    });
}

pub(super) fn sync_connected(state: &mut State) {
    everyday(state);
    state.page = Page::Sync;
    let now = Timestamp::now();
    let ago_min = |mins: u64| Timestamp(now.0.saturating_sub(mins * 60_000));
    state.sync.apply_loaded(SyncOverview {
        status: synced(2 * 60),
        versions: vec![
            Version {
                id: VersionId::new("a7f3c91d0e4b2a19"),
                message: "Save library".into(),
                at: ago_min(2 * 60),
            },
            Version {
                id: VersionId::new("84c2e10f9a3d7b51"),
                message: "Added api-design and writing-tests".into(),
                at: ago_min(18 * 60),
            },
            Version {
                id: VersionId::new("3b91f42c1d8a6e04"),
                message: "Updated global prompt blocks".into(),
                at: ago_min(3 * 24 * 60),
            },
            Version {
                id: VersionId::new("10e4a87b5c2f9d33"),
                message: "Initial backup".into(),
                at: ago_min(9 * 24 * 60),
            },
        ],
        library_dir: "/home/sam/.agent-manager/library".into(),
        home: "/home/sam".into(),
    });
}

pub(super) fn sync_conflicts(state: &mut State) {
    needs_you(state);
    state.page = Page::Sync;
    let now = Timestamp::now();
    let ago_min = |mins: u64| Timestamp(now.0.saturating_sub(mins * 60_000));
    let mut status = synced(26 * 60);
    status.uncommitted = true;
    status.ahead = 1;
    status.conflicts = ["pdf", "api-design"]
        .into_iter()
        .filter_map(|name| SkillName::new(name).ok())
        .collect();
    state.sync.apply_loaded(SyncOverview {
        status,
        versions: vec![
            Version {
                id: VersionId::new("e91d4a7c2b08f312"),
                message: "Merged remote library".into(),
                at: ago_min(26 * 60),
            },
            Version {
                id: VersionId::new("52a8b13e9c40d765"),
                message: "Save library".into(),
                at: ago_min(2 * 24 * 60),
            },
        ],
        library_dir: "/home/sam/.agent-manager/library".into(),
        home: "/home/sam".into(),
    });
}

pub(super) fn settings_scene(state: &mut State, tab: SettingsTab) {
    everyday(state);
    state.page = Page::Settings;
    state.settings.tab = tab;
    let now = Timestamp::now();
    let ago_min = |mins: u64| Timestamp(now.0.saturating_sub(mins * 60_000));
    let mut settings = Settings {
        projects: vec![
            "/home/sam/code/api-server".into(),
            "/home/sam/code/website".into(),
        ],
        ..Settings::default()
    };
    settings.agents.skills_dirs.insert(
        AgentKey("cursor".into()),
        "/home/sam/custom-cursor-skills".into(),
    );
    settings.agents.custom.push(CustomAgent {
        key: AgentKey("team_bot".into()),
        name: "Team Bot".into(),
        skills_dir: "/home/sam/.team-bot/skills".into(),
        project_skills_dir: Some(".teambot/skills".into()),
        icon: None,
    });
    let make_agent =
        |key: &str, name: &str, dir: &str, installed: bool, enabled: bool, custom: bool| Agent {
            key: AgentKey(key.into()),
            name: name.into(),
            category: Category::Coding,
            installed,
            enabled,
            custom,
            icon: AgentKey(key.into()),
            badge: None,
            skills_dir: dir.into(),
            project_skills_dir: None,
            also_reads: Vec::new(),
            nested: false,
            prompt: Err(NoPrompt::Undocumented),
        };
    let agents = vec![
        make_agent(
            "claude_code",
            "Claude Code",
            "/home/sam/.claude/skills",
            true,
            true,
            false,
        ),
        make_agent(
            "codex",
            "Codex",
            "/home/sam/.codex/skills",
            true,
            true,
            false,
        ),
        make_agent(
            "cursor",
            "Cursor",
            "/home/sam/custom-cursor-skills",
            true,
            true,
            false,
        ),
        make_agent(
            "gemini_cli",
            "Gemini CLI",
            "/home/sam/.gemini/skills",
            true,
            false,
            false,
        ),
        make_agent(
            "team_bot",
            "Team Bot",
            "/home/sam/.team-bot/skills",
            true,
            true,
            true,
        ),
        make_agent(
            "windsurf",
            "Windsurf",
            "/home/sam/.codeium/windsurf/skills",
            false,
            true,
            false,
        ),
        make_agent(
            "goose",
            "Goose",
            "/home/sam/.config/goose/skills",
            false,
            true,
            false,
        ),
        Agent {
            key: AgentKey("t3:antigravity".into()),
            name: "Antigravity".into(),
            category: Category::Coding,
            installed: true,
            enabled: true,
            custom: false,
            icon: AgentKey("antigravity".into()),
            badge: Some(AgentKey("t3".into())),
            skills_dir: "/home/sam/.t3/userdata/providers/antigravity/ac0a3dfd/config/skills"
                .into(),
            project_skills_dir: Some(".agents/skills".into()),
            also_reads: Vec::new(),
            nested: false,
            prompt: Err(NoPrompt::Undocumented),
        },
    ];
    let trash = vec![
        Trashed {
            id: TrashId::new("trash-1"),
            origin: "/home/sam/.agent-manager/library/skills/old-notes".into(),
            at: ago_min(45),
        },
        Trashed {
            id: TrashId::new("trash-2"),
            origin: "/home/sam/.claude/skills/scratch-tool".into(),
            at: ago_min(2 * 24 * 60),
        },
        Trashed {
            id: TrashId::new("trash-3"),
            origin: "/home/sam/.agent-manager/library/skills/draft-review".into(),
            at: ago_min(8 * 24 * 60),
        },
    ];
    state.settings.apply_loaded(SettingsOverview {
        settings,
        agents,
        trash,
        library_dir: "/home/sam/.agent-manager/library".into(),
        home: "/home/sam".into(),
    });
}

pub(super) fn project_skills(state: &mut State) {
    everyday(state);
    let path = PathBuf::from("/home/sam/code/api-server");
    state.page = Page::Project(path.clone());
    state.project.tab = ProjectTab::Skills;
    state
        .project
        .apply_loaded(sample_project_detail(path, true));
}

pub(super) fn project_add(state: &mut State) {
    project_skills(state);
    state.open_project_add_panel();
}

pub(super) fn project_instructions(state: &mut State) {
    project_skills(state);
    state.project.tab = ProjectTab::Instructions;
}

pub(super) fn project_missing(state: &mut State) {
    everyday(state);
    let path = PathBuf::from("/home/sam/code/api-server");
    state.page = Page::Project(path.clone());
    state
        .project
        .apply_loaded(sample_project_detail(path, false));
}

fn sample_project_detail(path: PathBuf, exists: bool) -> ProjectDetail {
    let claude = AgentKey("claude_code".into());
    let codex = AgentKey("codex".into());
    let cursor = AgentKey("cursor".into());
    let gemini = AgentKey("gemini_cli".into());

    let agents = vec![
        ProjectAgent {
            key: claude.clone(),
            name: "Claude Code".into(),
            icon: claude.clone(),
            badge: None,
            skills_dir: Some(".claude/skills".into()),
        },
        ProjectAgent {
            key: codex.clone(),
            name: "Codex".into(),
            icon: codex.clone(),
            badge: None,
            skills_dir: Some(".codex/skills".into()),
        },
        ProjectAgent {
            key: cursor.clone(),
            name: "Cursor".into(),
            icon: cursor.clone(),
            badge: None,
            skills_dir: Some(".cursor/skills".into()),
        },
        ProjectAgent {
            key: gemini.clone(),
            name: "Gemini CLI".into(),
            icon: gemini.clone(),
            badge: None,
            skills_dir: Some(".gemini/skills".into()),
        },
    ];

    if !exists {
        return ProjectDetail {
            path,
            home: "/home/sam".into(),
            exists: false,
            agents,
            skills: Vec::new(),
            unreadable: Vec::new(),
            prompts: Vec::new(),
        };
    }

    let skill_path = |dir: &str, name: &str| path.join(dir).join(name);
    let skills = vec![
        ProjectSkill {
            name: "api-design".into(),
            library: SkillName::new("api-design").ok(),
            about: "Names, errors and versions for HTTP APIs that others will build on".into(),
            from: Some("vercel-labs/agent-skills".into()),
            tags: vec!["work".into()],
            states: BTreeMap::from([
                (
                    claude.clone(),
                    ProjectSkillState::Linked {
                        path: skill_path(".claude/skills", "api-design"),
                    },
                ),
                (
                    codex.clone(),
                    ProjectSkillState::Copied {
                        path: skill_path(".codex/skills", "api-design"),
                        edited: false,
                        outdated: true,
                    },
                ),
            ]),
        },
        ProjectSkill {
            name: "database-migrations".into(),
            library: SkillName::new("database-migrations").ok(),
            about: "Changes a live schema without downtime".into(),
            from: Some("supabase/agent-skills".into()),
            tags: Vec::new(),
            states: BTreeMap::from([(
                claude.clone(),
                ProjectSkillState::Copied {
                    path: skill_path(".claude/skills", "database-migrations"),
                    edited: true,
                    outdated: false,
                },
            )]),
        },
        ProjectSkill {
            name: "deploy-checks".into(),
            library: None,
            about: "Verifies staging migrations, health endpoints and canary rollback steps".into(),
            from: None,
            tags: Vec::new(),
            states: BTreeMap::from([(
                claude.clone(),
                ProjectSkillState::Local {
                    path: skill_path(".claude/skills", "deploy-checks"),
                },
            )]),
        },
        ProjectSkill {
            name: "writing-tests".into(),
            library: SkillName::new("writing-tests").ok(),
            about: "Tests that fail when the behaviour they are for breaks".into(),
            from: Some("mattpocock/skills".into()),
            tags: Vec::new(),
            states: BTreeMap::from([
                (
                    claude.clone(),
                    ProjectSkillState::Linked {
                        path: skill_path(".claude/skills", "writing-tests"),
                    },
                ),
                (
                    codex.clone(),
                    ProjectSkillState::Linked {
                        path: skill_path(".codex/skills", "writing-tests"),
                    },
                ),
                (
                    cursor.clone(),
                    ProjectSkillState::Linked {
                        path: skill_path(".cursor/skills", "writing-tests"),
                    },
                ),
            ]),
        },
    ];

    let text_disk = |body: &str| Disk::Text {
        digest: Digest::of(body.as_bytes()),
        text: body.to_owned(),
    };
    let global_claude = "Prefer small, focused changes.\nRun tests before handing work back.\n";
    let claude_md = "# API Server\n\n- Keep handlers thin; business logic lives in `src/domain/`.\n- Run `cargo test --workspace` before finishing any endpoint change.\n- Never commit `.env` or local database dumps.\n";
    let testing_rule = "---\npaths: tests/**\n---\nUse real temporary SQLite databases rather than mocking storage.\n";
    let agents_md = "# Shared repository instructions\n\nFollow the Rust workspace conventions in `CONTRIBUTING.md`.\n";

    let prompts = vec![
        ProjectAgentPrompts {
            key: claude.clone(),
            name: "Claude Code".into(),
            icon: claude,
            badge: None,
            layers: AgentLayers {
                agent: AgentKey("claude_code".into()),
                global: Some(Layer {
                    path: "/home/sam/.claude/CLAUDE.md".into(),
                    disk: text_disk(global_claude),
                }),
                files: vec![
                    ProjectFile {
                        relative_path: "CLAUDE.md".into(),
                        scope: Scope::Project,
                        reading: Reading::Read,
                        conditional: false,
                        layer: Layer {
                            path: path.join("CLAUDE.md"),
                            disk: text_disk(claude_md),
                        },
                    },
                    ProjectFile {
                        relative_path: "AGENTS.md".into(),
                        scope: Scope::Project,
                        reading: Reading::Shadowed,
                        conditional: false,
                        layer: Layer {
                            path: path.join("AGENTS.md"),
                            disk: text_disk(agents_md),
                        },
                    },
                    ProjectFile {
                        relative_path: ".claude/rules/testing.md".into(),
                        scope: Scope::Project,
                        reading: Reading::Read,
                        conditional: true,
                        layer: Layer {
                            path: path.join(".claude/rules/testing.md"),
                            disk: text_disk(testing_rule),
                        },
                    },
                    ProjectFile {
                        relative_path: "CLAUDE.local.md".into(),
                        scope: Scope::Local,
                        reading: Reading::Missing,
                        conditional: false,
                        layer: Layer {
                            path: path.join("CLAUDE.local.md"),
                            disk: Disk::Missing,
                        },
                    },
                ],
            },
        },
        ProjectAgentPrompts {
            key: codex.clone(),
            name: "Codex".into(),
            icon: codex,
            badge: None,
            layers: AgentLayers {
                agent: AgentKey("codex".into()),
                global: Some(Layer {
                    path: "/home/sam/.codex/AGENTS.md".into(),
                    disk: text_disk(global_claude),
                }),
                files: vec![
                    ProjectFile {
                        relative_path: "AGENTS.md".into(),
                        scope: Scope::Project,
                        reading: Reading::Read,
                        conditional: false,
                        layer: Layer {
                            path: path.join("AGENTS.md"),
                            disk: text_disk(agents_md),
                        },
                    },
                    ProjectFile {
                        relative_path: "AGENTS.override.md".into(),
                        scope: Scope::Local,
                        reading: Reading::Missing,
                        conditional: false,
                        layer: Layer {
                            path: path.join("AGENTS.override.md"),
                            disk: Disk::Missing,
                        },
                    },
                ],
            },
        },
    ];

    ProjectDetail {
        path,
        home: "/home/sam".into(),
        exists: true,
        agents,
        skills,
        unreadable: Vec::new(),
        prompts,
    }
}

pub(super) fn agent_everyday(state: &mut State) {
    everyday(state);
    let claude = AgentKey("claude_code".into());
    let codex = AgentKey("codex".into());
    state.page = Page::Agent(codex.clone());
    let now = Timestamp::now();
    let codex_md = "Prefer small, focused changes.\n".to_owned();
    state.agent.apply_loaded(AgentDetail {
        key: codex.clone(),
        name: "Codex".into(),
        icon: codex.clone(),
        badge: None,
        home: "/home/sam".into(),
        skills_dir: "/home/sam/.codex/skills".into(),
        project_skills_dir: Some(".codex/skills".into()),
        also_reads: vec!["/home/sam/.agents/skills".into()],
        skills: vec![
            AgentSkill {
                name: "api-design".into(),
                library: SkillName::new("api-design").ok(),
                about: "Names, errors and versions for HTTP APIs that others will build on".into(),
                from: Some("vercel-labs/agent-skills".into()),
                path: "/home/sam/.codex/skills/api-design".into(),
                state: AgentSkillState::Linked,
            },
            AgentSkill {
                name: "database-migrations".into(),
                library: SkillName::new("database-migrations").ok(),
                about: "Changes a live schema without downtime".into(),
                from: Some("supabase/agent-skills".into()),
                path: "/home/sam/.codex/skills/database-migrations".into(),
                state: AgentSkillState::Copied {
                    edited: false,
                    outdated: true,
                },
            },
            AgentSkill {
                name: "hand-written-review".into(),
                library: None,
                about: "Checks error handling and SQL indexes before merging".into(),
                from: None,
                path: "/home/sam/.codex/skills/hand-written-review".into(),
                state: AgentSkillState::Unmanaged {
                    importable: true,
                    nested: false,
                },
            },
            AgentSkill {
                name: "local-notes".into(),
                library: None,
                about: "Quick team release checklist".into(),
                from: None,
                path: "/home/sam/.codex/skills/local-notes".into(),
                state: AgentSkillState::Unmanaged {
                    importable: true,
                    nested: false,
                },
            },
            AgentSkill {
                name: "writing-tests".into(),
                library: SkillName::new("writing-tests").ok(),
                about: "Tests that fail when the behaviour they are for breaks".into(),
                from: Some("mattpocock/skills".into()),
                path: "/home/sam/.agents/skills/writing-tests".into(),
                state: AgentSkillState::Shared {
                    owners: vec![claude],
                },
            },
        ],
        unreadable: Vec::new(),
        prompt: AgentPromptSummary {
            enabled: true,
            file: Ok(prompt_file_state(
                "/home/sam/.codex/AGENTS.md",
                PromptStatus::Synced,
                Disk::Text {
                    digest: Digest::of(codex_md.as_bytes()),
                    text: codex_md,
                },
                Some(now),
                None,
                None,
            )),
        },
    });
}

pub(super) fn agent_problem(state: &mut State) {
    needs_you(state);
    let codex = AgentKey("codex".into());
    state.page = Page::Agent(codex.clone());
    let now = Timestamp::now();
    let drifted = "Edited outside Agent Manager.\n".to_owned();
    state.agent.apply_loaded(AgentDetail {
        key: codex.clone(),
        name: "Codex".into(),
        icon: codex.clone(),
        badge: None,
        home: "/home/sam".into(),
        skills_dir: "/home/sam/.codex/skills".into(),
        project_skills_dir: Some(".codex/skills".into()),
        also_reads: vec!["/home/sam/.agents/skills".into()],
        skills: vec![AgentSkill {
            name: "pdf".into(),
            library: SkillName::new("pdf").ok(),
            about: "Read, fill in, merge and split PDF files".into(),
            from: Some("anthropics/skills".into()),
            path: "/home/sam/.codex/skills/pdf".into(),
            state: AgentSkillState::Copied {
                edited: true,
                outdated: false,
            },
        }],
        unreadable: vec![UnreadableFolder {
            dir: "/home/sam/.codex/skills".into(),
            agents: vec![codex],
            error: "Permission denied (os error 13)".into(),
        }],
        prompt: AgentPromptSummary {
            enabled: true,
            file: Ok(prompt_file_state(
                "/home/sam/.codex/AGENTS.md",
                PromptStatus::Drifted,
                Disk::Text {
                    digest: Digest::of(drifted.as_bytes()),
                    text: drifted,
                },
                Some(now),
                Some(Part::Base),
                None,
            )),
        },
    });
}
