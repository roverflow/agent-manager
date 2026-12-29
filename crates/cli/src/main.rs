//! `am`: Agent Manager for scripts. Every command prints JSON.

#![forbid(unsafe_code)]

mod commands;
mod error;

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use am_core::App;
use error::Error;

const HELP: &str = "\
am [--root <folder>] <command>

  list                               the skills in the library
  status <skill>                     where a skill is deployed
  agents                             the agents on this machine
  search <words>...                  find skills on skills.sh
  add <origin> [<skill>...]          install from owner/repo, a git URL or a folder
  outdated                           skills with a newer version at their source
  update [<skill>...]                get the newest version, of all skills by default
  adopt --agent <agent>              bring an agent's own skills into the library
  deploy <skill>... --agent <agent>  give skills to agents
  undeploy <skill>... --agent <agent>
  tag <tag> <skill>...               add a tag
  untag <tag> <skill>...
  remove <skill>...                  take skills from every agent and the library
  backup status | save | sync | connect <url> | disconnect

--agent can be given more than once. deploy, undeploy, adopt take --project <folder>.
--replace lets deploy, undeploy and remove move edited or unrelated files to the trash.
The library is in ~/.agent-manager unless --root says otherwise.
";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Error> {
    let mut args = Args::parse(std::env::args().skip(1))?;
    let mut out = std::io::stdout().lock();
    if args.words.is_empty() || args.help {
        return Ok(out.write_all(HELP.as_bytes())?);
    }
    let env = am_core::environment().ok_or(Error::NoHome)?;
    let home = env.home.clone();
    let root = args
        .root
        .take()
        .unwrap_or_else(|| home.join(".agent-manager"));
    let app = App::open(&root, env)?;
    let command = args.words.remove(0);
    let result = commands::run(&app, &home, &command, &args);
    if let Ok(value) | Err(Error::Partly(value, _)) = &result
        && !value.is_null()
    {
        serde_json::to_writer(&mut out, value)?;
        writeln!(out)?;
    }
    result.map(drop)
}

#[derive(Debug, Default)]
struct Args {
    words: Vec<String>,
    agents: Vec<String>,
    project: Option<PathBuf>,
    root: Option<PathBuf>,
    replace: bool,
    help: bool,
}

impl Args {
    fn parse(mut input: impl Iterator<Item = String>) -> Result<Self, Error> {
        let mut args = Self::default();
        while let Some(word) = input.next() {
            let mut value = || {
                input
                    .next()
                    .ok_or_else(|| Error::Usage(format!("{word} needs a value")))
            };
            match word.as_str() {
                "--agent" => args.agents.push(value()?),
                "--project" => args.project = Some(std::path::absolute(value()?)?),
                "--root" => args.root = Some(std::path::absolute(value()?)?),
                "--replace" => args.replace = true,
                "--help" | "-h" => args.help = true,
                _ if word.starts_with('-') => {
                    return Err(Error::Usage(format!("{word} is not an option")));
                }
                _ => args.words.push(word),
            }
        }
        Ok(args)
    }
}
