//! The accounts and profiles T3 Code keeps beside the usual ones.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use tempfile::{TempDir, tempdir};

use super::{agent, env, listed};
use crate::model::{AgentKey, AgentSettings, Reading, Scope};
use crate::resolve::resolve;

/// The folder of T3 Code's own Antigravity profile, with a `config` folder in it.
fn profile(home: &TempDir) -> PathBuf {
    let dir = home
        .path()
        .join(".t3/userdata/providers/antigravity")
        .join(crate::t3::sha256_hex("antigravity"));
    fs::create_dir_all(dir.join("config")).unwrap();
    dir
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
    assert_eq!(t3_ag.name, "Antigravity (T3 Code)");
    assert_eq!(t3_ag.icon.0, "antigravity");
    assert_eq!(t3_ag.badge.as_ref().map(|b| b.0.as_str()), Some("t3"));
    assert!(t3_ag.installed && t3_ag.enabled && !t3_ag.custom);
    let shared = home.path().join(".gemini/config/skills");
    assert_eq!(t3_ag.skills_dir, shared);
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
    assert_eq!(t3_ag_work.skills_dir, shared);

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

#[test]
fn an_antigravity_profile_uses_the_folders_its_skills_json_names() {
    let home = tempdir().unwrap();
    let profile = profile(&home);
    let native = home.path().join(".gemini/config/skills");
    let cli = home.path().join(".gemini/antigravity-cli/skills");
    let agents_dir = home.path().join(".agents/skills");
    for dir in [&native, &cli, &agents_dir] {
        fs::create_dir_all(dir).unwrap();
    }
    fs::write(native.join("made-by-hand"), "").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&native, profile.join("config/skills")).unwrap();
    let t3 = |config: String| {
        fs::write(profile.join("config/skills.json"), config).unwrap();
        let agents = resolve(&env(&home), &AgentSettings::default()).unwrap();
        assert_eq!(agent(&agents, "antigravity").skills_dir, native);
        let t3 = agent(&agents, "t3:antigravity");
        (t3.skills_dir.clone(), t3.also_reads.clone())
    };

    let by_hand = t3(r#"{ "entries": [{ "path": "~/.agents/skills" }] }"#.into());
    assert_eq!(by_hand, (agents_dir.clone(), Vec::new()));

    let by_t3_code = serde_json::json!({ "entries": [{ "path": native }, { "path": cli }] });
    assert_eq!(t3(by_t3_code.to_string()), (native.clone(), vec![cli]));

    let filtered = r#"{ "entries": [{ "path": "~/.agents/skills", "include_only": ["pdf"] }] }"#;
    assert_eq!(t3(filtered.into()).0, native);
}

#[test]
fn skills_already_in_a_profile_keep_it_as_the_place_for_more() {
    let home = tempdir().unwrap();
    let own = profile(&home).join("config/skills");
    fs::create_dir_all(own.join("pdf")).unwrap();
    let agents = resolve(&env(&home), &AgentSettings::default()).unwrap();
    assert_eq!(agent(&agents, "t3:antigravity").skills_dir, own);
}

#[test]
fn one_odd_instance_or_folder_does_not_hide_the_others() {
    let home = tempdir().unwrap();
    let profile = profile(&home);
    let odd = profile.with_file_name("a\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}");
    fs::create_dir_all(odd.join("config")).unwrap();
    fs::create_dir_all(home.path().join(".claude_work")).unwrap();
    fs::write(
        home.path().join(".t3/userdata/settings.json"),
        r#"{ "providerInstances": {
            "new_kind": { "driver": { "name": "claudeAgent" } },
            "claude_work": {
                "driver": "claudeAgent",
                "environment": null,
                "config": { "homePath": "~/.claude_work" }
            }
        } }"#,
    )
    .unwrap();
    let agents = resolve(&env(&home), &AgentSettings::default()).unwrap();
    let keys: Vec<&str> = agents.iter().map(|one| one.key.0.as_str()).collect();
    let t3: Vec<&str> = keys
        .into_iter()
        .filter(|key| key.starts_with("t3:"))
        .collect();
    assert_eq!(t3, ["t3:claude_code:claude_work", "t3:antigravity"]);
}

#[test]
fn a_shared_skills_folder_does_not_move_the_prompt_of_an_account() {
    let home = tempdir().unwrap();
    let state_dir = home.path().join(".t3/userdata");
    fs::create_dir_all(&state_dir).unwrap();
    fs::write(
        state_dir.join("settings.json"),
        r#"{ "providerInstances": { "work": {
            "driver": "claudeAgent", "config": { "homePath": "~/.claude_work" }
        } } }"#,
    )
    .unwrap();
    let key = AgentKey("t3:claude_code:work".to_owned());
    let mut settings = AgentSettings::default();
    let shared = home.path().join(".agents/skills");
    settings.skills_dirs.insert(key.clone(), shared);
    let agents = resolve(&env(&home), &settings).unwrap();
    assert_eq!(
        agent(&agents, &key.0).prompt.as_ref().unwrap().path,
        home.path().join(".claude_work/CLAUDE.md")
    );
}

#[test]
fn an_instance_can_be_turned_on_or_off_in_its_config() {
    let home = tempdir().unwrap();
    profile(&home);
    let found = |enabled: bool| {
        let instance =
            format!(r#"{{ "driver": "antigravity", "config": {{ "enabled": {enabled} }} }}"#);
        fs::write(
            home.path().join(".t3/userdata/settings.json"),
            format!(r#"{{ "providerInstances": {{ "antigravity": {instance} }} }}"#),
        )
        .unwrap();
        let agents = resolve(&env(&home), &AgentSettings::default()).unwrap();
        agents.iter().any(|agent| agent.key.0 == "t3:antigravity")
    };
    assert!(found(true));
    assert!(!found(false));
}
