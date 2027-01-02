//! Repo automation. `cargo xtask verify` runs every check a change must pass, and
//! `cargo xtask package` makes what a release ships.

#![forbid(unsafe_code)]

mod package;
mod process;
mod rules;
mod verify;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let passed = match args.as_slice() {
        ["verify"] => verify::run(),
        ["package"] => packaged(None),
        ["package", "--target", target] => packaged(Some(target)),
        _ => {
            eprintln!("usage: cargo xtask verify\n       cargo xtask package [--target <triple>]");
            return ExitCode::from(2);
        }
    };
    if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn packaged(target: Option<&str>) -> bool {
    package::run_for(target)
        .inspect_err(|error| eprintln!("{error}"))
        .is_ok()
}
