use super::*;

#[test]
fn configured_author_and_committer_own_their_commits() {
    let p = Pair::new();
    add(&p.a, "first");
    let a = Backup::new(&p.a);
    a.save("first").unwrap();
    let dir = p.a.backup_dir();
    git(&dir, &["config", "user.name", "Robin"]);
    git(&dir, &["config", "user.email", "robin@example.org"]);
    change(&p.a, "first", "second");
    a.save("second").unwrap();
    assert_eq!(
        git(&dir, &["log", "-1", "--format=%an %ae %cn %ce"]),
        "Robin robin@example.org Robin robin@example.org"
    );
}

#[cfg(unix)]
fn script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn ssh_uses_environment_then_config_then_batch_mode() {
    let p = Pair::new();
    let mut a = Backup::new(&p.a);
    a.save("empty").unwrap();
    let dir = p.a.backup_dir();
    let bin = dir.join(".git/test-bin");
    fs::create_dir(&bin).unwrap();
    script(&bin.join("ssh"), "echo \"default $*\" >&2; exit 1");
    for command in ["from-env", "from-config"] {
        script(&bin.join(command), &format!("echo '{command}' >&2; exit 1"));
    }
    let url = "git@offline.invalid:backup";
    a.git.ssh = None;
    let default = a.connect(url).unwrap_err().to_string();
    assert!(default.contains("default -o BatchMode=yes"), "{default}");
    git(&dir, &["config", "core.sshCommand", "from-config"]);
    let config = a.sync().unwrap_err().to_string();
    assert!(config.contains("from-config"), "{config}");
    a.git.ssh = Some("from-env".into());
    let env = a.sync().unwrap_err().to_string();
    assert!(env.contains("from-env"), "{env}");
}

#[cfg(target_os = "linux")]
#[test]
fn idle_transport_releases_the_helpers_lock_before_returning() {
    use std::time::Duration;
    let p = Pair::new();
    let mut a = Backup::new(&p.a);
    a.connect(&p.url()).unwrap();
    let dir = p.a.backup_dir();
    let pipe = dir.join(".git/wait");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    let _writer = fs::File::options()
        .read(true)
        .write(true)
        .open(pipe)
        .unwrap();
    script(
        &dir.join(".git/blocked"),
        "exec 9>.git/held\nflock -x 9\necho 'transport started' >&2\nread line < .git/wait",
    );
    git(
        &dir,
        &["config", "remote.origin.uploadpack", "./.git/blocked"],
    );
    a.git.inactivity = Duration::from_millis(400);
    let result = a.sync();
    assert!(matches!(result, Err(Error::Timeout)), "{result:?}");
    fs::File::open(dir.join(".git/held"))
        .unwrap()
        .try_lock()
        .unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn transport_progress_extends_the_inactivity_deadline() {
    use std::{io::Write, sync::mpsc, time::Duration};
    let p = Pair::new();
    let mut a = Backup::new(&p.a);
    a.connect(&p.url()).unwrap();
    let dir = p.a.backup_dir();
    let pipe = dir.join(".git/steps");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    let mut steps = fs::File::options()
        .read(true)
        .write(true)
        .open(pipe)
        .unwrap();
    script(
        &dir.join(".git/progress"),
        "while read step; do [ \"$step\" = done ] && break; echo \"receiving $step\" >&2; done <.git/steps\nexec git-upload-pack \"$@\"",
    );
    git(
        &dir,
        &["config", "remote.origin.uploadpack", "./.git/progress"],
    );
    a.git.inactivity = Duration::from_millis(500);
    std::thread::scope(|scope| {
        let (tx, rx) = mpsc::channel();
        scope.spawn(move || tx.send(a.sync()).unwrap());
        for n in 1..=4 {
            match rx.recv_timeout(Duration::from_millis(175)) {
                Err(mpsc::RecvTimeoutError::Timeout) => writeln!(steps, "{n}").unwrap(),
                early => panic!("transport stopped during progress: {early:?}"),
            }
        }
        writeln!(steps, "done").unwrap();
        rx.recv().unwrap().unwrap();
    });
}
