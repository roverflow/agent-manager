use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use tempfile::tempdir;

use crate::model::{Agent, AgentSettings, Category, NoPrompt};
use crate::resolve::resolve;
use crate::specs::{self, GlobalPrompt, Spec};

use super::env;

const FIXTURE: &str = include_str!("../builtin_agents.txt");

fn split_list(raw: &str) -> Vec<&str> {
    if raw == "-" {
        Vec::new()
    } else {
        raw.split(',').collect()
    }
}

fn opt_field(raw: &str) -> Option<&str> {
    (raw != "-").then_some(raw)
}

fn format_chains(spec: &Spec) -> String {
    if spec.project_chains.is_empty() {
        return "-".to_owned();
    }
    spec.project_chains
        .iter()
        .map(|chain| {
            chain
                .iter()
                .map(|group| group.join(","))
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect::<Vec<_>>()
        .join(";")
}

#[test]
fn all_59_built_in_agents_match_fixture_on_every_field() {
    let specs_by_key: HashMap<&str, &Spec> = specs::all().map(|spec| (spec.key, spec)).collect();
    assert_eq!(specs_by_key.len(), specs::COUNT, "duplicate built-in key");

    let home = tempdir().unwrap();
    let resolved = resolve(&env(&home), &AgentSettings::default()).unwrap();
    let resolved_by_key: HashMap<&str, &Agent> =
        resolved.iter().map(|a| (a.key.0.as_str(), a)).collect();

    let mut seen = HashSet::new();
    for (line_no, line) in FIXTURE.lines().enumerate() {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 10, "fixture line {}: {line}", line_no + 1);
        let key = cols[0];
        assert!(seen.insert(key), "duplicate key in fixture: {key}");

        let spec = specs_by_key
            .get(key)
            .copied()
            .unwrap_or_else(|| panic!("missing built-in agent {key}"));
        let expected_cat = match cols[2] {
            "coding" => Category::Coding,
            "assistant" => Category::Assistant,
            other => panic!("unexpected category {other} for {key}"),
        };
        let expected_proj = opt_field(cols[4]);
        let expected_detect = split_list(cols[5]);
        let expected_scan = split_list(cols[6]);
        let expected_nested = match cols[7] {
            "true" => true,
            "false" => false,
            other => panic!("unexpected nested {other} for {key}"),
        };

        assert_eq!(spec.name, cols[1], "{key}.name");
        assert_eq!(spec.category, expected_cat, "{key}.category");
        assert_eq!(spec.skills_dir, cols[3], "{key}.skills_dir");
        assert_eq!(
            spec.project_skills_dir, expected_proj,
            "{key}.project_skills_dir"
        );
        assert_eq!(
            spec.detect_dirs,
            expected_detect.as_slice(),
            "{key}.detect_dirs"
        );
        assert_eq!(
            spec.extra_scan_dirs,
            expected_scan.as_slice(),
            "{key}.extra_scan_dirs"
        );
        assert_eq!(spec.nested, expected_nested, "{key}.nested");
        assert_eq!(format_chains(spec), cols[9], "{key}.project_chains");

        let resolved_agent = resolved_by_key[key];
        assert_eq!(resolved_agent.name, cols[1], "{key} resolved name");
        assert_eq!(
            resolved_agent.category, expected_cat,
            "{key} resolved category"
        );
        assert_eq!(
            resolved_agent.skills_dir,
            home.path().join(cols[3]),
            "{key} resolved skills_dir"
        );
        assert_eq!(
            resolved_agent.project_skills_dir.as_deref(),
            expected_proj,
            "{key} resolved project_skills_dir"
        );
        assert_eq!(
            resolved_agent.nested, expected_nested,
            "{key} resolved nested"
        );
        assert!(!resolved_agent.installed, "{key} installed in empty home");
        assert!(resolved_agent.enabled, "{key} enabled by default");
        assert!(!resolved_agent.custom, "{key} custom flag");
        assert_eq!(resolved_agent.icon.0, key, "{key} icon");

        if let Some(rest) = cols[8].strip_prefix("file:") {
            let parts: Vec<&str> = rest.split('|').collect();
            assert_eq!(parts.len(), 6, "{key} prompt fixture format");
            let expected_root = parts[0];
            let expected_file = parts[1];
            let expected_env = opt_field(parts[2]);
            let expected_limit: Option<usize> = opt_field(parts[3]).map(|n| n.parse().unwrap());
            let expected_override = opt_field(parts[4]);
            let expected_also = split_list(parts[5]);

            let GlobalPrompt::File(prompt_spec) = spec.prompt else {
                panic!("{key} expected GlobalPrompt::File");
            };
            assert_eq!(prompt_spec.root, expected_root, "{key}.prompt.root");
            assert_eq!(prompt_spec.file, expected_file, "{key}.prompt.file");
            assert_eq!(prompt_spec.env_var, expected_env, "{key}.prompt.env_var");
            assert_eq!(
                prompt_spec.char_limit, expected_limit,
                "{key}.prompt.char_limit"
            );
            assert_eq!(
                prompt_spec.override_file, expected_override,
                "{key}.prompt.override_file"
            );
            assert_eq!(
                prompt_spec.also_reads,
                expected_also.as_slice(),
                "{key}.prompt.also_reads"
            );

            let resolved_prompt = resolved_agent
                .prompt
                .as_ref()
                .unwrap_or_else(|err| panic!("{key} resolved prompt err: {err:?}"));
            let expected_path = if expected_root.is_empty() {
                home.path().join(expected_file)
            } else {
                home.path().join(expected_root).join(expected_file)
            };
            assert_eq!(
                resolved_prompt.path, expected_path,
                "{key} resolved prompt.path"
            );
            assert_eq!(
                resolved_prompt.char_limit, expected_limit,
                "{key} resolved char_limit"
            );
            assert_eq!(
                resolved_prompt.override_path,
                expected_override.map(|name| expected_path.with_file_name(name)),
                "{key} resolved override_path"
            );
            let expected_also_paths: Vec<PathBuf> = expected_also
                .iter()
                .map(|rel| home.path().join(rel))
                .collect();
            assert_eq!(
                resolved_prompt.also_reads, expected_also_paths,
                "{key} resolved prompt.also_reads"
            );
        } else if let Some(reason) = cols[8].strip_prefix("none:") {
            let expected_reason = match reason {
                "in_settings" => NoPrompt::InSettings,
                "persona" => NoPrompt::Persona,
                "undocumented" => NoPrompt::Undocumented,
                other => panic!("unexpected NoPrompt {other} for {key}"),
            };
            let GlobalPrompt::None(actual_reason) = spec.prompt else {
                panic!("{key} expected GlobalPrompt::None");
            };
            assert_eq!(actual_reason, expected_reason, "{key}.no_prompt");
            assert_eq!(
                resolved_agent.prompt,
                Err(expected_reason),
                "{key} resolved no_prompt"
            );
        } else {
            panic!("invalid prompt fixture entry for {key}: {}", cols[8]);
        }
    }

    assert_eq!(seen.len(), 59);
    assert_eq!(
        specs_by_key.len(),
        seen.len(),
        "extra built-in agents not in fixture"
    );
    assert_eq!(resolved.len(), 59);
}
