use std::fs::{self, File};
use std::path::{Path, PathBuf};

use am_storage::{Digest, write_atomic};

use crate::cancel::Cancel;
use crate::error::{Error, Result, io_error};
use crate::git::{Git, REMOTE};

const TIP: &str = "refs/am/tip";
const FILTER: &str = "--filter=blob:none";

/// The cache of one remote: a bare, blobless, shallow repository that only one thread or
/// process uses at a time. It is unlocked when dropped.
pub(crate) struct Repo<'a> {
    git: &'a Git,
    dir: PathBuf,
    /// Whether nothing was ever fetched into it.
    empty: bool,
    _lock: File,
}

/// A branch, tag or the default branch, and the commit the remote has for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tip {
    pub(crate) refname: String,
    pub(crate) commit: String,
}

/// Every branch and tag of a remote, with the commit each points at.
#[derive(Debug, Default)]
pub(crate) struct Refs {
    pub(crate) heads: Vec<Tip>,
    pub(crate) tags: Vec<Tip>,
}

impl<'a> Repo<'a> {
    /// Locks the cache of `url`, creating it when needed. Spellings that differ only by a
    /// trailing `/` or `.git` share one.
    pub(crate) fn open(git: &'a Git, cache_dir: &Path, url: &str, cancel: &Cancel) -> Result<Self> {
        let repos = cache_dir.join("repos");
        fs::create_dir_all(&repos).map_err(|e| io_error("create", repos.clone(), e))?;
        let key = url.trim_end_matches('/');
        let key = key.strip_suffix(".git").unwrap_or(key);
        let digest = Digest::of(key.as_bytes());
        let slot = &digest.as_str()[..24];
        let dir = repos.join(slot);
        let lock_path = repos.join(format!("{slot}.lock"));
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .map_err(|e| io_error("open", lock_path.clone(), e))?;
        lock.lock().map_err(|e| io_error("lock", lock_path, e))?;
        let ready = dir.join("agent-manager");
        let repo = Self {
            git,
            dir,
            empty: !ready.is_file(),
            _lock: lock,
        };
        if repo.empty {
            repo.create(url, cancel)?;
            write_atomic(&ready, url.as_bytes())?;
        }
        Ok(repo)
    }

    fn create(&self, url: &str, cancel: &Cancel) -> Result<()> {
        let dir = self.dir.to_string_lossy();
        self.git
            .call(None, &["init", "--quiet", "--bare", &dir])
            .run(cancel)?;
        for (key, value) in [
            ("remote.origin.url", url),
            ("remote.origin.promisor", "true"),
            ("remote.origin.partialclonefilter", "blob:none"),
        ] {
            self.call(&["config", key, value]).run(cancel)?;
        }
        Ok(())
    }

    pub(crate) fn call(&self, args: &[&str]) -> crate::git::Call<'_> {
        self.git.call(Some(&self.dir), args)
    }

    /// The commit the remote has for a branch or tag, or for its default branch. A branch
    /// wins over a tag of the same name.
    pub(crate) fn tip(&self, branch: Option<&str>, cancel: &Cancel) -> Result<Tip> {
        let wanted: Vec<String> = match branch {
            None => vec!["HEAD".to_owned()],
            Some(name) => vec![format!("refs/heads/{name}"), format!("refs/tags/{name}")],
        };
        let mut args = vec!["ls-remote", "origin"];
        args.extend(wanted.iter().map(String::as_str));
        let listed = self.call(&args).limit(REMOTE).run(cancel)?;
        let listed = parse_ls_remote(&String::from_utf8_lossy(&listed));
        wanted
            .iter()
            .find_map(|name| listed.iter().find(|tip| tip.refname == *name).cloned())
            .ok_or_else(|| Error::NoRef(branch.unwrap_or("HEAD").to_owned()))
    }

    /// Every branch and tag on the remote.
    pub(crate) fn refs(&self, cancel: &Cancel) -> Result<Refs> {
        let listed = self
            .call(&["ls-remote", "--heads", "--tags", "origin"])
            .limit(REMOTE)
            .run(cancel)?;
        let mut refs = Refs::default();
        for tip in parse_ls_remote(&String::from_utf8_lossy(&listed)) {
            if let Some(name) = tip.refname.strip_prefix("refs/heads/") {
                refs.heads.push(Tip {
                    refname: name.to_owned(),
                    commit: tip.commit,
                });
            } else if let Some(name) = tip.refname.strip_prefix("refs/tags/") {
                refs.tags.push(Tip {
                    refname: name.to_owned(),
                    commit: tip.commit,
                });
            }
        }
        Ok(refs)
    }

    /// Makes sure the commit at `tip` is here, with its folders but without file contents,
    /// and returns its id. Asks the remote only when it is not here yet.
    pub(crate) fn fetch_tip(&self, tip: &Tip, cancel: &Cancel) -> Result<String> {
        let here = self.resolve(&[format!("{}^{{commit}}", tip.commit)], cancel)?;
        if let Some(Some(commit)) = here.into_iter().next() {
            return Ok(commit);
        }
        self.fetch_ref(&tip.refname, cancel)
    }

    /// The newest commit of the default branch, with its folders but without file contents.
    /// The first time, that takes one request instead of two.
    pub(crate) fn fetch_head(&self, cancel: &Cancel) -> Result<String> {
        if self.empty {
            return self.fetch_ref("HEAD", cancel);
        }
        self.fetch_tip(&self.tip(None, cancel)?, cancel)
    }

    fn fetch_ref(&self, refname: &str, cancel: &Cancel) -> Result<String> {
        let spec = format!("+{refname}:{TIP}");
        self.call(&[
            "fetch",
            "--quiet",
            "--no-tags",
            "--depth=1",
            FILTER,
            "origin",
            &spec,
        ])
        .limit(REMOTE)
        .run(cancel)?;
        let commit = self.call(&["rev-parse", "--verify", &format!("{TIP}^{{commit}}")]);
        Ok(String::from_utf8_lossy(&commit.run(cancel)?)
            .trim()
            .to_owned())
    }

    /// Fetches commits by their id, all in one request. Fails when the remote refuses one.
    pub(crate) fn fetch_commits(&self, commits: &[&str], cancel: &Cancel) -> Result<()> {
        let mut args = vec![
            "fetch",
            "--quiet",
            "--no-tags",
            "--depth=1",
            FILTER,
            "origin",
        ];
        args.extend(commits);
        self.call(&args).limit(REMOTE).run(cancel).map(drop)
    }

    /// The object each revision expression names, such as `<commit>:<folder>`, or `None`
    /// when it is not here. Never asks the remote.
    pub(crate) fn resolve(&self, revs: &[String], cancel: &Cancel) -> Result<Vec<Option<String>>> {
        let mut input = Vec::new();
        for rev in revs {
            input.extend_from_slice(rev.as_bytes());
            input.push(b'\n');
        }
        let output = self
            .call(&["cat-file", "--batch-check=%(objectname)"])
            .env("GIT_NO_LAZY_FETCH", "1")
            .input(input)
            .run(cancel)?;
        let output = String::from_utf8_lossy(&output);
        Ok(output
            .lines()
            .map(|line| (!line.ends_with(" missing")).then(|| line.to_owned()))
            .collect())
    }

    /// The paths of all files under `subpath` of a commit, relative to `subpath`.
    pub(crate) fn files(
        &self,
        commit: &str,
        subpath: &str,
        cancel: &Cancel,
    ) -> Result<Vec<String>> {
        let tree = format!("{commit}:{subpath}");
        let output = self
            .call(&["ls-tree", "-r", "-z", "--name-only", &tree])
            .output(cancel)?;
        if !output.success {
            if output.stderr.contains("Not a valid object name")
                || output.stderr.contains("not a tree")
            {
                return Err(Error::NoPath(subpath.to_owned()));
            }
            return Err(Error::Git {
                command: "ls-tree".to_owned(),
                message: output.stderr,
            });
        }
        Ok(output
            .stdout
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
            .filter_map(|path| std::str::from_utf8(path).ok().map(str::to_owned))
            .collect())
    }

    /// Writes the folders `dirs` of a commit, and only them, into the empty folder `to`.
    /// The missing file contents come in one request.
    pub(crate) fn check_out(
        &self,
        commit: &str,
        dirs: &[String],
        to: &Path,
        cancel: &Cancel,
    ) -> Result<()> {
        let mut patterns = String::new();
        for dir in dirs {
            if dir.is_empty() {
                patterns.push_str("/*\n");
            } else {
                patterns.push('/');
                patterns.push_str(&escape_pattern(dir));
                patterns.push_str("/\n");
            }
        }
        write_atomic(&self.dir.join("info/sparse-checkout"), patterns.as_bytes())?;
        let index = to.with_extension("index");
        let work_tree = format!("--work-tree={}", to.display());
        let result = self
            .call(&[
                "-c",
                "core.sparseCheckout=true",
                "-c",
                "core.sparseCheckoutCone=false",
                &work_tree,
                "read-tree",
                "-u",
                "--reset",
                commit,
            ])
            .env("GIT_INDEX_FILE", &index)
            .limit(REMOTE)
            .run(cancel);
        let removed = match fs::remove_file(&index) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(io_error("remove", index, error))
            }
            _ => Ok(()),
        };
        result?;
        removed
    }
}

fn parse_ls_remote(text: &str) -> Vec<Tip> {
    let mut tips: Vec<Tip> = Vec::new();
    for line in text.lines() {
        let Some((commit, refname)) = line.split_once('\t') else {
            continue;
        };
        if let Some(tag) = refname.strip_suffix("^{}") {
            if let Some(tip) = tips.iter_mut().find(|tip| tip.refname == tag) {
                tip.commit = commit.to_owned();
            } else {
                tips.push(Tip {
                    refname: tag.to_owned(),
                    commit: commit.to_owned(),
                });
            }
        } else if !tips.iter().any(|tip| tip.refname == refname) {
            tips.push(Tip {
                refname: refname.to_owned(),
                commit: commit.to_owned(),
            });
        }
    }
    tips
}

fn escape_pattern(path: &str) -> String {
    let mut escaped = String::with_capacity(path.len());
    for c in path.chars() {
        if matches!(c, '\\' | '*' | '?' | '[' | ']' | '!' | '#' | ' ') {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_annotated_tag_means_the_commit_it_points_at() {
        let tips =
            parse_ls_remote("aaa\trefs/tags/v1\nccc\trefs/heads/main\nbbb\trefs/tags/v1^{}\n");
        assert_eq!(
            tips,
            [
                Tip {
                    refname: "refs/tags/v1".to_owned(),
                    commit: "bbb".to_owned()
                },
                Tip {
                    refname: "refs/heads/main".to_owned(),
                    commit: "ccc".to_owned()
                },
            ]
        );
    }
}
