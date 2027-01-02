//! Builds the app and `am` for release and packs them for the system this runs on.

mod config;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

use std::env::consts::{ARCH, EXE_SUFFIX, OS};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::process::{output_of, root, run};
use config::Config;

const APP: &str = "agent-manager";
const PACKAGER: &str = "cargo-packager@0.11.8";

/// How much of the packaging to do. The binaries of a separate build wait in
/// `target/package-binaries/`, where a release signs them before they are packed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    All,
    Build,
    Pack,
}

/// Leaves the packages, and nothing else, in `target/package/`.
pub fn run_for(stage: Stage, target: Option<&str>) -> io::Result<()> {
    let root = root()?;
    let mut build = root.join("target");
    build.extend(target);
    let staged = root.join("target/package-binaries");
    let work = root.join("target/package-work");
    let out = root.join("target/package");
    for dir in [&work, &out] {
        if dir.exists() {
            fs::remove_dir_all(dir)?;
        }
        fs::create_dir_all(dir)?;
    }

    let metadata = output_of(
        Command::new("cargo")
            .args(["metadata", "--no-deps", "--format-version", "1"])
            .current_dir(&root),
    )?;
    let config = Config::from_metadata(&metadata)?;
    let job = Job {
        bin: match stage {
            Stage::All | Stage::Build => build.join("release"),
            Stage::Pack => staged.clone(),
        },
        name: format!("{APP}-{}-{OS}-{}", config.version(), arch(target)),
        root,
        work,
        out,
    };
    if stage != Stage::Pack {
        job.build(target, &config)?;
    }
    if stage == Stage::Build {
        return job.stage(&staged);
    }
    let made = job.pack(target, config)?;
    let extension = made
        .extension()
        .ok_or_else(|| io::Error::other(format!("{} has no extension", made.display())))?;
    fs::rename(&made, job.package(&extension.to_string_lossy()))?;

    #[cfg(target_os = "linux")]
    linux::archives(&job)?;
    #[cfg(windows)]
    windows::zip(&job)?;

    for package in fs::read_dir(&job.out)? {
        eprintln!("{}", package?.path().display());
    }
    Ok(())
}

fn arch(target: Option<&str>) -> &str {
    target.and_then(|t| t.split('-').next()).unwrap_or(ARCH)
}

/// One run: what it packs and where the results go.
struct Job {
    root: PathBuf,
    /// Where the release binaries are.
    bin: PathBuf,
    work: PathBuf,
    out: PathBuf,
    /// The file name of every package, without its extension.
    name: String,
}

impl Job {
    fn package(&self, extension: &str) -> PathBuf {
        self.out.join(format!("{}.{extension}", self.name))
    }

    /// Where tools are kept between runs.
    fn tools(&self) -> PathBuf {
        self.root.join("target/package-tools")
    }

    fn build(&self, target: Option<&str>, config: &Config) -> io::Result<()> {
        let mut cargo = Command::new("cargo");
        cargo
            .args(["build", "--locked", "--release"])
            .args(["--package", APP, "--package", "am-cli"])
            .current_dir(&self.root);
        if let Some(target) = target {
            cargo.args(["--target", target]);
        }
        if cfg!(target_os = "macos") {
            cargo.env("MACOSX_DEPLOYMENT_TARGET", config.oldest_macos()?);
        }
        run(&mut cargo)
    }

    /// Copies what cargo built, and nothing else, to `staged`.
    fn stage(&self, staged: &Path) -> io::Result<()> {
        if staged.exists() {
            fs::remove_dir_all(staged)?;
        }
        fs::create_dir_all(staged)?;
        for name in [APP, "am"] {
            let file = format!("{name}{EXE_SUFFIX}");
            fs::copy(self.bin.join(&file), staged.join(&file))?;
        }
        Ok(())
    }

    /// Makes the system's own package with cargo-packager, and returns the file.
    fn pack(&self, target: Option<&str>, mut config: Config) -> io::Result<PathBuf> {
        let format = match OS {
            "linux" => "deb",
            "macos" => "dmg",
            "windows" => "nsis",
            other => {
                return Err(io::Error::other(format!("cannot package for {other}")));
            }
        };
        let identity = std::env::var("APPLE_SIGNING_IDENTITY").ok();
        config.set_job(format, &self.bin, &self.work, target);
        config.sign_as(identity.as_deref());

        let tools = self.tools();
        run(Command::new("cargo")
            .args(["install", PACKAGER, "--locked", "--root"])
            .arg(&tools))?;
        let mut packager = Command::new(tools.join("bin/cargo-packager"));
        packager
            .args(["--config", &config.to_string()])
            .current_dir(&self.root);
        for (name, value) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("APPLE_") && value.is_empty() {
                packager.env_remove(name);
            }
        }
        run(&mut packager)?;
        only_file(&self.work)
    }
}

/// The one file cargo-packager put next to its own `.cargo-packager` folder.
fn only_file(dir: &Path) -> io::Result<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            files.push(entry.path());
        }
    }
    match files.as_slice() {
        [file] => Ok(file.clone()),
        _ => Err(io::Error::other(format!(
            "expected one package in {}, found {files:?}",
            dir.display()
        ))),
    }
}
