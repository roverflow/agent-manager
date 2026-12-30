//! Remaining built-in agents in registration order.
//!
//! Path rationale preserved from documentation and upstream source checks:
//! - `pi`: asymmetric paths (`.pi/agent/skills` globally vs `.pi/skills` in projects);
//!   `.agents/skills` is discovery-only.
//! - `trae_cn`: global directory is `.trae-cn/skills`, while project skills live under
//!   `.trae/skills`.
//! - `rovo`: only personal skills are documented (`project_skills_dir` is `None` unless
//!   overridden); global prompt lives in `.rovodev/AGENTS.md`.
//! - `workbuddy` vs `workbuddy_overseas`: domestic edition uses `.workbuddy/skills` while
//!   overseas uses `.workbuddy-ai/skills`; `skills-marketplace/` is a vendor cache wiped on
//!   updates and is never a deploy target.
//! - `deepseek_harness`: deploys to `.dsh/skills`; `.agents/skills` is discovery-only.
//! - `gitlab_duo`: deploys to `.gitlab/duo/skills`, discovers `.agents/skills`, and targets
//!   `.agents/skills` in projects to avoid claiming a bare `skills` directory.
//! - `minimax_code`: deploys to `.minimax/skills` and discovers `.agents/skills`; excludes
//!   `.builtin-skills` (overwritten on start), `.mavis` (compatibility symlink), and other
//!   agents' private roots.
//! - `freebuff`: deploys to `.agents/skills`, detects via `.config/manicode`, and reads
//!   `~/.AGENTS.md` directly in home.

use crate::model::NoPrompt;

use super::{GlobalPromptSpec, RULE_FILE, SHARED_SKILLS, Spec};

pub(crate) const SPECS: &[Spec] = &[
    Spec::coding("droid", "Droid", ".factory/skills", &[".factory"])
        .prompt(GlobalPromptSpec::new(".factory", "AGENTS.md"))
        .project_chains(&[&[&["AGENTS.md"]]]),
    Spec::coding("trae", "TRAE IDE", ".trae/skills", &[".trae"])
        .no_prompt(NoPrompt::InSettings)
        .project_chains(&[&[&[".trae/rules/"]]]),
    Spec::coding(
        "firebender",
        "Firebender",
        ".firebender/skills",
        &[".firebender"],
    ),
    Spec::coding(
        "kimi",
        "Kimi Code CLI",
        ".kimi-code/skills",
        &[".kimi-code"],
    )
    .prompt(GlobalPromptSpec::new(".kimi-code", "AGENTS.md").env("KIMI_CODE_HOME"))
    .project_chains(&[&[&["AGENTS.md"]], &[&[".kimi-code/AGENTS.md"]]]),
    Spec::coding("replit", "Replit", ".config/agents/skills", &[".replit"]),
    Spec::coding("warp", "Warp", ".agents/skills", &[".warp"])
        .no_prompt(NoPrompt::InSettings)
        .project_chains(&[&[&["WARP.md"], &["AGENTS.md"]]]),
    Spec::coding("augment", "Augment", ".augment/skills", &[".augment"])
        .prompt(GlobalPromptSpec::new(".augment", RULE_FILE))
        .project_chains(&[&[&["AGENTS.md"], &["CLAUDE.md"]], &[&[".augment/rules/"]]]),
    Spec::coding("bob", "IBM Bob", ".bob/skills", &[".bob"])
        .prompt(GlobalPromptSpec::new(".bob", "AGENTS.md"))
        .project_chains(&[&[&["AGENTS.md"]], &[&[".bob/rules/"]]]),
    Spec::coding(
        "codebuddy",
        "CodeBuddy",
        ".codebuddy/skills",
        &[".codebuddy"],
    )
    .prompt(GlobalPromptSpec::new(".codebuddy", "CODEBUDDY.md"))
    .project_chains(&[&[&["CODEBUDDY.md"]], &[&[".codebuddy/rules/"]]]),
    Spec::coding(
        "command_code",
        "Command Code",
        ".commandcode/skills",
        &[".commandcode"],
    )
    .prompt(GlobalPromptSpec::new(".commandcode", "AGENTS.md"))
    .project_chains(&[&[&["AGENTS.md", ".commandcode/AGENTS.md"]]]),
    Spec::coding(
        "cortex",
        "Cortex Code",
        ".snowflake/cortex/skills",
        &[".snowflake/cortex"],
    )
    .prompt(
        GlobalPromptSpec::new(".snowflake/cortex", "AGENTS.md").also_reads(&[".claude/CLAUDE.md"]),
    )
    .project_chains(&[
        &[&["AGENTS.md", "CLAUDE.md", "CORTEX.md"]],
        &[&[".cursor/rules/"]],
        &[&[".claude/rules/"]],
    ]),
    Spec::coding("iflow", "iFlow CLI", ".iflow/skills", &[".iflow"])
        .prompt(GlobalPromptSpec::new(".iflow", "IFLOW.md"))
        .project_chains(&[&[&["IFLOW.md"]]]),
    Spec::coding("junie", "Junie", ".junie/skills", &[".junie"])
        .prompt(GlobalPromptSpec::new(".junie", "AGENTS.md"))
        .project_chains(&[&[
            &[".junie/AGENTS.md"],
            &["AGENTS.md", ".junie/playbook.md", ".junie/rules/"],
        ]]),
    Spec::coding("kode", "Kode", ".kode/skills", &[".kode"]),
    Spec::coding("mcpjam", "MCPJam", ".mcpjam/skills", &[".mcpjam"]),
    Spec::coding("mistral_vibe", "Mistral Vibe", ".vibe/skills", &[".vibe"])
        .prompt(GlobalPromptSpec::new(".vibe", "AGENTS.md").env("VIBE_HOME"))
        .project_chains(&[&[&["AGENTS.md"]]]),
    Spec::coding("mux", "Mux", ".mux/skills", &[".mux"])
        .prompt(GlobalPromptSpec::new(".mux", "AGENTS.md"))
        .project_chains(&[
            &[&["AGENTS.md"], &["AGENT.md"], &["CLAUDE.md"]],
            &[&["AGENTS.local.md"]],
        ]),
    Spec::coding("neovate", "Neovate", ".neovate/skills", &[".neovate"])
        .prompt(GlobalPromptSpec::new(".neovate", "AGENTS.md").also_reads(&[".claude/CLAUDE.md"]))
        .project_chains(&[&[&["AGENTS.md", "CLAUDE.md", "NEOVATE.md"]]]),
    Spec::coding("pi", "Pi", ".pi/agent/skills", &[".pi/agent"])
        .project_skills_dir(".pi/skills")
        .extra_scan_dirs(SHARED_SKILLS)
        .prompt(
            GlobalPromptSpec::new(".pi/agent", "AGENTS.md")
                .env("PI_CODING_AGENT_DIR")
                .override_file("AGENTS.override.md"),
        )
        .project_chains(&[&[&["AGENTS.override.md"], &["AGENTS.md"], &["CLAUDE.md"]]]),
    Spec::coding("pochi", "Pochi", ".pochi/skills", &[".pochi"])
        .prompt(GlobalPromptSpec::new(".pochi", "README.pochi.md"))
        .project_chains(&[&[&["README.pochi.md", "AGENTS.md"]]]),
    Spec::coding("qoder", "Qoder", ".qoder/skills", &[".qoder"])
        .prompt(GlobalPromptSpec::new(".qoder", "AGENTS.md"))
        .project_chains(&[
            &[&["AGENTS.md"]],
            &[&["AGENTS.local.md"]],
            &[&[".qoder/rules/"]],
        ]),
    Spec::coding("trae_cn", "TRAE CN", ".trae-cn/skills", &[".trae-cn"])
        .project_skills_dir(".trae/skills")
        .no_prompt(NoPrompt::InSettings)
        .project_chains(&[&[&[".trae/rules/"]]]),
    Spec::coding("zencoder", "Zencoder", ".zencoder/skills", &[".zencoder"]),
    Spec::coding("rovo", "Rovo CLI", ".rovo/skills", &[".rovo"])
        .no_project_skills()
        .prompt(GlobalPromptSpec::new(".rovodev", "AGENTS.md"))
        .project_chains(&[&[&["AGENTS.md"]], &[&["AGENTS.local.md"]]]),
    Spec::coding("zcode", "ZCode", ".zcode/skills", &[".zcode"]),
    Spec::coding(
        "codeartsdoer",
        "CodeArts Doer",
        ".codeartsdoer/skills",
        &[".codeartsdoer"],
    ),
    Spec::coding("adal", "AdaL", ".adal/skills", &[".adal"]),
    Spec::assistant("qclaw", "QClaw", ".qclaw/skills", &[".qclaw"]),
    Spec::assistant("easyclaw", "EasyClaw", ".easyclaw/skills", &[".easyclaw"]),
    Spec::assistant(
        "autoclaw",
        "AutoClaw",
        ".openclaw-autoclaw/skills",
        &[".openclaw-autoclaw"],
    ),
    Spec::assistant(
        "workbuddy",
        "WorkBuddy",
        ".workbuddy/skills",
        &[".workbuddy"],
    ),
    Spec::assistant(
        "workbuddy_overseas",
        "WorkBuddy AI",
        ".workbuddy-ai/skills",
        &[".workbuddy-ai"],
    ),
    Spec::coding(
        "deepseek_harness",
        "DeepSeek Harness",
        ".dsh/skills",
        &[".dsh"],
    )
    .extra_scan_dirs(SHARED_SKILLS)
    .prompt(GlobalPromptSpec::new(".dsh", "AGENTS.md").env("DSH_HOME"))
    .project_chains(&[
        &[&["AGENTS.md", "CLAUDE.md"]],
        &[&["AGENTS.local.md", "CLAUDE.local.md"]],
    ]),
    Spec::coding(
        "gitlab_duo",
        "GitLab Duo",
        ".gitlab/duo/skills",
        &[".gitlab/duo"],
    )
    .project_skills_dir(".agents/skills")
    .extra_scan_dirs(SHARED_SKILLS)
    .prompt(GlobalPromptSpec::new(".gitlab/duo", "AGENTS.md").env("GLAB_CONFIG_DIR"))
    .project_chains(&[&[&["AGENTS.md"]]]),
    Spec::coding(
        "minimax_code",
        "MiniMax Code",
        ".minimax/skills",
        &[".minimax"],
    )
    .extra_scan_dirs(SHARED_SKILLS),
    Spec::coding(
        "freebuff",
        "Freebuff",
        ".agents/skills",
        &[".config/manicode"],
    )
    .prompt(GlobalPromptSpec::new("", ".AGENTS.md"))
    .project_chains(&[&[&["AGENTS.md"], &["CLAUDE.md"]]]),
];
