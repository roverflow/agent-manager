use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use am_library::{Catalog, Manifest, SkillName};
use am_storage::{Occupant, Tree, occupant, par_map, write_atomic};
use serde::{Deserialize, Serialize};

use crate::{Backup, Choice, Error, Result, Synced, merge::View};

const PENDING: &str = "refs/agent-manager/pending/";
pub(crate) const PENDING_QUERY: [&str; 3] = [
    "for-each-ref",
    "--format=%(refname:strip=3) %(objectname)",
    PENDING,
];
pub(crate) const UNTRACKED_QUERY: [&str; 7] = [
    "ls-files",
    "--others",
    "-z",
    "--",
    crate::CONTENT[0],
    crate::CONTENT[1],
    crate::CONTENT[2],
];

pub(crate) enum Action<'a> {
    Merge,
    Restore,
    Resolve(&'a SkillName, Choice),
}

#[derive(Serialize, Deserialize)]
struct Transaction {
    before: Option<String>,
    source: String,
    merge: bool,
    fast_forward: bool,
    paths: BTreeMap<String, Option<String>>,
    catalog: Catalog,
    pending: Vec<SkillName>,
    resolved: Option<SkillName>,
}

fn pending_ref(name: &SkillName) -> String {
    use std::fmt::Write;
    let mut path = PENDING.to_owned();
    for (i, b) in name.as_str().bytes().enumerate() {
        if i == 64 {
            path.push('/');
        }
        write!(path, "{b:02x}").ok();
    }
    path.push('-');
    path
}

impl Backup<'_> {
    pub(super) fn revision(&self, rev: &str) -> Result<Option<String>> {
        self.git.optional(&["rev-parse", "-q", "--verify", rev])
    }

    pub(super) fn pending(&self) -> Result<BTreeMap<SkillName, String>> {
        Self::parse_pending(&self.git.run(&PENDING_QUERY)?)
    }

    pub(super) fn parse_pending(refs: &str) -> Result<BTreeMap<SkillName, String>> {
        refs.lines()
            .map(|line| {
                let (key, id) = line.split_once(' ').ok_or(Error::InvalidOutput)?;
                let key = key.trim_end_matches('-').replace('/', "");
                let bytes = key
                    .as_bytes()
                    .chunks(2)
                    .map(|part| {
                        let text = std::str::from_utf8(part).map_err(|_| Error::InvalidOutput)?;
                        u8::from_str_radix(text, 16).map_err(|_| Error::InvalidOutput)
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok((
                    SkillName::new(String::from_utf8(bytes).map_err(|_| Error::InvalidOutput)?)?,
                    id.to_owned(),
                ))
            })
            .collect()
    }

    /// The paths in this output of `git ls-files -z` that belong in a backup.
    pub(super) fn listed(&self, changed: &str) -> Result<Vec<String>> {
        let mut paths = Vec::new();
        for path in changed.split_terminator('\0') {
            let Some((name, _)) = path
                .strip_prefix("skills/")
                .and_then(|rest| rest.split_once('/'))
            else {
                if matches!(occupant(&self.git.dir.join(path))?, Occupant::Link(_)) {
                    return Err(Error::InvalidTree(path.into()));
                }
                if matches!(path, "library.json" | "prompts.json") {
                    paths.push(path.to_owned());
                }
                continue;
            };
            if SkillName::new(name).is_err()
                || path.split('/').any(|part| {
                    matches!(part, ".DS_Store" | "Thumbs.db" | "__pycache__" | ".git")
                        || part.ends_with(".pyc")
                })
            {
                continue;
            }
            if path.ends_with('/') {
                let nested = Tree::read(&self.git.dir.join(path))?;
                paths.extend(
                    nested
                        .entries
                        .into_iter()
                        .map(|entry| format!("{path}{}", entry.path)),
                );
            } else {
                paths.push(path.to_owned());
            }
        }
        Ok(paths)
    }

    fn stage(&self) -> Result<String> {
        let mut query = vec!["ls-files", "--others", "--modified", "-z", "--"];
        query.extend(crate::CONTENT);
        let paths = self.listed(&self.git.run(&query)?)?;
        if !paths.is_empty() {
            self.git.update_index(&paths)?;
        }
        self.git.run(&["write-tree"])
    }

    pub(super) fn save_locked(&self, message: &str) -> Result<Option<String>> {
        let tree = self.stage()?;
        if let Some(previous) = self.revision("HEAD^{tree}")? {
            if previous == tree {
                return Ok(None);
            }
        } else if self.git.run(&["ls-tree", &tree])?.is_empty() {
            return Ok(None);
        }
        let head = self.revision("HEAD")?;
        self.commit(&tree, head.as_deref(), None, message).map(Some)
    }

    fn commit(
        &self,
        tree: &str,
        head: Option<&str>,
        other: Option<&str>,
        message: &str,
    ) -> Result<String> {
        let mut args = vec!["commit-tree", tree, "-m", message];
        for parent in head.into_iter().chain(other) {
            args.extend(["-p", parent]);
        }
        let id = self.git.commit(&args)?;
        self.git.run(&["update-ref", "HEAD", &id])?;
        Ok(id)
    }

    fn journal(&self) -> PathBuf {
        self.git.dir.join(".git/agent-manager.json")
    }

    pub(super) fn apply(&self, action: Action<'_>, source: Option<&str>) -> Result<Synced> {
        let _prompts = super::lock_file(&self.git.dir.join("prompts.lock"))?;
        let mut result = Synced::default();
        let transaction = self.library.exclusively(|catalog| -> Result<_> {
            self.save_locked("Save library")?;
            let before = self.revision("HEAD")?;
            let merge = matches!(action, Action::Merge);
            if merge && source == before.as_deref() {
                return Ok(None);
            }
            let read = |rev: Option<&str>| -> Result<View> {
                rev.map(|id| View::read(&self.git, id))
                    .transpose()
                    .map(Option::unwrap_or_default)
            };
            let local = read(before.as_deref())?;
            let remote = read(source)?;
            if merge && let Some(head) = &before {
                local.check_changed(&self.git, head, &remote)?;
            }
            let Some(source) = source else {
                result.sent = local.changed(&remote);
                return Ok(None);
            };
            remote.check_changed(&self.git, source, &local)?;
            let mut resolved = None;
            let mut fast_forward = false;
            let (next, paths) = match action {
                Action::Merge => {
                    let base = match &before {
                        Some(id) => self.git.optional(&["merge-base", id, source])?,
                        None => None,
                    };
                    if base.as_deref() == Some(source) {
                        result.sent = local.changed(&remote);
                        return Ok(None);
                    }
                    fast_forward = base == before;
                    let (next, conflicts) = if fast_forward {
                        (remote.clone(), vec![])
                    } else {
                        local.merge(&read(base.as_deref())?, &remote)
                    };
                    result.conflicts = conflicts;
                    result.sent = remote.changed(&next);
                    result.received = local.changed(&next);
                    let paths = local.changes(&next);
                    (next, paths)
                }
                Action::Restore => {
                    let paths = local.changes(&remote);
                    (remote, paths)
                }
                Action::Resolve(key, choice) => {
                    resolved = Some(key.clone());
                    local.resolve(&remote, key, choice)?
                }
            };
            next.validate()?;
            let transaction = Transaction {
                before,
                source: source.to_owned(),
                merge,
                fast_forward,
                paths,
                catalog: next.catalog,
                pending: result.conflicts.clone(),
                resolved,
            };
            self.extract(&transaction)?;
            write_atomic(&self.journal(), &serde_json::to_vec(&transaction)?)?;
            self.install(&transaction, catalog)?;
            Ok(Some(transaction))
        })?;
        if let Some(t) = transaction {
            self.finish(&t)?;
        }
        Ok(result)
    }

    fn extract(&self, t: &Transaction) -> Result<()> {
        let draft = self.git.dir.join(".git/incoming");
        if draft.try_exists()? {
            fs::remove_dir_all(&draft)?;
        }
        let mut paths = Vec::new();
        for path in t.paths.values().flatten() {
            paths.extend(path.as_bytes());
            paths.push(0);
        }
        if paths.is_empty() {
            return Ok(());
        }
        fs::create_dir(&draft)?;
        fs::write(self.git.dir.join(".git/paths"), paths)?;
        self.git.run(&[
            "--literal-pathspecs",
            "--work-tree=.git/incoming",
            "restore",
            "--source",
            &t.source,
            "--worktree",
            "--overlay",
            "--pathspec-from-file=../paths",
            "--pathspec-file-nul",
        ])?;
        let folders: Vec<_> = t
            .paths
            .values()
            .flatten()
            .filter(|path| path.starts_with("skills/"))
            .collect();
        for manifest in par_map(&folders, |path| Manifest::read(&draft.join(path))) {
            manifest?;
        }
        Ok(())
    }

    fn install(&self, t: &Transaction, catalog: &mut Catalog) -> Result<()> {
        for key in &t.pending {
            self.git
                .run(&["update-ref", &pending_ref(key), &t.source])?;
        }
        let draft = self.git.dir.join(".git/incoming");
        let skills = self.library.skills_dir();
        if !matches!(occupant(&skills)?, Occupant::Absent | Occupant::Dir) {
            return Err(Error::InvalidTree("skills".into()));
        }
        fs::create_dir_all(&skills)?;
        let changes: Vec<_> = t.paths.iter().collect();
        let moves = par_map(&changes, |(dest, source)| -> Result<()> {
            let from = source.as_ref().map(|path| draft.join(path));
            if let Some(path) = &from
                && !path.try_exists()?
            {
                return Ok(());
            }
            let to = self.git.dir.join(dest);
            if occupant(&to)? != Occupant::Absent {
                self.library.trash().take(&to)?;
            }
            if let Some(path) = from {
                fs::rename(path, to)?;
            }
            Ok(())
        });
        for result in moves {
            result?;
        }
        catalog.clone_from(&t.catalog);
        Ok(())
    }

    fn finish(&self, t: &Transaction) -> Result<()> {
        self.library.edit(|_| -> Result<()> {
            if self.revision("HEAD")? == t.before {
                if t.merge {
                    let exclusions = crate::CONTENT.map(|path| format!(":!{path}"));
                    let mut args = vec!["reset", "-q", &t.source, "--", "."];
                    args.extend(exclusions.iter().map(String::as_str));
                    self.git.run(&args)?;
                }
                let tree = self.stage()?;
                if t.fast_forward
                    && self
                        .git
                        .run(&["rev-parse", &format!("{}^{{tree}}", t.source)])?
                        == tree
                {
                    self.git.run(&["update-ref", "HEAD", &t.source])?;
                } else {
                    let message = if t.merge {
                        "Merge libraries"
                    } else if t.resolved.is_some() {
                        "Resolve skill conflict"
                    } else {
                        "Restore library"
                    };
                    self.commit(
                        &tree,
                        t.before.as_deref(),
                        t.merge.then_some(t.source.as_str()),
                        message,
                    )?;
                }
            }
            if let Some(key) = &t.resolved {
                self.git.run(&["update-ref", "-d", &pending_ref(key)])?;
            }
            fs::remove_file(self.journal())?;
            Ok(())
        })
    }

    pub(super) fn recover(&self) -> Result<()> {
        if !self.journal().try_exists()? {
            return Ok(());
        }
        let _prompts = super::lock_file(&self.git.dir.join("prompts.lock"))?;
        let mut t: Transaction = serde_json::from_slice(&fs::read(self.journal())?)?;
        if self.revision("HEAD")? == t.before {
            let base = t
                .before
                .as_deref()
                .map(|id| View::read(&self.git, id))
                .transpose()?
                .unwrap_or_default();
            self.library.exclusively(|catalog| {
                t.catalog = View::merge_catalog(base.catalog, catalog, &t.catalog)?;
                self.install(&t, catalog)
            })?;
        }
        self.finish(&t)
    }
}
