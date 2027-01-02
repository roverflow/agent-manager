//! Runs every check, even after one fails, and reports them all.

use std::io;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use crate::process::{output_of, root};
use crate::rules;

const APP: &str = "agent-manager";

type Check = (&'static str, fn() -> io::Result<Vec<String>>);

const CHECKS: [Check; 7] = [
    ("format", || cargo(&["fmt", "--all", "--check"])),
    ("clippy", || {
        cargo(&[
            "clippy",
            "--quiet",
            "--workspace",
            "--all-targets",
            "--",
            "--deny",
            "warnings",
        ])
    }),
    ("tests", || cargo(&["test", "--quiet", "--workspace"])),
    ("source rules", source_rules),
    ("layers", layers),
    ("licences", licences),
    ("render", render),
];

/// Returns whether every check passed.
pub fn run() -> bool {
    if let Ok(root) = root().and_then(std::fs::canonicalize) {
        eprintln!("verifying {}", root.display());
    }
    let mut failed = Vec::new();
    for (name, check) in CHECKS {
        eprintln!("== {name}");
        let problems = check().unwrap_or_else(|error| vec![format!("could not run: {error}")]);
        for problem in &problems {
            eprintln!("{problem}");
        }
        if !problems.is_empty() {
            failed.push(name);
        }
    }
    if failed.is_empty() {
        eprintln!("verify passed");
    } else {
        eprintln!("verify FAILED: {}", failed.join(", "));
    }
    failed.is_empty()
}

fn cargo(args: &[&str]) -> io::Result<Vec<String>> {
    let status = Command::new("cargo")
        .args(args)
        .current_dir(root()?)
        .status()?;
    Ok(if status.success() {
        Vec::new()
    } else {
        vec![format!("`cargo {}` failed", args.join(" "))]
    })
}

fn stdout_of(program: &str, args: &[&str]) -> io::Result<String> {
    text_of(Command::new(program).args(args).current_dir(root()?))
}

fn text_of(command: &mut Command) -> io::Result<String> {
    String::from_utf8(output_of(command)?).map_err(io::Error::other)
}

fn source_rules() -> io::Result<Vec<String>> {
    let root = root()?;
    let files = stdout_of(
        "git",
        &[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            "*.rs",
        ],
    )?;
    let mut problems = Vec::new();
    let mut checked = 0;
    for file in files.lines() {
        let path = root.join(file);
        if path.exists() {
            problems.extend(rules::source_problems(
                file,
                &std::fs::read_to_string(path)?,
            ));
            checked += 1;
        }
    }
    if checked == 0 {
        problems.push("found no Rust files to check".to_owned());
    }
    Ok(problems)
}

/// Only the app may depend on the UI, so everything else works without one.
fn layers() -> io::Result<Vec<String>> {
    let tree = stdout_of(
        "cargo",
        &[
            "tree",
            "--workspace",
            "--exclude",
            APP,
            "--target",
            "all",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ],
    )?;
    Ok(tree
        .lines()
        .any(|package| package.split(' ').next() == Some("rune"))
        .then(|| {
            "a crate other than the app depends on Rune; see `cargo tree --invert rune`".into()
        })
        .into_iter()
        .collect())
}

fn licences() -> io::Result<Vec<String>> {
    let tree = stdout_of(
        "cargo",
        &[
            "tree",
            "--workspace",
            "--target",
            "all",
            "--edges",
            "normal,build",
            "--prefix",
            "none",
            "--no-dedupe",
            "--format",
            "{p}\t{l}",
        ],
    )?;
    let mut problems: Vec<String> = tree
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(_, licence)| rules::requires_gpl(licence))
        .map(|(package, licence)| format!("{package}: {licence} is a GPL-family licence"))
        .collect();
    problems.sort();
    problems.dedup();
    Ok(problems)
}

/// Renders the first frame and every scene, light and dark, through the real renderer. The app
/// gets an empty home, and must not start a library in it: that would mean a render of the
/// user's real home could change it.
fn render() -> io::Result<Vec<String>> {
    let out = root()?.join("target/verify");
    if out.exists() {
        std::fs::remove_dir_all(&out)?;
    }
    let home = out.join("home");
    std::fs::create_dir_all(&home)?;

    let mut problems = cargo(&["build", "--quiet", "--package", APP, "--profile", "test"])?;
    if !problems.is_empty() {
        return Ok(problems);
    }
    let binary = format!("{APP}{}", std::env::consts::EXE_SUFFIX);
    let binary = root()?.join("target/debug").join(binary);
    let app = |args: &[&str]| {
        let mut command = Command::new(&binary);
        command.env("HOME", &home).env("USERPROFILE", &home);
        text_of(command.args(args))
    };
    let scenes = app(&["--list-scenes"])?;
    let scenes = std::iter::once(None).chain(scenes.lines().map(Some));
    let images: Vec<_> = scenes
        .flat_map(|scene| ["light", "dark"].map(|theme| (scene, theme)))
        .collect();
    problems.extend(on_every_core(&images, |(scene, theme)| {
        let png = out.join(format!("{}-{theme}.png", scene.unwrap_or("start")));
        let file = png.to_string_lossy();
        let mut args = vec!["--theme", theme, "--settle", "--snap", &file];
        if let Some(scene) = scene {
            args.extend(["--scene", scene]);
        }
        app(&args)?;
        png_problem(&png)
    })?);
    if home.join(".agent-manager").exists() {
        problems.push("rendering opened a library in the home folder".to_owned());
    }
    eprintln!("look at the images in target/verify/");
    Ok(problems)
}

/// Runs `check` for each item, as many at once as there are cores, and gives the problems found.
fn on_every_core<I: Sync>(
    items: &[I],
    check: impl Fn(&I) -> io::Result<Option<String>> + Sync,
) -> io::Result<Vec<String>> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut problems = Vec::new();
        while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
            problems.extend(check(item)?);
        }
        Ok(problems)
    };
    let cores = thread::available_parallelism()?.get();
    thread::scope(|scope| {
        let workers: Vec<_> = (0..cores).map(|_| scope.spawn(work)).collect();
        let mut problems = Vec::new();
        for worker in workers {
            let found: io::Result<Vec<String>> = worker
                .join()
                .unwrap_or_else(|_| Err(io::Error::other("a check panicked")));
            problems.extend(found?);
        }
        Ok(problems)
    })
}

fn png_problem(png: &Path) -> io::Result<Option<String>> {
    if !png.exists() {
        return Ok(Some(format!("{} was not written", png.display())));
    }
    let bytes = std::fs::read(png)?;
    Ok((!bytes.starts_with(b"\x89PNG")).then(|| format!("{} is not a PNG", png.display())))
}
