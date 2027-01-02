//! Discovers isolated coding agent instances managed by T3 Code under `~/.t3/userdata`.
//!
//! Instances whose folders match a built-in agent's default home are skipped so the same
//! directory is not shown twice. Isolated profiles (such as Antigravity profiles under
//! `providers/antigravity/<hash>/`) and extra accounts with a custom `homePath` or config
//! environment variable appear alongside the native agent with a `"t3"` badge.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::model::{Agent, AgentKey, AgentSettings, Environment, NoPrompt, PromptFile};
use crate::resolve::{ProbeCache, env_root, moved_root, prompt_under_root, skills_under_root};
use crate::specs::{self, GlobalPrompt, Spec};

const BADGE: &str = "t3";
const ANTIGRAVITY_DRIVER: &str = "antigravity";

struct DriverMap {
    t3_driver: &'static str,
    spec_key: &'static str,
    default_enabled: bool,
    profile_subdir: Option<&'static str>,
}

const DRIVERS: &[DriverMap] = &[
    DriverMap {
        t3_driver: ANTIGRAVITY_DRIVER,
        spec_key: "antigravity",
        default_enabled: false,
        profile_subdir: Some("antigravity"),
    },
    DriverMap {
        t3_driver: "claudeAgent",
        spec_key: "claude_code",
        default_enabled: true,
        profile_subdir: None,
    },
    DriverMap {
        t3_driver: "codex",
        spec_key: "codex",
        default_enabled: true,
        profile_subdir: None,
    },
    DriverMap {
        t3_driver: "cursor",
        spec_key: "cursor",
        default_enabled: false,
        profile_subdir: None,
    },
    DriverMap {
        t3_driver: "opencode",
        spec_key: "opencode",
        default_enabled: false,
        profile_subdir: None,
    },
    DriverMap {
        t3_driver: "githubCopilot",
        spec_key: "github_copilot",
        default_enabled: false,
        profile_subdir: None,
    },
    DriverMap {
        t3_driver: "kiro",
        spec_key: "kiro",
        default_enabled: false,
        profile_subdir: None,
    },
    DriverMap {
        t3_driver: "pi",
        spec_key: "pi",
        default_enabled: false,
        profile_subdir: None,
    },
    DriverMap {
        t3_driver: "grok",
        spec_key: "grok",
        default_enabled: false,
        profile_subdir: None,
    },
];

/// Instances stay unparsed here, so that one T3 Code wrote in a new way does not hide the rest.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct T3Settings {
    #[serde(default)]
    provider_instances: BTreeMap<String, serde_json::Value>,
}

/// The `skills.json` of an Antigravity profile: more folders it loads skills from.
#[derive(Default, Deserialize)]
struct SkillsConfig {
    #[serde(default)]
    entries: Option<Vec<SkillsEntry>>,
}

#[derive(Deserialize)]
struct SkillsEntry {
    path: String,
    #[serde(default)]
    include_only: Option<Vec<String>>,
    #[serde(default)]
    exclude: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProviderInstance {
    driver: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    environment: Option<Vec<EnvEntry>>,
    #[serde(default)]
    config: serde_json::Value,
}

#[derive(Deserialize)]
struct EnvEntry {
    name: String,
    #[serde(default)]
    value: serde_json::Value,
}

/// Discovers T3 Code provider instances on this machine that have their own home or profile.
pub(crate) fn discover(
    env: &Environment,
    settings: &AgentSettings,
    cache: &mut ProbeCache<'_>,
) -> Vec<Agent> {
    let t3_home = env
        .vars
        .get("T3CODE_HOME")
        .filter(|dir| dir.is_absolute())
        .cloned()
        .unwrap_or_else(|| env.home.join(".t3"));
    let state_dir = t3_home.join("userdata");
    if !cache.exists(&state_dir) {
        return Vec::new();
    }

    let t3_settings = read_settings(&state_dir.join("settings.json"));
    let mut agents = Vec::new();
    let mut seen_keys = HashSet::new();
    let mut seen_ag_hashes = HashSet::new();

    for (instance_id, instance) in t3_settings.provider_instances {
        let Ok(instance) = serde_json::from_value::<ProviderInstance>(instance) else {
            continue;
        };
        let (instance_id, instance) = (instance_id.as_str(), &instance);
        let Some(mapping) = DRIVERS
            .iter()
            .find(|entry| entry.t3_driver == instance.driver)
        else {
            continue;
        };
        let Some(spec) = specs::find(mapping.spec_key) else {
            continue;
        };
        if mapping.profile_subdir == Some("antigravity") {
            seen_ag_hashes.insert(sha256_hex(instance_id));
        }
        let in_config = instance.config.get("enabled").and_then(|on| on.as_bool());
        let enabled = instance.enabled.or(in_config);
        if !enabled.unwrap_or(mapping.default_enabled) {
            continue;
        }
        if let Some(agent) = resolve_instance(
            instance_id,
            instance,
            mapping,
            spec,
            &state_dir,
            env,
            settings,
            cache,
        ) && seen_keys.insert(agent.key.clone())
        {
            agents.push(agent);
        }
    }

    discover_unlisted_antigravity(
        &state_dir,
        env,
        settings,
        cache,
        &seen_ag_hashes,
        &mut seen_keys,
        &mut agents,
    );

    agents
}

#[allow(
    clippy::too_many_arguments,
    reason = "internal helper threading discovery context without a one-off wrapper struct"
)]
fn resolve_instance(
    instance_id: &str,
    instance: &ProviderInstance,
    mapping: &DriverMap,
    spec: &Spec,
    state_dir: &Path,
    env: &Environment,
    settings: &AgentSettings,
    cache: &mut ProbeCache<'_>,
) -> Option<Agent> {
    let key = instance_key(spec.key, mapping.t3_driver, instance_id);
    let root = if let Some(subdir) = mapping.profile_subdir {
        let profile = state_dir
            .join("providers")
            .join(subdir)
            .join(sha256_hex(instance_id));
        if !cache.exists(&profile) && !settings.skills_dirs.contains_key(&key) {
            return None;
        }
        profile
    } else {
        let custom_root = configured_root(instance, spec, env)?;
        if is_native_home(&custom_root, spec, env, cache) {
            return None;
        }
        custom_root
    };

    let name = instance
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| default_name(spec.name, mapping.t3_driver, instance_id));

    Some(build_agent(key, name, spec, &root, env, settings, cache))
}

fn discover_unlisted_antigravity(
    state_dir: &Path,
    env: &Environment,
    settings: &AgentSettings,
    cache: &mut ProbeCache<'_>,
    seen_hashes: &HashSet<String>,
    seen_keys: &mut HashSet<AgentKey>,
    out: &mut Vec<Agent>,
) {
    let Some(spec) = specs::find("antigravity") else {
        return;
    };
    let dir = state_dir.join("providers/antigravity");
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let default_hash = sha256_hex(ANTIGRAVITY_DRIVER);
    let mut dirs: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_dir() {
                return None;
            }
            let name = entry.file_name().into_string().ok()?;
            is_sha256(&name).then_some((name, path))
        })
        .collect();
    dirs.sort_by(|a, b| a.0.cmp(&b.0));

    for (hash, profile) in dirs {
        if seen_hashes.contains(&hash) {
            continue;
        }
        let is_default = hash == default_hash;
        if !is_default
            && !cache.exists(&profile.join("config"))
            && !cache.exists(&profile.join("antigravity-acp"))
        {
            continue;
        }
        let (key, name) = if is_default {
            (
                AgentKey(format!("t3:{}", spec.key)),
                default_name(spec.name, ANTIGRAVITY_DRIVER, ANTIGRAVITY_DRIVER),
            )
        } else {
            let short = &hash[..8];
            (
                AgentKey(format!("t3:{}:{short}", spec.key)),
                format!("{} ({short})", spec.name),
            )
        };
        if seen_keys.insert(key.clone()) {
            out.push(build_agent(key, name, spec, &profile, env, settings, cache));
        }
    }
}

fn build_agent(
    key: AgentKey,
    name: String,
    spec: &Spec,
    root: &Path,
    env: &Environment,
    settings: &AgentSettings,
    cache: &mut ProbeCache<'_>,
) -> Agent {
    let skills_override = settings.skills_dirs.get(&key);
    let default_dir = skills_under_root(spec, root).unwrap_or_else(|| root.join("skills"));
    let (default_dir, more) = if spec.key == ANTIGRAVITY_DRIVER {
        profile_folders(spec, root, default_dir, env, cache)
    } else {
        let more = also_reads_for_root(spec, root, &default_dir, cache);
        (default_dir, more)
    };
    let skills_dir = skills_override.cloned().unwrap_or(default_dir);
    let project_skills_dir = settings
        .project_skills_dirs
        .get(&key)
        .cloned()
        .or_else(|| spec.project_skills_dir.map(str::to_owned));
    let also_reads = distinct(&skills_dir, more, cache);
    let prompt = resolve_instance_prompt(spec, root, skills_override.map(PathBuf::as_path), env);
    let enabled = !settings.disabled.contains(&key);

    Agent {
        key,
        name,
        category: spec.category,
        installed: true,
        enabled,
        custom: false,
        icon: AgentKey(spec.key.to_owned()),
        badge: Some(AgentKey(BADGE.to_owned())),
        skills_dir,
        project_skills_dir,
        also_reads,
        nested: spec.nested,
        prompt,
    }
}

fn resolve_instance_prompt(
    spec: &Spec,
    root: &Path,
    skills_override: Option<&Path>,
    env: &Environment,
) -> Result<PromptFile, NoPrompt> {
    let GlobalPrompt::File(prompt_spec) = spec.prompt else {
        return prompt_under_root(spec, root, &env.home);
    };
    let moved = moved_root(spec, prompt_spec, skills_override, env);
    let effective_root = moved.as_deref().unwrap_or(root);
    prompt_under_root(spec, effective_root, &env.home)
}

/// The folder skills go to in an Antigravity profile, and the others it loads them from.
///
/// Antigravity refuses to read through a link that leaves the profile, so the link T3 Code puts
/// at `config/skills` does not count. The folders named in the `skills.json` beside it do, and
/// that is how T3 Code shares the ones in `~/.gemini`.
fn profile_folders(
    spec: &Spec,
    root: &Path,
    own: PathBuf,
    env: &Environment,
    cache: &mut ProbeCache<'_>,
) -> (PathBuf, Vec<PathBuf>) {
    let config = own.with_file_name("skills.json");
    let mut folders: Vec<PathBuf> = has_items(&own).then_some(own).into_iter().collect();
    folders.extend(listed_folders(&config, env));
    let cli = root.join("antigravity-cli/skills");
    folders.extend(has_items(&cli).then_some(cli));
    if folders.is_empty() {
        return (cache.resolve_rel(spec.skills_dir), Vec::new());
    }
    let first = folders.remove(0);
    (first, folders)
}

/// Whether this is a real folder with something in it.
fn has_items(dir: &Path) -> bool {
    fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir())
        && fs::read_dir(dir).is_ok_and(|mut items| items.next().is_some())
}

/// The folders a `skills.json` names. One that takes only some of a folder's skills is left
/// out, since a skill put there may not be loaded.
fn listed_folders(config: &Path, env: &Environment) -> Vec<PathBuf> {
    let listed: SkillsConfig = fs::read_to_string(config)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let is_empty = |names: &Option<Vec<String>>| names.as_ref().is_none_or(Vec::is_empty);
    listed
        .entries
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| is_empty(&entry.include_only) && is_empty(&entry.exclude))
        .filter_map(|entry| {
            expand_home(&entry.path, &env.home)
                .or_else(|| Some(config.parent()?.join(entry.path.trim())))
        })
        .collect()
}

/// The existing folders among `dirs`, each once, without `first`.
fn distinct(first: &Path, dirs: Vec<PathBuf>, cache: &mut ProbeCache<'_>) -> Vec<PathBuf> {
    let mut seen = vec![cache.real(first)];
    dirs.into_iter()
        .filter(|dir| {
            let real = cache.real(dir);
            let new = cache.exists(dir) && !seen.contains(&real);
            seen.push(real);
            new
        })
        .collect()
}

fn also_reads_for_root(
    spec: &Spec,
    root: &Path,
    skills_dir: &Path,
    cache: &mut ProbeCache<'_>,
) -> Vec<PathBuf> {
    let mut dirs = cache.resolve_also_reads(skills_dir, spec.extra_scan_dirs);
    if let GlobalPrompt::File(prompt_spec) = spec.prompt
        && !prompt_spec.root.is_empty()
    {
        let mut seen: Vec<PathBuf> = std::iter::once(cache.real(skills_dir))
            .chain(dirs.iter().map(|d| cache.real(d)))
            .collect();
        for rel in spec.extra_scan_dirs {
            let Some(suffix) = rel
                .strip_prefix(prompt_spec.root)
                .and_then(|rest| rest.strip_prefix('/'))
            else {
                continue;
            };
            let candidate = root.join(suffix);
            if cache.exists(&candidate) {
                let real = cache.real(&candidate);
                if !seen.contains(&real) {
                    seen.push(real);
                    dirs.push(candidate);
                }
            }
        }
    }
    dirs
}

fn configured_root(instance: &ProviderInstance, spec: &Spec, env: &Environment) -> Option<PathBuf> {
    if let Some(raw) = instance
        .config
        .get("homePath")
        .and_then(serde_json::Value::as_str)
        && let Some(path) = expand_home(raw, &env.home)
    {
        return Some(path);
    }
    let GlobalPrompt::File(prompt_spec) = spec.prompt else {
        return None;
    };
    let env_var = prompt_spec.env_var?;
    instance
        .environment
        .iter()
        .flatten()
        .rev()
        .find(|entry| entry.name == env_var)
        .and_then(|entry| entry.value.as_str())
        .and_then(|raw| expand_home(raw, &env.home))
}

fn is_native_home(
    custom_root: &Path,
    spec: &Spec,
    env: &Environment,
    cache: &mut ProbeCache<'_>,
) -> bool {
    let native_root = env_root(spec, env).unwrap_or_else(|| match spec.prompt {
        GlobalPrompt::File(prompt_spec) if !prompt_spec.root.is_empty() => {
            cache.resolve_rel(prompt_spec.root)
        }
        _ => spec
            .skills_dir
            .strip_suffix("/skills")
            .map_or_else(|| env.home.clone(), |dir| cache.resolve_rel(dir)),
    });
    cache.real(custom_root) == cache.real(&native_root)
}

fn instance_key(spec_key: &str, t3_driver: &str, instance_id: &str) -> AgentKey {
    if instance_id == t3_driver {
        AgentKey(format!("t3:{spec_key}"))
    } else {
        AgentKey(format!("t3:{spec_key}:{instance_id}"))
    }
}

fn default_name(spec_name: &str, t3_driver: &str, instance_id: &str) -> String {
    if instance_id == t3_driver {
        format!("{spec_name} (T3 Code)")
    } else {
        format!("{spec_name} ({instance_id})")
    }
}

fn expand_home(raw: &str, home: &Path) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = if trimmed == "~" {
        home.to_path_buf()
    } else if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix(r"~\"))
    {
        home.join(rest)
    } else {
        PathBuf::from(trimmed)
    };
    path.is_absolute().then_some(path)
}

fn read_settings(path: &Path) -> T3Settings {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn is_sha256(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// FIPS 180-4 SHA-256 hex digest, matching T3 Code's profile directory hash for instance IDs.
pub(crate) fn sha256_hex(input: &str) -> String {
    const INIT: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    const ROUND: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];

    let bytes = input.as_bytes();
    let bit_len = u64::try_from(bytes.len())
        .unwrap_or(u64::MAX)
        .wrapping_mul(8);
    let mut padded = Vec::with_capacity(bytes.len() + 72);
    padded.extend_from_slice(bytes);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut state = INIT;
    for block in padded.as_chunks::<64>().0 {
        let mut w = [0_u32; 64];
        for (slot, word) in w[..16].iter_mut().zip(block.as_chunks::<4>().0) {
            *slot = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(ROUND[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }

        for (slot, delta) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(delta);
        }
    }

    let mut hex = String::with_capacity(64);
    for word in state {
        use std::fmt::Write;
        if write!(hex, "{word:08x}").is_err() {
            break;
        }
    }
    hex
}
