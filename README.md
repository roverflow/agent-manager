<div align="center">

<img src="packaging/icons/128x128.png" width="80" alt="Agent Manager logo">

# Agent Manager

**One library of skills and one global prompt for all your coding agents.**

[![CI](https://github.com/roverflow/agent-manager/actions/workflows/ci.yml/badge.svg)](https://github.com/roverflow/agent-manager/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

<img src="docs/images/skills.png" width="840" alt="A project's skills, each showing which agents have it">

</div>

Claude Code, Codex, Cursor and Gemini CLI each keep skills and instructions in their own folders. Agent Manager puts them in one place and gives every agent what you choose.

- **Every skill, every agent.** Turn a skill on or off for an agent with one click. 59 agents are built in, and you can add your own.
- **Skills worth finding.** Browse skills.sh, install from GitHub or a folder, and hear about updates.
- **Room for each project.** Give a repository its own skills, and edit the instruction files its agents read.
- **The same on every machine.** Sync your library through a private Git repository, with history to go back to.
- **Nothing lost.** What the app removes or replaces goes to a trash you can restore from.

<div align="center">
<img src="docs/images/prompt.png" width="840" alt="The global prompt, with reusable blocks and the state of each agent's file">
</div>

Write your instructions once, build them from reusable blocks, and adjust them per agent. If an agent's file was edited somewhere else, you review the change before anything is overwritten.

It is a native app written in Rust with [Rune](https://github.com/anomalyco/rune), for Linux, macOS and Windows. It comes with `am`, which does the same from scripts and prints JSON.

## Status

Agent Manager is at 0.1.0 and has no packaged release yet. With [Rust](https://rustup.rs) installed, run it from source:

```sh
git clone https://github.com/roverflow/agent-manager
cd agent-manager
cargo run --release
```

[docs/development.md](docs/development.md) covers building, testing and releasing.

[Code signing policy](docs/code-signing.md)

## Credits

Inspired by [xingkongliang/skills-manager](https://github.com/xingkongliang/skills-manager).

[MIT licensed](LICENSE). The Figtree font is under the [SIL Open Font License](assets/fonts/Figtree-OFL.txt). Agent names and logos belong to their owners.
