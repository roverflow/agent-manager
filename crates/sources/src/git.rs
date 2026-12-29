use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crate::cancel::Cancel;
use crate::error::{Error, Result};

/// Network work: listing refs, fetching, checking out with missing files.
pub(crate) const REMOTE: Duration = Duration::from_secs(600);
/// Work that never leaves the machine.
pub(crate) const LOCAL: Duration = Duration::from_secs(60);

/// The user's `git`, run so that it never asks anything, runs nothing from a repository,
/// and speaks only https, http and ssh.
#[derive(Debug, Clone)]
pub(crate) struct Git {
    program: OsString,
    no_hooks: PathBuf,
    allow_file: bool,
}

/// One git command, ready to run.
pub(crate) struct Call<'a> {
    git: &'a Git,
    command: Command,
    name: String,
    input: Option<Vec<u8>>,
    limit: Duration,
}

enum Event {
    Out(io::Result<Vec<u8>>),
    Err(io::Result<Vec<u8>>),
    In(io::Result<()>),
    Cancelled,
}

/// What a finished command printed, and whether it succeeded.
pub(crate) struct Output {
    pub(crate) success: bool,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: String,
}

impl Git {
    pub(crate) fn new(program: impl Into<OsString>, cache_dir: &Path, allow_file: bool) -> Self {
        Self {
            program: program.into(),
            no_hooks: cache_dir.join("no-hooks"),
            allow_file,
        }
    }

    /// Whether local repositories may be fetched, which only tests allow.
    pub(crate) fn allows_file(&self) -> bool {
        self.allow_file
    }

    /// A command on the repository `git_dir`, or on none.
    pub(crate) fn call(&self, git_dir: Option<&Path>, args: &[&str]) -> Call<'_> {
        const CONFIG: [&str; 13] = [
            "protocol.allow=never",
            "protocol.https.allow=always",
            "protocol.http.allow=always",
            "protocol.ssh.allow=always",
            "protocol.ext.allow=never",
            "core.fsmonitor=false",
            "core.autocrlf=false",
            "submodule.recurse=false",
            "fetch.recurseSubmodules=false",
            "maintenance.auto=false",
            "gc.auto=0",
            "credential.interactive=false",
            "advice.detachedHead=false",
        ];
        let mut command = Command::new(&self.program);
        for setting in CONFIG {
            command.args(["-c", setting]);
        }
        let mut hooks = OsString::from("core.hooksPath=");
        hooks.push(&self.no_hooks);
        command.arg("-c").arg(hooks);
        if self.allow_file {
            command.args(["-c", "protocol.file.allow=always"]);
        }
        if let Some(git_dir) = git_dir {
            let mut arg = OsString::from("--git-dir=");
            arg.push(git_dir);
            command.arg(arg);
        }
        command.args(args);
        for var in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_NO_LAZY_FETCH",
        ] {
            command.env_remove(var);
        }
        command
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "")
            .env("SSH_ASKPASS", "")
            .env("GCM_INTERACTIVE", "never")
            .env("GIT_LFS_SKIP_SMUDGE", "1")
            .env("LC_ALL", "C");
        if std::env::var_os("APPDIR").is_some_and(|dir| !dir.is_empty()) {
            command.env_remove("LD_LIBRARY_PATH");
        }
        no_window(&mut command);
        let name = args
            .iter()
            .zip([""].iter().chain(args))
            .find(|(arg, before)| !arg.starts_with('-') && **before != "-c")
            .map(|(arg, _)| *arg);
        Call {
            git: self,
            command,
            name: name.unwrap_or("git").to_owned(),
            input: None,
            limit: LOCAL,
        }
    }
}

impl Call<'_> {
    pub(crate) fn env(mut self, key: &str, value: impl AsRef<OsStr>) -> Self {
        self.command.env(key, value);
        self
    }

    pub(crate) fn input(mut self, bytes: Vec<u8>) -> Self {
        self.input = Some(bytes);
        self
    }

    pub(crate) fn limit(mut self, limit: Duration) -> Self {
        self.limit = limit;
        self
    }

    /// Runs it and returns what it printed, or [`Error::Git`] when it failed.
    pub(crate) fn run(self, cancel: &Cancel) -> Result<Vec<u8>> {
        let name = self.name.clone();
        let output = self.output(cancel)?;
        if output.success {
            Ok(output.stdout)
        } else {
            Err(Error::Git {
                command: name,
                message: output.stderr,
            })
        }
    }

    /// Runs it to the end, failing only when it cannot run, is cancelled or takes too long.
    pub(crate) fn output(mut self, cancel: &Cancel) -> Result<Output> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let stdin = if self.input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        };
        self.command
            .stdin(stdin)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = self
            .command
            .spawn()
            .map_err(|error| Error::NoGit(format!("{}: {error}", self.git.program.display())))?;
        let (send, events) = mpsc::channel();
        let wake = send.clone();
        let _watch = cancel.watch(move || {
            wake.send(Event::Cancelled).ok();
        });
        let mut pending = start_threads(&mut child, self.input.take(), &send);
        let deadline = Instant::now() + self.limit;
        let mut stdout = Ok(Vec::new());
        let mut stderr = Ok(Vec::new());
        let mut input = Ok(());
        while pending > 0 {
            let left = deadline.saturating_duration_since(Instant::now());
            match events.recv_timeout(left) {
                Ok(Event::Cancelled) => return Err(stop(child, Error::Cancelled)),
                Err(RecvTimeoutError::Timeout) => {
                    return Err(stop(child, Error::TimedOut(self.limit)));
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Ok(Event::Out(bytes)) => stdout = bytes,
                Ok(Event::Err(bytes)) => stderr = bytes,
                Ok(Event::In(result)) => input = result,
            }
            pending -= 1;
        }
        let failed = |error: io::Error| Error::Git {
            command: self.name.clone(),
            message: error.to_string(),
        };
        let status = child.wait().map_err(failed)?;
        let (stdout, stderr) = (stdout.map_err(failed)?, stderr.map_err(failed)?);
        if status.success() {
            input.map_err(failed)?;
        }
        Ok(Output {
            success: status.success(),
            stdout,
            stderr: scrub(&String::from_utf8_lossy(&stderr)),
        })
    }
}

fn start_threads(child: &mut Child, input: Option<Vec<u8>>, send: &Sender<Event>) -> usize {
    let mut pending = 0;
    if let Some(mut out) = child.stdout.take() {
        let send = send.clone();
        thread::spawn(move || send.send(Event::Out(read_all(&mut out))).ok());
        pending += 1;
    }
    if let Some(mut err) = child.stderr.take() {
        let send = send.clone();
        thread::spawn(move || send.send(Event::Err(read_all(&mut err))).ok());
        pending += 1;
    }
    if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
        let send = send.clone();
        thread::spawn(move || send.send(Event::In(stdin.write_all(&input))).ok());
        pending += 1;
    }
    pending
}

fn read_all(from: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    from.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Kills the program. Its own children notice when their pipes to it close.
fn stop(mut child: Child, error: Error) -> Error {
    child.kill().ok();
    child.wait().ok();
    error
}

/// Takes user names, passwords and tokens out of URLs in git's messages, and keeps the
/// last lines, which say what went wrong.
pub(crate) fn scrub(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("warning: filtering not"))
        .collect();
    let start = lines.len().saturating_sub(5);
    let text = lines.get(start..).unwrap_or_default().join("\n");
    let mut clean = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + 3);
        clean.push_str(before);
        let end = after
            .find(|c: char| c == '/' || c.is_whitespace() || c == '\'' || c == '"')
            .unwrap_or(after.len());
        let authority = &after[..end];
        match authority.rfind('@') {
            Some(at) => {
                clean.push_str("***");
                clean.push_str(&authority[at..]);
            }
            None => clean.push_str(authority),
        }
        rest = &after[end..];
    }
    clean.push_str(rest);
    clean
}

#[cfg(windows)]
fn no_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn no_window(_: &mut Command) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_lose_credentials_but_keep_the_host() {
        let text = "fatal: unable to access 'https://user:tok3n@github.com/a/b.git/': 403\n\
                    fatal: could not read from ssh://me:pw@host:22/x";
        let clean = scrub(text);
        assert!(
            !clean.contains("tok3n") && !clean.contains("pw@"),
            "{clean}"
        );
        assert!(clean.contains("https://***@github.com/a/b.git/"), "{clean}");
        assert!(clean.contains("ssh://***@host:22/x"), "{clean}");
    }

    #[cfg(unix)]
    #[test]
    fn cancelling_kills_a_hanging_git_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let fake = crate::testing::script(dir.path(), "#!/bin/sh\nsleep 30\n");
        let git = Git::new(&fake, dir.path(), false);
        let cancel = Cancel::new();
        let other = cancel.clone();
        let started = Instant::now();
        let canceller = thread::spawn(move || {
            thread::park_timeout(Duration::from_millis(200));
            other.cancel();
        });
        let result = git.call(None, &["fetch"]).limit(REMOTE).run(&cancel);
        canceller.join().unwrap();
        assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(5));

        let started = Instant::now();
        let fresh = Cancel::new();
        let result = git
            .call(None, &["fetch"])
            .limit(Duration::from_millis(300))
            .run(&fresh);
        assert!(matches!(result, Err(Error::TimedOut(_))), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
