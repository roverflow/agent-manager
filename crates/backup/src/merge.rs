use std::collections::{BTreeMap, BTreeSet};

use am_library::{Catalog, Record, SkillName};

use crate::{Choice, Error, Result, git::Git};

#[derive(Default, Clone)]
pub(crate) struct View {
    pub(super) catalog: Catalog,
    skills: BTreeMap<SkillName, String>,
    prompt: Option<String>,
}

type Changes = BTreeMap<String, Option<String>>;

impl View {
    pub(super) fn merge_catalog(
        base: Catalog,
        current: &Catalog,
        planned: &Catalog,
    ) -> Result<Catalog> {
        if *current == base || current == planned {
            return Ok(planned.clone());
        }
        let view = |catalog| Self {
            catalog,
            ..Self::default()
        };
        let (next, _) = view(current.clone()).merge(&view(base), &view(planned.clone()));
        next.validate()?;
        Ok(next.catalog)
    }

    pub(super) fn read(git: &Git, commit: &str) -> Result<Self> {
        let mut view = Self::default();
        for entry in git.run(&["ls-tree", "-z", commit])?.split_terminator('\0') {
            let (mode, id, path) = entry_parts(entry)?;
            match path {
                "skills" if mode == "040000" => {
                    let children = git.run(&["ls-tree", "-z", id])?;
                    for child in children.split_terminator('\0') {
                        let (kind, tree, name) = entry_parts(child)?;
                        if kind != "040000" {
                            return Err(Error::InvalidTree(format!("skills/{name}")));
                        }
                        view.skills.insert(SkillName::new(name)?, tree.into());
                    }
                }
                _ if mode == "120000" => {
                    return Err(Error::InvalidTree(path.into()));
                }
                "library.json" if mode != "040000" => {
                    view.catalog = serde_json::from_str(&git.run(&["cat-file", "blob", id])?)?
                }
                "prompts.json" if mode != "040000" => {
                    serde_json::from_str::<serde_json::Value>(
                        &git.run(&["cat-file", "blob", id])?,
                    )?;
                    view.prompt = Some(id.into());
                }
                _ if crate::CONTENT
                    .iter()
                    .any(|key| path.eq_ignore_ascii_case(key)) =>
                {
                    return Err(Error::InvalidTree(path.into()));
                }
                _ => {}
            }
        }
        view.validate()?;
        Ok(view)
    }

    pub(super) fn check_changed(&self, git: &Git, source: &str, local: &Self) -> Result<()> {
        let paths: Vec<_> = self
            .skills
            .iter()
            .filter(|(name, id)| local.skills.get(name) != Some(id))
            .map(|(name, _)| format!("skills/{name}"))
            .collect();
        for group in paths.chunks(128) {
            let mut args = vec!["--literal-pathspecs", "ls-tree", "-rtz", source, "--"];
            args.extend(group.iter().map(String::as_str));
            let mut seen = BTreeMap::new();
            let mut links = BTreeMap::new();
            let listing = git.run(&args)?;
            for entry in listing.split_terminator('\0') {
                let (mode, id, path) = entry_parts(entry)?;
                if let Some(other) = seen.insert(path.to_lowercase(), path) {
                    return Err(Error::InvalidTree(format!("{other} and {path}")));
                }
                if mode == "120000" {
                    let target = git.run(&["cat-file", "blob", id])?;
                    if target.is_empty()
                        || target.starts_with('/')
                        || target.contains(['\\', ':'])
                        || target.contains(char::is_control)
                    {
                        return Err(Error::InvalidTree(path.into()));
                    }
                    links.insert(path.to_lowercase(), target.to_lowercase());
                }
            }
            for (path, target) in &links {
                if !within_skill(path, target, &links) {
                    return Err(Error::InvalidTree(seen[path].into()));
                }
            }
        }
        Ok(())
    }

    pub(super) fn validate(&self) -> Result<()> {
        let mut names = BTreeMap::new();
        for name in self.skills.keys().chain(self.catalog.skills.keys()) {
            if names
                .insert(name.folded(), name)
                .is_some_and(|other| other != name)
            {
                return Err(Error::InvalidTree(name.to_string()));
            }
        }
        let mut presets = BTreeSet::new();
        for preset in &self.catalog.presets {
            if preset.name.trim().is_empty() || !presets.insert(&preset.name) {
                return Err(am_library::Error::PresetName(preset.name.clone()).into());
            }
        }
        Ok(())
    }

    pub(super) fn changed(&self, other: &Self) -> Vec<SkillName> {
        self.skills
            .keys()
            .chain(other.skills.keys())
            .chain(self.catalog.skills.keys())
            .chain(other.catalog.skills.keys())
            .filter(|key| {
                self.skills.get(*key) != other.skills.get(*key)
                    || self.catalog.skills.get(*key) != other.catalog.skills.get(*key)
            })
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub(super) fn changes(&self, next: &Self) -> Changes {
        let mut paths = delta(&self.skills, &next.skills, |name| format!("skills/{name}"));
        if self.prompt != next.prompt {
            paths.insert(
                "prompts.json".into(),
                next.prompt.as_ref().map(|_| "prompts.json".into()),
            );
        }
        paths
    }

    pub(super) fn merge(&self, base: &Self, remote: &Self) -> (Self, Vec<SkillName>) {
        let mut next = self.clone();
        let mut conflicts = Vec::new();
        for key in self.changed(remote) {
            let b = base.skills.get(&key);
            let l = self.skills.get(&key);
            let r = remote.skills.get(&key);
            if l != r && l != b && r != b && l.is_some() && r.is_some() {
                conflicts.push(key.clone());
            }
            let old = base.catalog.skills.get(&key);
            let left = self.catalog.skills.get(&key);
            let right = remote.catalog.skills.get(&key);
            let (folder, record) = if l.is_none() && left.is_none() && (r, right) != (b, old) {
                (r, right.cloned())
            } else if r.is_none() && right.is_none() && (l, left) != (b, old) {
                (l, left.cloned())
            } else {
                (choose(b, l, r), merge_record(old, left, right))
            };
            set(&mut next.skills, key.clone(), folder.cloned());
            set(&mut next.catalog.skills, key, record);
        }
        next.prompt = choose(
            base.prompt.as_ref(),
            self.prompt.as_ref(),
            remote.prompt.as_ref(),
        )
        .cloned();
        if self.catalog.presets == base.catalog.presets {
            next.catalog.presets.clone_from(&remote.catalog.presets);
        } else if remote.catalog.presets != base.catalog.presets {
            let mut seen = BTreeSet::new();
            next.catalog.presets = self
                .catalog
                .presets
                .iter()
                .chain(&remote.catalog.presets)
                .filter(|p| seen.insert(&p.name))
                .filter_map(|p| {
                    choose(
                        base.catalog.preset(&p.name),
                        self.catalog.preset(&p.name),
                        remote.catalog.preset(&p.name),
                    )
                    .cloned()
                })
                .collect();
        }
        (next, conflicts)
    }

    pub(super) fn resolve(
        &self,
        remote: &Self,
        key: &SkillName,
        choice: Choice,
    ) -> Result<(Self, Changes)> {
        let mut next = self.clone();
        if choice == Choice::Ours {
            return Ok((next, Changes::new()));
        }
        let target = if choice == Choice::Both {
            let taken: BTreeSet<_> = self
                .skills
                .keys()
                .chain(self.catalog.skills.keys())
                .map(SkillName::folded)
                .collect();
            (2..)
                .find_map(|i| {
                    let suffix = format!("-{i}");
                    let mut stem = key.as_str().to_owned();
                    while stem.len() + suffix.len() > 128 {
                        stem.pop();
                    }
                    SkillName::new(stem + &suffix)
                        .ok()
                        .filter(|name| !taken.contains(&name.folded()))
                })
                .ok_or_else(|| Error::InvalidTree(key.to_string()))?
        } else {
            key.clone()
        };
        let folder = remote
            .skills
            .get(key)
            .ok_or_else(|| Error::NoConflict(key.clone()))?;
        next.skills.insert(target.clone(), folder.clone());
        if choice == Choice::Both {
            set(
                &mut next.catalog.skills,
                target.clone(),
                remote.catalog.skills.get(key).cloned(),
            );
        } else if let Some(record) = remote.catalog.skills.get(key) {
            let local = next.catalog.skills.entry(target.clone()).or_default();
            local.source.clone_from(&record.source);
            local.updated_at = record.updated_at;
        }
        let changes = [(format!("skills/{target}"), Some(format!("skills/{key}")))].into();
        Ok((next, changes))
    }
}

fn within_skill(path: &str, target: &str, links: &BTreeMap<String, String>) -> bool {
    let mut resolved: Vec<_> = path.split('/').collect();
    resolved.pop();
    let mut rest: Vec<_> = target.split('/').rev().collect();
    let mut hops = 0;
    while let Some(part) = rest.pop() {
        match part {
            "" | "." => {}
            ".." if resolved.len() <= 2 => return false,
            ".." => {
                resolved.pop();
            }
            ".git" => return false,
            _ => {
                resolved.push(part);
                if let Some(next) = links.get(&resolved.join("/")) {
                    hops += 1;
                    if hops > 40 {
                        return false;
                    }
                    resolved.pop();
                    rest.extend(next.split('/').rev());
                }
            }
        }
    }
    true
}

fn entry_parts(entry: &str) -> Result<(&str, &str, &str)> {
    let (header, path) = entry.split_once('\t').ok_or(Error::InvalidOutput)?;
    let (mode, object) = header.split_once(' ').ok_or(Error::InvalidOutput)?;
    let (_, id) = object.split_once(' ').ok_or(Error::InvalidOutput)?;
    let leaf = path.rsplit('/').next().ok_or(Error::InvalidOutput)?;
    if !matches!(mode, "040000" | "100644" | "100755" | "120000")
        || leaf.is_empty()
        || leaf.ends_with(['.', ' '])
        || leaf.eq_ignore_ascii_case(".git")
        || leaf.contains(['\\', ':'])
        || leaf.contains(char::is_control)
    {
        return Err(Error::InvalidTree(path.into()));
    }
    Ok((mode, id, path))
}

fn delta<K: Ord>(
    from: &BTreeMap<K, String>,
    to: &BTreeMap<K, String>,
    path: impl Fn(&K) -> String,
) -> Changes {
    from.keys()
        .chain(to.keys())
        .filter(|k| from.get(k) != to.get(k))
        .map(|k| (path(k), to.get(k).map(|_| path(k))))
        .collect()
}

fn set<K: Ord, T>(map: &mut BTreeMap<K, T>, key: K, value: Option<T>) {
    if let Some(value) = value {
        map.insert(key, value);
    } else {
        map.remove(&key);
    }
}

fn choose<'a, T: Eq>(
    base: Option<&T>,
    ours: Option<&'a T>,
    theirs: Option<&'a T>,
) -> Option<&'a T> {
    if ours == base {
        theirs
    } else if theirs == base {
        ours
    } else {
        ours.or(theirs)
    }
}

fn merge_record(
    base: Option<&Record>,
    ours: Option<&Record>,
    theirs: Option<&Record>,
) -> Option<Record> {
    let mut result = choose(base, ours, theirs)?.clone();
    if let (Some(l), Some(r)) = (ours, theirs) {
        let empty = Record::default();
        let b = base.unwrap_or(&empty);
        result.tags = l
            .tags
            .intersection(&r.tags)
            .chain(l.tags.difference(&b.tags))
            .chain(r.tags.difference(&b.tags))
            .cloned()
            .collect();
        if l.note == b.note {
            result.note.clone_from(&r.note);
        }
        if l.source == b.source {
            result.source.clone_from(&r.source);
        }
        result.updated_at = l.updated_at.max(r.updated_at);
    }
    Some(result)
}
