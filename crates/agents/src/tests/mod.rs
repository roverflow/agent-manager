mod completeness;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use tempfile::{TempDir, tempdir};

use crate::model::{
    Agent, AgentKey, AgentSettings, CustomAgent, Environment, Error, NoPrompt, Reading, Scope,
};
use crate::project::project_prompts;
use crate::resolve::resolve;

pub(super) fn env(home: &TempDir) -> Environment {
    Environment {
        home: home.path().to_path_buf(),
        config_dir: None,
        vars: BTreeMap::new(),
    }
}

fn agent<'a>(agents: &'a [Agent], key: &str) -> &'a Agent {
    agents
        .iter()
        .find(|agent| agent.key.0 == key)
        .unwrap_or_else(|| panic!("missing agent {key}"))
}

fn write_project(files: &[&str]) -> TempDir {
    let dir = tempdir().unwrap();
    for file in files {
        let path = dir.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "text").unwrap();
    }
    dir
}

fn listed(key: &str, files: &[&str]) -> Vec<(String, Scope, Reading)> {
    let dir = write_project(files);
    project_prompts(&AgentKey(key.to_owned()), dir.path())
        .into_iter()
        .map(|prompt| (prompt.path, prompt.scope, prompt.reading))
        .collect()
}

#[test]
fn settings_validation_rejects_bad_keys_relative_skills_and_escaping_project_dirs() {
    let home = tempdir().unwrap();
    let e = env(&home);
    let abs = home.path().join("custom/skills");

    for bad_key in ["", "   ", "claude_code", "omp_agent", "freebuff"] {
        let settings = AgentSettings {
            custom: vec![CustomAgent {
                key: AgentKey(bad_key.to_owned()),
                name: "Bad".to_owned(),
                skills_dir: abs.clone(),
                project_skills_dir: None,
                icon: None,
            }],
            ..Default::default()
        };
        assert_eq!(
            resolve(&e, &settings),
            Err(Error::BadKey(AgentKey(bad_key.to_owned()))),
            "{bad_key:?}"
        );
    }

    let dup_custom = AgentSettings {
        custom: vec![
            CustomAgent {
                key: AgentKey("mine".to_owned()),
                name: "One".to_owned(),
                skills_dir: abs.clone(),
                project_skills_dir: None,
                icon: None,
            },
            CustomAgent {
                key: AgentKey("mine".to_owned()),
                name: "Two".to_owned(),
                skills_dir: abs.clone(),
                project_skills_dir: None,
                icon: None,
            },
        ],
        ..Default::default()
    };
    assert_eq!(
        resolve(&e, &dup_custom),
        Err(Error::BadKey(AgentKey("mine".to_owned())))
    );

    let rel_override = AgentSettings {
        skills_dirs: BTreeMap::from([(AgentKey("codex".to_owned()), PathBuf::from(".codex"))]),
        ..Default::default()
    };
    assert_eq!(
        resolve(&e, &rel_override),
        Err(Error::NotAbsolute(PathBuf::from(".codex")))
    );

    let rel_custom = AgentSettings {
        custom: vec![CustomAgent {
            key: AgentKey("mine".to_owned()),
            name: "Mine".to_owned(),
            skills_dir: PathBuf::from("relative/skills"),
            project_skills_dir: None,
            icon: None,
        }],
        ..Default::default()
    };
    assert_eq!(
        resolve(&e, &rel_custom),
        Err(Error::NotAbsolute(PathBuf::from("relative/skills")))
    );

    for bad_proj in [
        "",
        "   ",
        ".",
        "./",
        "..",
        "../skills",
        "a/../b",
        r"a\..\b",
        "/etc/skills",
        r"\etc\skills",
        "C:/skills",
        r"C:\skills",
    ] {
        let override_settings = AgentSettings {
            project_skills_dirs: BTreeMap::from([(
                AgentKey("claude_code".to_owned()),
                bad_proj.to_owned(),
            )]),
            ..Default::default()
        };
        assert_eq!(
            resolve(&e, &override_settings),
            Err(Error::NotInProject(bad_proj.to_owned())),
            "override {bad_proj:?}"
        );

        let custom_settings = AgentSettings {
            custom: vec![CustomAgent {
                key: AgentKey("mine".to_owned()),
                name: "Mine".to_owned(),
                skills_dir: abs.clone(),
                project_skills_dir: Some(bad_proj.to_owned()),
                icon: None,
            }],
            ..Default::default()
        };
        assert_eq!(
            resolve(&e, &custom_settings),
            Err(Error::NotInProject(bad_proj.to_owned())),
            "custom {bad_proj:?}"
        );
    }
}

#[test]
fn unknown_keys_in_settings_are_ignored() {
    let home = tempdir().unwrap();
    let settings = AgentSettings {
        disabled: BTreeSet::from([AgentKey("retired_agent".to_owned())]),
        skills_dirs: BTreeMap::from([(
            AgentKey("retired_agent".to_owned()),
            home.path().join("retired/skills"),
        )]),
        project_skills_dirs: BTreeMap::from([(
            AgentKey("retired_agent".to_owned()),
            ".retired/skills".to_owned(),
        )]),
        order: vec![AgentKey("retired_agent".to_owned())],
        custom: Vec::new(),
    };
    let agents = resolve(&env(&home), &settings).unwrap();
    assert_eq!(agents.len(), 59);
    assert!(agents.iter().all(|a| a.enabled));
}

#[test]
fn env_var_moves_global_prompt_and_ignores_relative_values() {
    let home = tempdir().unwrap();
    let moved_codex = home.path().join("elsewhere/codex");
    let moved = Environment {
        vars: BTreeMap::from([("CODEX_HOME".to_owned(), moved_codex.clone())]),
        ..env(&home)
    };
    let agents = resolve(&moved, &AgentSettings::default()).unwrap();
    let codex = agent(&agents, "codex").prompt.as_ref().unwrap();
    assert_eq!(codex.path, moved_codex.join("AGENTS.md"));
    assert_eq!(
        codex.override_path,
        Some(moved_codex.join("AGENTS.override.md"))
    );
    assert_eq!(
        agent(&agents, "claude_code").prompt.as_ref().unwrap().path,
        home.path().join(".claude/CLAUDE.md")
    );

    let relative = Environment {
        vars: BTreeMap::from([("CODEX_HOME".to_owned(), PathBuf::from("codex"))]),
        ..env(&home)
    };
    let agents = resolve(&relative, &AgentSettings::default()).unwrap();
    assert_eq!(
        agent(&agents, "codex").prompt.as_ref().unwrap().path,
        home.path().join(".codex/AGENTS.md")
    );

    let with_skills_override = AgentSettings {
        skills_dirs: BTreeMap::from([(
            AgentKey("codex".to_owned()),
            home.path().join("other/codex/skills"),
        )]),
        ..Default::default()
    };
    let agents = resolve(&moved, &with_skills_override).unwrap();
    assert_eq!(
        agent(&agents, "codex").prompt.as_ref().unwrap().path,
        moved_codex.join("AGENTS.md")
    );
}

#[test]
fn moved_skills_folder_moves_prompt_unless_shared_or_mismatched() {
    let home = tempdir().unwrap();
    let e = env(&home);

    let own = home.path().join("work/claude");
    let settings = AgentSettings {
        skills_dirs: BTreeMap::from([(AgentKey("claude_code".to_owned()), own.join("skills"))]),
        ..Default::default()
    };
    let agents = resolve(&e, &settings).unwrap();
    let claude = agent(&agents, "claude_code");
    assert_eq!(claude.skills_dir, own.join("skills"));
    assert!(claude.installed);
    assert_eq!(claude.prompt.as_ref().unwrap().path, own.join("CLAUDE.md"));

    for shared in [".agents/skills", ".codex/skills", "elsewhere"] {
        let settings = AgentSettings {
            skills_dirs: BTreeMap::from([(
                AgentKey("claude_code".to_owned()),
                home.path().join(shared),
            )]),
            ..Default::default()
        };
        let agents = resolve(&e, &settings).unwrap();
        assert_eq!(
            agent(&agents, "claude_code").prompt.as_ref().unwrap().path,
            home.path().join(".claude/CLAUDE.md"),
            "{shared}"
        );
    }

    let rovo_moved = AgentSettings {
        skills_dirs: BTreeMap::from([(
            AgentKey("rovo".to_owned()),
            home.path().join("work/rovo/skills"),
        )]),
        project_skills_dirs: BTreeMap::from([(
            AgentKey("rovo".to_owned()),
            ".rovo/skills".to_owned(),
        )]),
        ..Default::default()
    };
    let agents = resolve(&e, &rovo_moved).unwrap();
    let rovo = agent(&agents, "rovo");
    assert_eq!(
        rovo.prompt.as_ref().unwrap().path,
        home.path().join(".rovodev/AGENTS.md")
    );
    assert_eq!(rovo.project_skills_dir.as_deref(), Some(".rovo/skills"));

    let config = home.path().join("Library");
    let e_cfg = Environment {
        config_dir: Some(config.clone()),
        ..env(&home)
    };
    let shared_cfg = AgentSettings {
        skills_dirs: BTreeMap::from([(
            AgentKey("claude_code".to_owned()),
            config.join("agents/skills"),
        )]),
        ..Default::default()
    };
    let agents = resolve(&e_cfg, &shared_cfg).unwrap();
    assert_eq!(
        agent(&agents, "claude_code").prompt.as_ref().unwrap().path,
        home.path().join(".claude/CLAUDE.md")
    );
}

#[test]
fn config_dir_fallback_applies_only_when_home_dot_config_is_absent() {
    let home = tempdir().unwrap();
    let config = home.path().join("Library");
    let e = Environment {
        config_dir: Some(config.clone()),
        ..env(&home)
    };
    let default_root = home.path().join(".config/opencode");

    let agents = resolve(&e, &AgentSettings::default()).unwrap();
    let oc = agent(&agents, "opencode");
    assert!(!oc.installed);
    assert_eq!(oc.skills_dir, default_root.join("skills"));
    assert_eq!(
        oc.prompt.as_ref().unwrap().path,
        default_root.join("AGENTS.md")
    );

    fs::create_dir_all(config.join("opencode/skills")).unwrap();
    let agents = resolve(&e, &AgentSettings::default()).unwrap();
    let oc = agent(&agents, "opencode");
    assert!(oc.installed);
    assert_eq!(oc.skills_dir, config.join("opencode/skills"));
    assert_eq!(
        oc.prompt.as_ref().unwrap().path,
        config.join("opencode/AGENTS.md")
    );

    fs::create_dir_all(default_root.join("skills")).unwrap();
    let agents = resolve(&e, &AgentSettings::default()).unwrap();
    let oc = agent(&agents, "opencode");
    assert_eq!(oc.skills_dir, default_root.join("skills"));
    assert_eq!(
        oc.prompt.as_ref().unwrap().path,
        default_root.join("AGENTS.md")
    );
}

#[test]
fn installed_checks_all_detect_dirs_and_also_reads_deduplicates_real_paths() {
    let home = tempdir().unwrap();
    let e = env(&home);

    let agents = resolve(&e, &AgentSettings::default()).unwrap();
    assert!(!agent(&agents, "antigravity").installed);
    assert!(agent(&agents, "codex").also_reads.is_empty());

    fs::create_dir_all(home.path().join(".gemini/antigravity-cli")).unwrap();
    fs::create_dir_all(home.path().join(".agents/skills")).unwrap();

    let agents = resolve(&e, &AgentSettings::default()).unwrap();
    assert!(agent(&agents, "antigravity").installed);
    assert_eq!(
        agent(&agents, "codex").also_reads,
        vec![home.path().join(".agents/skills")]
    );

    let codex_points_to_shared = AgentSettings {
        skills_dirs: BTreeMap::from([(
            AgentKey("codex".to_owned()),
            home.path().join(".agents/skills"),
        )]),
        ..Default::default()
    };
    let agents = resolve(&e, &codex_points_to_shared).unwrap();
    assert!(agent(&agents, "codex").also_reads.is_empty());

    #[cfg(unix)]
    {
        fs::create_dir_all(home.path().join(".codex")).unwrap();
        std::os::unix::fs::symlink(
            home.path().join(".agents/skills"),
            home.path().join(".codex/skills"),
        )
        .unwrap();
        let agents = resolve(&e, &AgentSettings::default()).unwrap();
        assert!(agent(&agents, "codex").also_reads.is_empty());
    }
}

#[test]
fn order_places_user_order_then_builtin_then_custom_and_applies_custom_fields() {
    let home = tempdir().unwrap();
    let custom_a = CustomAgent {
        key: AgentKey("alpha".to_owned()),
        name: "Alpha".to_owned(),
        skills_dir: home.path().join("alpha/skills"),
        project_skills_dir: Some(".alpha/skills".to_owned()),
        icon: Some(AgentKey("cursor".to_owned())),
    };
    let custom_b = CustomAgent {
        key: AgentKey("beta".to_owned()),
        name: "Beta".to_owned(),
        skills_dir: home.path().join("beta/skills"),
        project_skills_dir: None,
        icon: None,
    };
    let settings = AgentSettings {
        disabled: BTreeSet::from([AgentKey("beta".to_owned()), AgentKey("codex".to_owned())]),
        order: vec![
            AgentKey("beta".to_owned()),
            AgentKey("ghost".to_owned()),
            AgentKey("pi".to_owned()),
            AgentKey("beta".to_owned()),
        ],
        custom: vec![custom_a, custom_b],
        ..Default::default()
    };

    let agents = resolve(&env(&home), &settings).unwrap();
    assert_eq!(agents.len(), 61);
    assert_eq!(agents[0].key.0, "beta");
    assert_eq!(agents[1].key.0, "pi");
    assert_eq!(agents[2].key.0, "claude_code");
    assert_eq!(agents.last().unwrap().key.0, "alpha");

    let beta = &agents[0];
    assert!(beta.installed);
    assert!(beta.custom);
    assert!(!beta.enabled);
    assert_eq!(beta.icon.0, "beta");
    assert_eq!(beta.project_skills_dir, None);
    assert_eq!(beta.prompt, Err(NoPrompt::Custom));

    let alpha = agents.last().unwrap();
    assert!(alpha.installed);
    assert!(alpha.enabled);
    assert_eq!(alpha.icon.0, "cursor");
    assert_eq!(alpha.project_skills_dir.as_deref(), Some(".alpha/skills"));

    assert!(!agent(&agents, "codex").enabled);
}

#[test]
fn project_prompts_handle_precedence_shadowing_scopes_and_rule_folders() {
    use Reading::{Missing, Read, Shadowed};
    use Scope::{Local, Project};

    assert_eq!(
        listed("claude_code", &["AGENTS.md"]),
        vec![
            ("CLAUDE.md".to_owned(), Project, Missing),
            ("AGENTS.md".to_owned(), Project, Read),
            ("CLAUDE.local.md".to_owned(), Local, Missing),
        ]
    );
    assert_eq!(
        listed(
            "claude_code",
            &["AGENTS.md", "CLAUDE.md", "CLAUDE.local.md"]
        ),
        vec![
            ("CLAUDE.md".to_owned(), Project, Read),
            ("AGENTS.md".to_owned(), Project, Shadowed),
            ("CLAUDE.local.md".to_owned(), Local, Read),
        ]
    );
    assert_eq!(
        listed("codex", &["AGENTS.md", "AGENTS.override.md"]),
        vec![
            ("AGENTS.md".to_owned(), Project, Shadowed),
            ("AGENTS.override.md".to_owned(), Local, Read),
        ]
    );
    assert_eq!(
        listed(
            "cursor",
            &[
                ".cursor/rules/b.mdc",
                ".cursor/rules/deep/a.md",
                ".cursor/rules/d1/d2/d3/ok.md",
                ".cursor/rules/d1/d2/d3/d4/too_deep.md",
                ".cursor/rules/notes.txt",
            ]
        ),
        vec![
            ("AGENTS.md".to_owned(), Project, Missing),
            (".cursor/rules/b.mdc".to_owned(), Project, Read),
            (".cursor/rules/d1/d2/d3/ok.md".to_owned(), Project, Read),
            (".cursor/rules/deep/a.md".to_owned(), Project, Read),
            (".cursorrules".to_owned(), Project, Missing),
        ]
    );
    assert!(listed("cline", &[".clinerules"]).contains(&(".clinerules".to_owned(), Project, Read)));
    assert!(listed("cline", &[".clinerules/a.md"]).contains(&(
        ".clinerules/a.md".to_owned(),
        Project,
        Read
    )));
    #[cfg(unix)]
    {
        let dir = write_project(&[".cursor/rules/real.md"]);
        std::os::unix::fs::symlink(
            dir.path().join(".cursor/rules"),
            dir.path().join(".cursor/rules/loop"),
        )
        .unwrap();
        let prompts = project_prompts(&AgentKey("cursor".to_owned()), dir.path());
        assert_eq!(
            prompts
                .iter()
                .filter(|p| p.reading == Read)
                .map(|p| p.path.as_str())
                .collect::<Vec<_>>(),
            vec![".cursor/rules/real.md"]
        );
    }
    assert!(
        project_prompts(&AgentKey("openclaw".to_owned()), Path::new("/nonexistent")).is_empty()
    );
    assert!(project_prompts(&AgentKey("unknown".to_owned()), Path::new("/nonexistent")).is_empty());
}

#[test]
fn env_var_moves_skills_folder_and_marks_installed() {
    let home = tempdir().unwrap();
    let moved_gemini = home.path().join("custom-gemini");
    fs::create_dir_all(&moved_gemini).unwrap();
    let e = Environment {
        vars: BTreeMap::from([("GEMINI_HOME".to_owned(), moved_gemini.clone())]),
        ..env(&home)
    };
    let agents = resolve(&e, &AgentSettings::default()).unwrap();
    let ag = agent(&agents, "antigravity");
    assert!(ag.installed);
    assert_eq!(ag.skills_dir, moved_gemini.join("config/skills"));
    let prompt = ag.prompt.as_ref().unwrap();
    assert_eq!(prompt.path, moved_gemini.join("AGENTS.md"));
    assert_eq!(prompt.also_reads, vec![moved_gemini.join("GEMINI.md")]);
}

#[test]
fn t3_discovers_antigravity_and_extra_coding_agent_accounts_without_duplicating_defaults() {
    let home = tempdir().unwrap();
    let ag_hash = crate::t3::sha256_hex("antigravity");
    assert_eq!(
        ag_hash,
        "ac0a3dfd6dddb20962cecff6ee5fe65e19d3923be20e52c5ab52ff877f7e4c32"
    );
    let ag_work_hash = crate::t3::sha256_hex("antigravity_work");
    let state_dir = home.path().join(".t3/userdata");
    let ag_profile = state_dir.join("providers/antigravity").join(&ag_hash);
    let ag_work_profile = state_dir.join("providers/antigravity").join(&ag_work_hash);
    fs::create_dir_all(ag_profile.join("config")).unwrap();
    fs::create_dir_all(ag_work_profile.join("config")).unwrap();
    fs::create_dir_all(home.path().join(".claude")).unwrap();
    fs::create_dir_all(home.path().join(".claude_work")).unwrap();
    fs::create_dir_all(home.path().join(".codex_personal")).unwrap();

    fs::write(
        state_dir.join("settings.json"),
        r#"{
          "providerInstances": {
            "antigravity": { "driver": "antigravity", "enabled": true, "config": {} },
            "antigravity_work": {
              "driver": "antigravity",
              "displayName": "Antigravity Work",
              "enabled": true,
              "config": {}
            },
            "claudeAgent": { "driver": "claudeAgent", "config": {} },
            "claude_work": {
              "driver": "claudeAgent",
              "displayName": "Claude Work",
              "config": { "homePath": "~/.claude_work" }
            },
            "codex": { "driver": "codex", "config": {} },
            "codex_personal": {
              "driver": "codex",
              "displayName": "Codex Personal",
              "environment": [{ "name": "CODEX_HOME", "value": "~/.codex_personal" }],
              "config": {}
            }
          }
        }"#,
    )
    .unwrap();

    let agents = resolve(&env(&home), &AgentSettings::default()).unwrap();
    assert_eq!(agents.len(), 59 + 4);

    assert!(agents.iter().all(|a| a.key.0 != "t3:claude_code"));
    assert!(agents.iter().all(|a| a.key.0 != "t3:codex"));

    let t3_ag = agent(&agents, "t3:antigravity");
    assert_eq!(t3_ag.name, "Antigravity");
    assert_eq!(t3_ag.icon.0, "antigravity");
    assert_eq!(t3_ag.badge.as_ref().map(|b| b.0.as_str()), Some("t3"));
    assert!(t3_ag.installed && t3_ag.enabled && !t3_ag.custom);
    assert_eq!(t3_ag.skills_dir, ag_profile.join("config/skills"));
    assert_eq!(
        t3_ag.prompt.as_ref().unwrap().path,
        ag_profile.join("AGENTS.md")
    );
    assert_eq!(
        t3_ag.prompt.as_ref().unwrap().also_reads,
        vec![ag_profile.join("GEMINI.md")]
    );

    let t3_ag_work = agent(&agents, "t3:antigravity:antigravity_work");
    assert_eq!(t3_ag_work.name, "Antigravity Work");
    assert_eq!(t3_ag_work.skills_dir, ag_work_profile.join("config/skills"));

    let t3_claude = agent(&agents, "t3:claude_code:claude_work");
    assert_eq!(t3_claude.name, "Claude Work");
    assert_eq!(t3_claude.icon.0, "claude_code");
    assert_eq!(t3_claude.badge.as_ref().map(|b| b.0.as_str()), Some("t3"));
    assert_eq!(
        t3_claude.skills_dir,
        home.path().join(".claude_work/skills")
    );
    assert_eq!(
        t3_claude.prompt.as_ref().unwrap().path,
        home.path().join(".claude_work/CLAUDE.md")
    );

    let t3_codex = agent(&agents, "t3:codex:codex_personal");
    assert_eq!(t3_codex.name, "Codex Personal");
    assert_eq!(t3_codex.icon.0, "codex");
    assert_eq!(t3_codex.badge.as_ref().map(|b| b.0.as_str()), Some("t3"));
    assert_eq!(
        t3_codex.skills_dir,
        home.path().join(".codex_personal/skills")
    );
    assert_eq!(
        t3_codex.prompt.as_ref().unwrap().path,
        home.path().join(".codex_personal/AGENTS.md")
    );
    assert_eq!(
        t3_codex.prompt.as_ref().unwrap().override_path,
        Some(home.path().join(".codex_personal/AGENTS.override.md"))
    );

    assert_eq!(
        listed("t3:claude_code:claude_work", &["CLAUDE.md"]),
        vec![
            ("CLAUDE.md".to_owned(), Scope::Project, Reading::Read),
            ("AGENTS.md".to_owned(), Scope::Project, Reading::Missing),
            ("CLAUDE.local.md".to_owned(), Scope::Local, Reading::Missing),
        ]
    );
    assert_eq!(
        listed("t3:antigravity", &["AGENTS.md"]),
        vec![("AGENTS.md".to_owned(), Scope::Project, Reading::Read)]
    );

    let ordered = resolve(
        &env(&home),
        &AgentSettings {
            disabled: BTreeSet::from([AgentKey("t3:antigravity".to_owned())]),
            order: vec![AgentKey("t3:claude_code:claude_work".to_owned())],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(ordered[0].key.0, "t3:claude_code:claude_work");
    assert!(!agent(&ordered, "t3:antigravity").enabled);
}

#[test]
fn t3_antigravity_respects_disabled_flag_and_discovers_without_settings_file() {
    let home = tempdir().unwrap();
    let state_dir = home.path().join(".t3/userdata");
    let ag_profile = state_dir
        .join("providers/antigravity")
        .join(crate::t3::sha256_hex("antigravity"));
    fs::create_dir_all(ag_profile.join("config")).unwrap();

    let without_settings = resolve(&env(&home), &AgentSettings::default()).unwrap();
    assert!(without_settings.iter().any(|a| a.key.0 == "t3:antigravity"));

    fs::write(
        state_dir.join("settings.json"),
        r#"{ "providerInstances": { "antigravity": { "driver": "antigravity", "enabled": false } } }"#,
    )
    .unwrap();
    let disabled = resolve(&env(&home), &AgentSettings::default()).unwrap();
    assert!(disabled.iter().all(|a| a.key.0 != "t3:antigravity"));
}
