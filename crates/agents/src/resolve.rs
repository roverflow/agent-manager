use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::model::{
    Agent, AgentKey, AgentSettings, Category, CustomAgent, Environment, Error, NoPrompt, PromptFile,
};
use crate::specs::{self, GlobalPrompt, GlobalPromptSpec, Spec};
use crate::t3;

/// Works out every agent for this machine, in the user's order: first the ones in
/// `settings.order`, then the built-in ones (with any T3 Code instances right after their
/// base agent), then the ones the user added.
///
/// # Errors
/// When `settings` cannot be used.
pub fn resolve(env: &Environment, settings: &AgentSettings) -> Result<Vec<Agent>, Error> {
    validate_settings(settings)?;

    let mut cache = ProbeCache::new(env);
    let discovered = t3::discover(env, settings, &mut cache);
    let mut t3_by_key: HashMap<String, Agent> = discovered
        .iter()
        .cloned()
        .map(|agent| (agent.key.0.clone(), agent))
        .collect();
    let t3_order: Vec<(String, String)> = discovered
        .into_iter()
        .map(|agent| (agent.icon.0, agent.key.0))
        .collect();

    let cap = specs::COUNT + t3_by_key.len() + settings.custom.len();
    let mut out = Vec::with_capacity(cap);
    let mut emitted = HashSet::with_capacity(cap);

    let custom_by_key: HashMap<&str, &CustomAgent> = settings
        .custom
        .iter()
        .map(|custom| (custom.key.0.as_str(), custom))
        .collect();

    for key in &settings.order {
        let name = key.0.as_str();
        if emitted.contains(name) {
            continue;
        }
        if let Some(spec) = specs::find(name) {
            emitted.insert(spec.key.to_owned());
            out.push(resolve_builtin(spec, settings, &mut cache));
        } else if let Some(agent) = t3_by_key.remove(name) {
            emitted.insert(agent.key.0.clone());
            out.push(agent);
        } else if let Some(&custom) = custom_by_key.get(name) {
            emitted.insert(custom.key.0.clone());
            out.push(resolve_custom(custom, settings));
        }
    }

    for spec in specs::all() {
        if emitted.insert(spec.key.to_owned()) {
            out.push(resolve_builtin(spec, settings, &mut cache));
        }
        for (icon, key) in &t3_order {
            if icon == spec.key
                && !emitted.contains(key.as_str())
                && let Some(agent) = t3_by_key.remove(key.as_str())
            {
                emitted.insert(agent.key.0.clone());
                out.push(agent);
            }
        }
    }

    for custom in &settings.custom {
        if emitted.insert(custom.key.0.clone()) {
            out.push(resolve_custom(custom, settings));
        }
    }

    Ok(out)
}

fn validate_settings(settings: &AgentSettings) -> Result<(), Error> {
    for path in settings.skills_dirs.values() {
        if !path.is_absolute() {
            return Err(Error::NotAbsolute(path.clone()));
        }
    }
    for dir in settings.project_skills_dirs.values() {
        validate_project_dir(dir)?;
    }

    let mut seen_custom = HashSet::with_capacity(settings.custom.len());
    for custom in &settings.custom {
        let raw = custom.key.0.as_str();
        if raw.trim().is_empty()
            || raw.starts_with("t3:")
            || specs::find(raw).is_some()
            || !seen_custom.insert(raw)
        {
            return Err(Error::BadKey(custom.key.clone()));
        }
        if !custom.skills_dir.is_absolute() {
            return Err(Error::NotAbsolute(custom.skills_dir.clone()));
        }
        if let Some(dir) = &custom.project_skills_dir {
            validate_project_dir(dir)?;
        }
    }

    Ok(())
}

fn validate_project_dir(dir: &str) -> Result<(), Error> {
    let bytes = dir.as_bytes();
    let has_drive_prefix = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    if dir.trim().is_empty()
        || dir.starts_with(['/', '\\'])
        || dir.contains('\0')
        || has_drive_prefix
        || Path::new(dir).is_absolute()
        || dir.split(['/', '\\']).any(|segment| segment == "..")
    {
        return Err(Error::NotInProject(dir.to_owned()));
    }

    let mut has_normal = false;
    for component in Path::new(dir).components() {
        match component {
            Component::Normal(_) => has_normal = true,
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(Error::NotInProject(dir.to_owned()));
            }
        }
    }

    if !has_normal {
        return Err(Error::NotInProject(dir.to_owned()));
    }
    Ok(())
}

fn resolve_builtin(spec: &Spec, settings: &AgentSettings, cache: &mut ProbeCache<'_>) -> Agent {
    let key = AgentKey(spec.key.to_owned());
    let skills_override = settings.skills_dirs.get(&key);
    let env_dir = env_root(spec, cache.env);
    let skills_dir = match skills_override {
        Some(path) => path.clone(),
        None => env_dir
            .as_deref()
            .and_then(|root| skills_under_root(spec, root))
            .unwrap_or_else(|| cache.resolve_rel(spec.skills_dir)),
    };
    let installed = skills_override.is_some()
        || env_dir.as_deref().is_some_and(|dir| cache.exists(dir))
        || spec
            .detect_dirs
            .iter()
            .any(|rel| cache.any_candidate_exists(rel));
    let project_skills_dir = settings
        .project_skills_dirs
        .get(&key)
        .cloned()
        .or_else(|| spec.project_skills_dir.map(str::to_owned));
    let also_reads = cache.resolve_also_reads(&skills_dir, spec.extra_scan_dirs);
    let prompt = resolve_prompt(spec, skills_override.map(PathBuf::as_path), cache);

    Agent {
        icon: key.clone(),
        badge: None,
        enabled: !settings.disabled.contains(&key),
        key,
        name: spec.name.to_owned(),
        category: spec.category,
        installed,
        custom: false,
        skills_dir,
        project_skills_dir,
        also_reads,
        nested: spec.nested,
        prompt,
    }
}

fn resolve_custom(custom: &CustomAgent, settings: &AgentSettings) -> Agent {
    let skills_dir = settings
        .skills_dirs
        .get(&custom.key)
        .cloned()
        .unwrap_or_else(|| custom.skills_dir.clone());
    let project_skills_dir = settings
        .project_skills_dirs
        .get(&custom.key)
        .cloned()
        .or_else(|| custom.project_skills_dir.clone());

    Agent {
        icon: custom.icon.clone().unwrap_or_else(|| custom.key.clone()),
        badge: None,
        enabled: !settings.disabled.contains(&custom.key),
        key: custom.key.clone(),
        name: custom.name.clone(),
        category: Category::Coding,
        installed: true,
        custom: true,
        skills_dir,
        project_skills_dir,
        also_reads: Vec::new(),
        nested: false,
        prompt: Err(NoPrompt::Custom),
    }
}

pub(crate) fn env_root(spec: &Spec, env: &Environment) -> Option<PathBuf> {
    let GlobalPrompt::File(prompt_spec) = spec.prompt else {
        return None;
    };
    let var = prompt_spec.env_var?;
    env.vars.get(var).filter(|dir| dir.is_absolute()).cloned()
}

pub(crate) fn skills_under_root(spec: &Spec, root: &Path) -> Option<PathBuf> {
    let GlobalPrompt::File(prompt_spec) = spec.prompt else {
        return None;
    };
    let suffix = if prompt_spec.root.is_empty() {
        spec.skills_dir
    } else {
        spec.skills_dir
            .strip_prefix(prompt_spec.root)?
            .strip_prefix('/')?
    };
    Some(root.join(suffix))
}

pub(crate) fn prompt_under_root(
    spec: &Spec,
    root: &Path,
    home: &Path,
) -> Result<PromptFile, NoPrompt> {
    let prompt_spec = match spec.prompt {
        GlobalPrompt::File(prompt_spec) => prompt_spec,
        GlobalPrompt::None(reason) => return Err(reason),
    };
    let path = root.join(prompt_spec.file);
    let override_path = prompt_spec
        .override_file
        .map(|name| path.with_file_name(name));
    let also_reads = prompt_spec
        .also_reads
        .iter()
        .map(|rel| {
            if !prompt_spec.root.is_empty()
                && let Some(suffix) = rel
                    .strip_prefix(prompt_spec.root)
                    .and_then(|rest| rest.strip_prefix('/'))
            {
                root.join(suffix)
            } else {
                home.join(rel)
            }
        })
        .collect();

    Ok(PromptFile {
        path,
        char_limit: prompt_spec.char_limit,
        override_path,
        also_reads,
    })
}

fn resolve_prompt(
    spec: &Spec,
    skills_override: Option<&Path>,
    cache: &mut ProbeCache<'_>,
) -> Result<PromptFile, NoPrompt> {
    let prompt_spec = match spec.prompt {
        GlobalPrompt::File(prompt_spec) => prompt_spec,
        GlobalPrompt::None(reason) => return Err(reason),
    };

    let root = prompt_root(spec, prompt_spec, skills_override, cache);
    prompt_under_root(spec, &root, &cache.env.home)
}

fn prompt_root(
    spec: &Spec,
    prompt_spec: GlobalPromptSpec,
    skills_override: Option<&Path>,
    cache: &mut ProbeCache<'_>,
) -> PathBuf {
    let from_env = prompt_spec
        .env_var
        .and_then(|var| cache.env.vars.get(var))
        .filter(|dir| dir.is_absolute())
        .cloned();
    if let Some(dir) =
        from_env.or_else(|| moved_root(spec, prompt_spec, skills_override, cache.env))
    {
        return dir;
    }
    if prompt_spec.root.is_empty() {
        return cache.env.home.clone();
    }
    cache.resolve_rel(prompt_spec.root)
}

pub(crate) fn moved_root(
    spec: &Spec,
    prompt_spec: GlobalPromptSpec,
    skills_override: Option<&Path>,
    env: &Environment,
) -> Option<PathBuf> {
    let skills_dir = skills_override?;
    if is_shared_skills_dir(skills_dir, env)
        || !skills_dir.ends_with("skills")
        || spec.skills_dir.strip_suffix("/skills") != Some(prompt_spec.root)
    {
        return None;
    }
    skills_dir.parent().map(Path::to_path_buf)
}

fn is_shared_skills_dir(skills_dir: &Path, env: &Environment) -> bool {
    if let Ok(rel) = skills_dir.strip_prefix(&env.home)
        && specs::all().any(|other| Path::new(other.skills_dir) == rel)
    {
        return true;
    }
    if let Some(config_dir) = &env.config_dir
        && let Ok(rel) = skills_dir.strip_prefix(config_dir)
        && specs::all().any(|other| {
            other
                .skills_dir
                .strip_prefix(".config/")
                .is_some_and(|suffix| Path::new(suffix) == rel)
        })
    {
        return true;
    }
    false
}

/// Per-call filesystem probe cache so each candidate path incurs at most one metadata call.
pub(crate) struct ProbeCache<'a> {
    env: &'a Environment,
    exists: HashMap<PathBuf, bool>,
    real: HashMap<PathBuf, PathBuf>,
}

impl<'a> ProbeCache<'a> {
    fn new(env: &'a Environment) -> Self {
        Self {
            env,
            exists: HashMap::with_capacity(specs::COUNT + 16),
            real: HashMap::new(),
        }
    }

    pub(crate) fn exists(&mut self, path: &Path) -> bool {
        if let Some(&hit) = self.exists.get(path) {
            return hit;
        }
        let present = fs::metadata(path).is_ok();
        self.exists.insert(path.to_path_buf(), present);
        present
    }

    pub(crate) fn real(&mut self, path: &Path) -> PathBuf {
        if let Some(hit) = self.real.get(path) {
            return hit.clone();
        }
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.real.insert(path.to_path_buf(), canonical.clone());
        canonical
    }

    fn config_fallback(&self, rel: &str, default: &Path) -> Option<PathBuf> {
        let suffix = rel.strip_prefix(".config/")?;
        let alt = self.env.config_dir.as_ref()?.join(suffix);
        (alt != default).then_some(alt)
    }

    pub(crate) fn resolve_rel(&mut self, rel: &str) -> PathBuf {
        let default = self.env.home.join(rel);
        let Some(alt) = self.config_fallback(rel, &default) else {
            return default;
        };
        if self.exists(&default) {
            return default;
        }
        if self.exists(&alt) {
            return alt;
        }
        default
    }

    fn any_candidate_exists(&mut self, rel: &str) -> bool {
        let default = self.env.home.join(rel);
        if self.exists(&default) {
            return true;
        }
        self.config_fallback(rel, &default)
            .is_some_and(|alt| self.exists(&alt))
    }

    pub(crate) fn resolve_also_reads(
        &mut self,
        skills_dir: &Path,
        extra_scan_dirs: &[&str],
    ) -> Vec<PathBuf> {
        if extra_scan_dirs.is_empty() {
            return Vec::new();
        }
        let mut candidates = Vec::new();
        for rel in extra_scan_dirs {
            let default = self.env.home.join(rel);
            let alt = self.config_fallback(rel, &default);
            if self.exists(&default) {
                candidates.push(default);
            }
            if let Some(alt) = alt
                && self.exists(&alt)
            {
                candidates.push(alt);
            }
        }
        if candidates.is_empty() {
            return candidates;
        }
        let mut seen = vec![self.real(skills_dir)];
        candidates.retain(|dir| {
            let real = self.real(dir);
            if seen.contains(&real) {
                false
            } else {
                seen.push(real);
                true
            }
        });
        candidates
    }
}
