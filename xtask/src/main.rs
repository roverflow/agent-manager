//! Repo automation. `cargo xtask verify` runs every check a change must pass, and
//! `cargo xtask package` makes what a release ships.

#![forbid(unsafe_code)]

mod package;
mod process;
mod rules;
mod verify;

use std::process::ExitCode;

use package::Stage;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let passed = match args.as_slice() {
        ["verify"] => verify::run(),
        ["package"] => packaged(Stage::All, None),
        ["package", "--target", target] => packaged(Stage::All, Some(target)),
        ["package", "--stage", "build", "--target", target] => packaged(Stage::Build, Some(target)),
        ["package", "--stage", "pack", "--target", target] => packaged(Stage::Pack, Some(target)),
        _ => {
            eprintln!(
                "usage: cargo xtask verify\n       \
                 cargo xtask package [[--stage build|pack] --target <triple>]"
            );
            return ExitCode::from(2);
        }
    };
    if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn packaged(stage: Stage, target: Option<&str>) -> bool {
    package::run_for(stage, target)
        .inspect_err(|error| eprintln!("{error}"))
        .is_ok()
}
