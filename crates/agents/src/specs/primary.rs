//! Priority-ranked built-in agents.
//!
//! Path rationale preserved from documentation and upstream source checks:
//! - `codex`: deploys to `.codex/skills`; `.agents/skills` is discovery-only.
//! - `opencode`: global skills live under `.config/opencode/skills`, project skills under
//!   `.opencode/skills`; `.agents/skills` is discovery-only.
//! - `github_copilot`: reads `.agents/skills` in addition to `.copilot/skills` (discovery-only).
//! - `grok`: global prompt is documented as a folder and file list rather than one path.
//! - `antigravity`: user skills live in `.gemini/config/skills` (plus discovery of
//!   `.gemini/antigravity-cli/skills`), workspace skills in `.agents/skills`, and global rules
//!   in `.gemini/AGENTS.md` (with `.gemini/GEMINI.md` also read); detects either
//!   `.gemini/antigravity` (App/IDE) or `.gemini/antigravity-cli` (CLI-only install).
//! - `omp_agent`: asymmetric native paths — `.omp/agent/skills` globally vs `.omp/skills`
//!   in projects.
//! - `hermes`: scans nested category folders recursively (`nested: true`).

use crate::model::NoPrompt;

use super::{GlobalPromptSpec, RULE_FILE, SHARED_SKILLS, Spec};

pub(crate) const SPECS: &[Spec] = &[
    Spec::coding("claude_code", "Claude Code", ".claude/skills", &[".claude"])
        .prompt(GlobalPromptSpec::new(".claude", "CLAUDE.md").env("CLAUDE_CONFIG_DIR"))
        .project_chains(&[
            &[
                &["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"],
                &["AGENTS.md"],
            ],
            &[&[".claude/rules/"]],
        ]),
    Spec::coding("codex", "Codex", ".codex/skills", &[".codex"])
        .extra_scan_dirs(SHARED_SKILLS)
        .prompt(
            GlobalPromptSpec::new(".codex", "AGENTS.md")
                .env("CODEX_HOME")
                .override_file("AGENTS.override.md"),
        )
        .project_chains(&[&[&["AGENTS.override.md"], &["AGENTS.md"]]]),
    Spec::coding("cursor", "Grok Build", ".cursor/skills", &[".cursor"])
        .no_prompt(NoPrompt::InSettings)
        .project_chains(&[
            &[&["AGENTS.md"]],
            &[&[".cursor/rules/"]],
            &[&[".cursorrules"]],
        ]),
    Spec::coding(
        "github_copilot",
        "GitHub Copilot",
        ".copilot/skills",
        &[".copilot"],
    )
    .extra_scan_dirs(SHARED_SKILLS)
    .prompt(GlobalPromptSpec::new(".copilot", "copilot-instructions.md").env("COPILOT_HOME"))
    .project_chains(&[&[&[
        ".github/copilot-instructions.md",
        "AGENTS.md",
        "CLAUDE.md",
        "GEMINI.md",
        ".github/instructions/",
    ]]]),
    Spec::coding("gemini_cli", "Gemini CLI", ".gemini/skills", &[".gemini"])
        .prompt(GlobalPromptSpec::new(".gemini", "GEMINI.md"))
        .project_chains(&[&[&["GEMINI.md"]]]),
    Spec::coding(
        "opencode",
        "OpenCode",
        ".config/opencode/skills",
        &[".config/opencode"],
    )
    .project_skills_dir(".opencode/skills")
    .extra_scan_dirs(SHARED_SKILLS)
    .prompt(GlobalPromptSpec::new(".config/opencode", "AGENTS.md"))
    .project_chains(&[&[&["AGENTS.md"], &["CLAUDE.md"]]]),
    Spec::assistant("openclaw", "OpenClaw", ".openclaw/skills", &[".openclaw"])
        .no_prompt(NoPrompt::Persona),
    Spec::assistant("hermes", "Hermes Agent", ".hermes/skills", &[".hermes"])
        .nested()
        .no_prompt(NoPrompt::Persona),
    Spec::coding(
        "openhands",
        "OpenHands",
        ".openhands/skills",
        &[".openhands"],
    )
    .project_chains(&[&[&["AGENTS.md"]]]),
    Spec::coding("cline", "Cline", ".agents/skills", &[".cline"])
        .prompt(GlobalPromptSpec::new(".cline", RULE_FILE))
        .project_chains(&[
            &[&["AGENTS.md"]],
            &[&[".clinerules/"]],
            &[&[".cline/rules/"]],
        ]),
    Spec::coding("goose", "Goose", ".config/goose/skills", &[".config/goose"])
        .prompt(GlobalPromptSpec::new(".config/goose", ".goosehints"))
        .project_chains(&[&[&["AGENTS.md", ".goosehints"]]]),
    Spec::coding(
        "windsurf",
        "Windsurf",
        ".codeium/windsurf/skills",
        &[".codeium/windsurf"],
    )
    .prompt(GlobalPromptSpec::new(".codeium/windsurf", "memories/global_rules.md").char_limit(6000))
    .project_chains(&[
        &[&["AGENTS.md"]],
        &[&[".windsurf/rules/"]],
        &[&[".windsurfrules"]],
    ]),
    Spec::coding("continue", "Continue", ".continue/skills", &[".continue"])
        .prompt(GlobalPromptSpec::new(".continue", RULE_FILE))
        .project_chains(&[&[&[".continue/rules/"]]]),
    Spec::coding("grok", "Grok Build CLI", ".grok/skills", &[".grok"])
        .prompt(GlobalPromptSpec::new(".grok", "AGENTS.md").env("GROK_HOME"))
        .project_chains(&[
            &[&["AGENTS.md", "CLAUDE.md", "CLAUDE.local.md"]],
            &[&[".grok/rules/"]],
        ]),
    Spec::coding(
        "antigravity",
        "Antigravity",
        ".gemini/config/skills",
        &[".gemini/antigravity", ".gemini/antigravity-cli"],
    )
    .project_skills_dir(".agents/skills")
    .extra_scan_dirs(&[".gemini/antigravity-cli/skills"])
    .prompt(
        GlobalPromptSpec::new(".gemini", "AGENTS.md")
            .env("GEMINI_HOME")
            .also_reads(&[".gemini/GEMINI.md"]),
    )
    .project_chains(&[&[&["AGENTS.md", "GEMINI.md"]], &[&[".agents/rules/"]]]),
    Spec::coding("qwen_code", "Qwen Code", ".qwen/skills", &[".qwen"])
        .prompt(GlobalPromptSpec::new(".qwen", "QWEN.md"))
        .project_chains(&[&[&["QWEN.md", "AGENTS.md"]]]),
    Spec::coding("crush", "Crush", ".config/crush/skills", &[".config/crush"])
        .prompt(GlobalPromptSpec::new(".config/crush", "CRUSH.md"))
        .project_chains(&[&[&[
            "AGENTS.md",
            "CRUSH.md",
            "CRUSH.local.md",
            "CLAUDE.md",
            "GEMINI.md",
        ]]]),
    Spec::coding("kilo_code", "Kilo Code", ".kilocode/skills", &[".kilocode"])
        .prompt(GlobalPromptSpec::new(".config/kilo", "AGENTS.md"))
        .project_chains(&[&[&["AGENTS.md"], &["CLAUDE.md"]], &[&[".kilocode/rules/"]]]),
    Spec::coding("roo_code", "Roo Code", ".roo/skills", &[".roo"])
        .prompt(GlobalPromptSpec::new(".roo", RULE_FILE))
        .project_chains(&[&[&["AGENTS.md"]], &[&[".roo/rules/"], &[".roorules"]]]),
    Spec::coding(
        "deepagents",
        "Deep Agents",
        ".deepagents/agent/skills",
        &[".deepagents"],
    )
    .prompt(GlobalPromptSpec::new(".deepagents/agent", "AGENTS.md"))
    .project_chains(&[&[&["AGENTS.md"]], &[&[".deepagents/AGENTS.md"]]]),
    Spec::coding("amp", "Amp", ".config/agents/skills", &[".config/agents"])
        .prompt(GlobalPromptSpec::new(".config/amp", "AGENTS.md"))
        .project_chains(&[&[&["AGENTS.md"], &["AGENT.md"], &["CLAUDE.md"]]]),
    Spec::coding("kiro", "Kiro CLI", ".kiro/skills", &[".kiro"])
        .prompt(GlobalPromptSpec::new(".kiro", "steering/AGENTS.md").env("KIRO_HOME"))
        .project_chains(&[&[&["AGENTS.md"]], &[&[".kiro/steering/"]]]),
    Spec::coding(
        "omp_agent",
        "OMP Agent",
        ".omp/agent/skills",
        &[".omp/agent"],
    )
    .project_skills_dir(".omp/skills")
    .prompt(GlobalPromptSpec::new(".omp/agent", "AGENTS.md"))
    .project_chains(&[&[&["AGENTS.md"]], &[&[".omp/AGENTS.md"]]]),
];
