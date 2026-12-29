//! Running other programs from the root of the checkout.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The checkout being worked on. Read at run time: a path compiled in would point a copied or
/// shared build at some other checkout.
pub fn root() -> io::Result<PathBuf> {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .and_then(|xtask| Path::new(&xtask).parent().map(Path::to_path_buf))
        .ok_or_else(|| io::Error::other("run this as `cargo xtask`"))
}

/// Runs a command that prints for itself.
pub fn run(command: &mut Command) -> io::Result<()> {
    let status = command.status().map_err(|error| failed(command, &error))?;
    if status.success() {
        Ok(())
    } else {
        Err(failed(command, &status))
    }
}

pub fn output_of(command: &mut Command) -> io::Result<Vec<u8>> {
    let output = command.output().map_err(|error| failed(command, &error))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(failed(command, &String::from_utf8_lossy(&output.stderr)))
    }
}

fn failed(command: &Command, why: &dyn std::fmt::Display) -> io::Error {
    io::Error::other(format!("{command:?} failed: {why}"))
}
