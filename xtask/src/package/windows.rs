//! The `.zip` for Windows, to run without installing.

use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

use super::Job;
use crate::process::run;

pub fn zip(job: &Job) -> io::Result<()> {
    let folder = job.work.join(&job.name);
    fs::create_dir(&folder)?;
    for (from, name) in [
        (job.bin.join("agent-manager.exe"), "agent-manager.exe"),
        (job.bin.join("am.exe"), "am.exe"),
        (job.root.join("LICENSE"), "LICENSE.txt"),
        (
            job.root.join("assets/fonts/Figtree-OFL.txt"),
            "Figtree-OFL.txt",
        ),
    ] {
        fs::copy(from, folder.join(name))?;
    }
    let system = std::env::var("SystemRoot").map_err(io::Error::other)?;
    run(Command::new(Path::new(&system).join("System32/tar.exe"))
        .args(["-a", "-c", "-f"])
        .arg(job.package("zip"))
        .arg("-C")
        .arg(&job.work)
        .arg(&job.name))
}
