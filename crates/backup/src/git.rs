use std::fs::{self, File};
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crate::{Error, Result};

pub(super) struct Git {
    pub(super) dir: PathBuf,
    pub(super) inactivity: Duration,
    pub(super) ssh: Option<std::ffi::OsString>,
}

impl Git {
    pub(super) fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            inactivity: Duration::from_secs(120),
            ssh: std::env::var_os("GIT_SSH_COMMAND"),
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new("git");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        #[cfg(test)]
        cmd.env(
            "PATH",
            std::env::join_paths(std::iter::once(self.dir.join(".git/test-bin")).chain(
                std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
            ))
            .unwrap(),
        )
        .env_remove("GIT_AUTHOR_NAME")
        .env_remove("GIT_AUTHOR_EMAIL")
        .env_remove("GIT_COMMITTER_NAME")
        .env_remove("GIT_COMMITTER_EMAIL")
        .env_remove("GIT_SSH_COMMAND")
        .env("HOME", &self.dir)
        .env("XDG_CONFIG_HOME", &self.dir)
        .env("GIT_CONFIG_GLOBAL", self.dir.join(".git/no-global"))
        .env("GIT_CONFIG_NOSYSTEM", "1");
        for key in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_COMMON_DIR",
            "GIT_OBJECT_DIRECTORY",
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            "GIT_CONFIG",
            "GIT_CONFIG_COUNT",
            "GIT_CONFIG_PARAMETERS",
        ] {
            cmd.env_remove(key);
        }
        cmd.current_dir(&self.dir)
            .stdin(Stdio::null())
            .env("LC_ALL", "C")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .env("GCM_INTERACTIVE", "never")
            .args([
                "--no-replace-objects",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.excludesFile=/dev/null",
                "-c",
                "credential.interactive=false",
                "-c",
                "gc.auto=0",
                "-c",
                "fetch.fsckObjects=true",
                "-c",
                "push.followTags=false",
            ])
            .args(args);
        cmd
    }

    pub(crate) fn run(&self, args: &[&str]) -> Result<String> {
        self.optional(args)?
            .ok_or(Error::Git("Git exited with status 1".into()))
    }

    pub(crate) fn optional(&self, args: &[&str]) -> Result<Option<String>> {
        output(self.command(args))
    }

    /// Runs `git update-index` on these paths, however many there are.
    pub(super) fn update_index(&self, paths: &[String]) -> Result<()> {
        let list = self.dir.join(".git/paths");
        fs::write(&list, paths.join("\0"))?;
        let mut command = self.command(&["update-index", "--add", "--remove", "-z", "--stdin"]);
        command.stdin(File::open(&list)?);
        output(command).map(drop)
    }

    pub(super) fn commit(&self, args: &[&str]) -> Result<String> {
        let configured = self
            .optional(&[
                "config",
                "--name-only",
                "--get-regexp",
                r"^user\.(name|email)$",
            ])?
            .unwrap_or_default();
        let mut command = Vec::new();
        for (key, setting) in [
            ("user.name", "user.name=Agent Manager"),
            ("user.email", "user.email=backup@agent-manager.invalid"),
        ] {
            if !configured.lines().any(|k| k == key) {
                command.extend(["-c", setting]);
            }
        }
        command.extend_from_slice(args);
        self.run(&command)
    }

    pub(crate) fn network(&self, args: &[&str]) -> Result<()> {
        let mut command = self.command(args);
        if let Some(ssh) = &self.ssh {
            command.env("GIT_SSH_COMMAND", ssh);
        } else if self
            .optional(&["config", "--get", "core.sshCommand"])?
            .is_none()
        {
            command.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let (reader, writer) = io::pipe()?;
        let mut child = command.stdout(writer.try_clone()?).stderr(writer).spawn()?;
        drop(command);
        let output = watch(&mut child, reader, self.inactivity)?;
        if child.wait()?.success() {
            Ok(())
        } else {
            let message = redact(&output);
            let raced = [
                "(fetch first)",
                "(non-fast-forward)",
                "(failed to update ref)",
                "(incorrect old value provided)",
            ]
            .iter()
            .any(|reason| message.contains(reason));
            if args.first() == Some(&"push") && raced {
                return Err(Error::PushRace(message));
            }
            Err(Error::Git(message))
        }
    }
}

fn output(mut command: Command) -> Result<Option<String>> {
    let out = command.output()?;
    if out.status.success() {
        Ok(Some(
            String::from_utf8(out.stdout)
                .map_err(|_| Error::InvalidTree("non-UTF-8 data".into()))?
                .trim_end_matches('\n')
                .to_owned(),
        ))
    } else if out.status.code() == Some(1) && out.stderr.is_empty() {
        Ok(None)
    } else {
        Err(Error::Git(redact(&out.stderr)))
    }
}

fn watch(child: &mut Child, mut reader: io::PipeReader, limit: Duration) -> Result<Vec<u8>> {
    thread::scope(|scope| {
        let (tx, rx) = mpsc::sync_channel(1);
        let output = scope.spawn(move || -> io::Result<Vec<u8>> {
            let mut output = Vec::new();
            let mut buffer = [0; 8192];
            loop {
                let n = reader.read(&mut buffer)?;
                if n == 0 {
                    return Ok(output);
                }
                output.extend_from_slice(&buffer[..n]);
                tx.try_send(()).ok();
            }
        });
        loop {
            match rx.recv_timeout(limit) {
                Ok(()) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    terminate(child)?;
                    child.wait()?;
                    return Err(Error::Timeout);
                }
            }
        }
        Ok(output
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))?)
    })
}

fn terminate(child: &mut Child) -> io::Result<()> {
    #[cfg(unix)]
    let kill = Command::new("kill")
        .args(["-KILL", "--", &format!("-{}", child.id())])
        .status();
    #[cfg(windows)]
    let kill = {
        use std::os::windows::process::CommandExt;
        Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .creation_flags(0x0800_0000)
            .status()
    };
    if !kill.is_ok_and(|s| s.success()) {
        child.kill()?;
    }
    Ok(())
}

pub(crate) fn check_url(url: &str) -> Result<()> {
    let credentials = url.split_once("://").is_some_and(|(scheme, rest)| {
        let authority = rest.split('/').next().unwrap_or_default();
        authority.rsplit_once('@').is_some_and(|(user, _)| {
            !scheme.eq_ignore_ascii_case("ssh") || user.contains([':', '@', '%'])
        })
    });
    if credentials || url.contains(['?', '#']) {
        return Err(Error::Credentials);
    }
    if url.trim() != url
        || url.is_empty()
        || url.starts_with('-')
        || url.contains(char::is_control)
        || url.contains("::") && !url.contains("://")
    {
        return Err(Error::InvalidRemote);
    }
    Ok(())
}

fn redact(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(|line| {
            if line.contains("://") && line.contains(['@', '?', '#']) {
                "[redacted remote URL]"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
