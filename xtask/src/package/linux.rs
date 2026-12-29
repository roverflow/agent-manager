//! The Linux packages for systems without `apt`, made from the files in the `.deb`.

use std::fs;
use std::io;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{APP, Job};
use crate::process::{output_of, run};

const APPIMAGETOOL: Tool = Tool {
    file: "appimagetool",
    url: "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage",
    sha256: "ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0",
};

/// The program at the start of every AppImage, which mounts the rest and runs `AppRun`.
const RUNTIME: Tool = Tool {
    file: "appimage-runtime",
    url: "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64",
    sha256: "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d",
};

/// The AppImage runs `am` when called by that name, so a link to it named `am` is the CLI.
const APP_RUN: &str = r#"#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
case "${ARGV0##*/}" in
    am) exec "$here/usr/bin/am" "$@" ;;
    *) exec "$here/usr/bin/agent-manager" "$@" ;;
esac
"#;

pub fn archives(job: &Job) -> io::Result<()> {
    let tree = job.work.join(&job.name);
    unpack_deb(job, &tree)?;
    run(Command::new("tar")
        .args(["--owner=0", "--group=0", "-czf"])
        .arg(job.package("tar.gz"))
        .arg("-C")
        .arg(&job.work)
        .arg(&job.name))?;
    appimage(job, &tree)
}

fn unpack_deb(job: &Job, tree: &Path) -> io::Result<()> {
    let data = output_of(
        Command::new("ar")
            .arg("p")
            .arg(job.package("deb"))
            .arg("data.tar.gz"),
    )?;
    let archive = job.work.join("data.tar.gz");
    fs::write(&archive, data)?;
    fs::create_dir(tree)?;
    run(Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(tree))
}

fn appimage(job: &Job, tree: &Path) -> io::Result<()> {
    let start = tree.join("AppRun");
    fs::write(&start, APP_RUN)?;
    fs::set_permissions(&start, fs::Permissions::from_mode(0o755))?;
    let icon = format!("usr/share/icons/hicolor/256x256/apps/{APP}.png");
    let desktop = format!("{APP}.desktop");
    symlink(
        format!("usr/share/applications/{desktop}"),
        tree.join(desktop),
    )?;
    symlink(&icon, tree.join(format!("{APP}.png")))?;
    symlink(&icon, tree.join(".DirIcon"))?;

    let tools = job.tools();
    run(Command::new(APPIMAGETOOL.get(&tools)?)
        .env("APPIMAGE_EXTRACT_AND_RUN", "1")
        .env("ARCH", "x86_64")
        .args(["--no-appstream", "--runtime-file"])
        .arg(RUNTIME.get(&tools)?)
        .arg(tree)
        .arg(job.package("AppImage")))
}

/// A downloaded program, of which only one exact file is accepted.
struct Tool {
    file: &'static str,
    url: &'static str,
    sha256: &'static str,
}

impl Tool {
    fn get(&self, dir: &Path) -> io::Result<PathBuf> {
        let path = dir.join(self.file);
        if !path.exists() {
            run(Command::new("curl")
                .args(["--fail", "--silent", "--show-error", "--location"])
                .arg("--output")
                .arg(&path)
                .arg(self.url))?;
        }
        let sum = output_of(Command::new("sha256sum").arg(&path))?;
        if !sum.starts_with(self.sha256.as_bytes()) {
            return Err(io::Error::other(format!(
                "{} is not the expected file. Delete it to download it again.",
                path.display()
            )));
        }
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_that_is_not_the_pinned_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(RUNTIME.file), "something else").unwrap();
        assert!(RUNTIME.get(dir.path()).is_err());
    }

    #[test]
    fn a_link_named_am_runs_the_cli_and_anything_else_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("usr/bin");
        fs::create_dir_all(&bin).unwrap();
        for name in ["am", APP] {
            fs::write(bin.join(name), format!("#!/bin/sh\necho {name} \"$@\"\n")).unwrap();
            fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        let start = dir.path().join("AppRun");
        fs::write(&start, APP_RUN).unwrap();
        let ran = |called: &str| {
            let output = output_of(
                Command::new("sh")
                    .arg(&start)
                    .args(["tag", "two words"])
                    .env("ARGV0", called),
            );
            String::from_utf8(output.unwrap()).unwrap()
        };
        assert_eq!(ran("/home/me/bin/am"), "am tag two words\n");
        assert_eq!(
            ran("./Agent-Manager.AppImage"),
            "agent-manager tag two words\n"
        );
    }
}
