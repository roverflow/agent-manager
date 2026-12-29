//! Repositories and fetchers for tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

use crate::fetch::Fetcher;
use crate::git::Git;
use crate::origin::{Origin, Remote, Within};

/// A repository on disk that the tests fetch from, as a remote would be.
pub(crate) struct Server {
    pub(crate) dir: TempDir,
}

impl Server {
    pub(crate) fn new() -> Self {
        let server = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        server.git(&["init", "--quiet", "--initial-branch=main"]);
        server.git(&["config", "uploadpack.allowFilter", "true"]);
        server
    }

    pub(crate) fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(self.dir.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    pub(crate) fn write(&self, files: &[(&str, &str)]) -> &Self {
        for (path, text) in files {
            let path = self.dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        self
    }

    pub(crate) fn commit(&self) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "--quiet", "--allow-empty", "-m", "change"]);
        self.git(&["rev-parse", "HEAD"])
    }

    pub(crate) fn url(&self) -> String {
        let path = self.dir.path().display().to_string().replace('\\', "/");
        format!("file:///{}", path.trim_start_matches('/'))
    }

    pub(crate) fn origin(&self, within: Within, skill: Option<&str>) -> Origin {
        Origin::Git(Remote {
            url: self.url(),
            within,
            skill: skill.map(str::to_owned),
        })
    }
}

pub(crate) fn top() -> Within {
    Within::Ref {
        branch: None,
        subpath: String::new(),
    }
}

pub(crate) fn skill(name: &str) -> String {
    format!("---\nname: {name}\ndescription: Does {name}\n---\nBody\n")
}

/// A fetcher whose git writes a trace, so that tests can count requests to the server.
pub(crate) struct Traced {
    pub(crate) fetcher: Fetcher,
    trace: PathBuf,
    _dir: TempDir,
}

impl Traced {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let trace = dir.path().join("trace");
        let program = if cfg!(unix) {
            let text = format!(
                "#!/bin/sh\nGIT_TRACE2_EVENT='{}' exec git \"$@\"\n",
                trace.display()
            );
            script(dir.path(), &text)
        } else {
            PathBuf::from("git")
        };
        let cache_dir = dir.path().join("cache");
        let git = Git::new(program, &cache_dir, true);
        Self {
            fetcher: Fetcher { cache_dir, git },
            trace,
            _dir: dir,
        }
    }

    /// How many times the server was asked for something since the last call.
    pub(crate) fn requests(&self) -> usize {
        let text = fs::read_to_string(&self.trace).unwrap_or_default();
        fs::write(&self.trace, "").unwrap();
        text.lines()
            .filter(|line| line.contains("\"event\":\"start\"") && line.contains("upload-pack"))
            .count()
    }
}

/// Writes a program called `git` into `dir`. Another process writes the file that runs, so
/// that no thread of the tests can be holding it open for writing when it starts.
pub(crate) fn script(dir: &Path, text: &str) -> PathBuf {
    let source = dir.join("git.txt");
    let program = dir.join("git");
    fs::write(&source, text).unwrap();
    let copied = Command::new("cp")
        .arg(&source)
        .arg(&program)
        .status()
        .unwrap();
    assert!(copied.success());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    }
    program
}

pub(crate) fn files_in(dir: &Path) -> Vec<String> {
    let tree = am_storage::Tree::read(dir).unwrap();
    tree.entries.into_iter().map(|entry| entry.path).collect()
}
