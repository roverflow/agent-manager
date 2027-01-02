<div align="center">

<img src="packaging/icons/128x128.png" width="80" alt="Agent Manager logo">

# Agent Manager

**One library of skills and one global prompt for all your AI agents.**

[![Release](https://img.shields.io/github/v/release/roverflow/agent-manager)](https://github.com/roverflow/agent-manager/releases/latest)
[![CI](https://github.com/roverflow/agent-manager/actions/workflows/ci.yml/badge.svg)](https://github.com/roverflow/agent-manager/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

<img src="docs/images/skills.png" width="840" alt="A project's skills, each showing which agents have it">

</div>

Every coding agent and AI assistant keeps skills and instruction files in its own folders. Agent Manager keeps one library in `~/.agent-manager` and puts each skill and instruction file where each agent expects it.

## Works with 59 agents — and your own

Agent Manager ships with **59 built-in agents**: **52 coding agents** and **7 personal assistants**, including Claude Code, Codex, Cursor, Gemini CLI, OpenCode, GitHub Copilot, Windsurf, Cline, Roo Code, Kilo Code, Amp, Goose, Antigravity, Junie, Kiro CLI, Continue, Mistral Vibe, OpenHands, Qwen Code, TRAE, Warp, Augment, Droid, OpenClaw, and Hermes Agent.

- Detects installed agents automatically and respects agent environment variables (such as `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, and `COPILOT_HOME`).
- Handles shared skill folders (such as `.agents/skills`) without removing skills another agent still uses.
- Lets you disable or reorder agents, override their skill folders, or add custom agents with your own paths.

<details>
<summary>All 59 built-in agents</summary>

**Coding agents (52):** AdaL, Amp, Antigravity, Augment, Claude Code, Cline, CodeArts Doer, CodeBuddy, Codex, Command Code, Continue, Cortex Code, Crush, Cursor, Deep Agents, DeepSeek Harness, Droid, Firebender, Freebuff, Gemini CLI, GitHub Copilot, GitLab Duo, Goose, Grok Build CLI, IBM Bob, iFlow CLI, Junie, Kilo Code, Kimi Code CLI, Kiro CLI, Kode, MCPJam, MiniMax Code, Mistral Vibe, Mux, Neovate, OMP Agent, OpenCode, OpenHands, Pi, Pochi, Qoder, Qwen Code, Replit, Roo Code, Rovo CLI, TRAE CN, TRAE IDE, Warp, Windsurf, ZCode, Zencoder.

**Assistants (7):** AutoClaw, EasyClaw, Hermes Agent, OpenClaw, QClaw, WorkBuddy, WorkBuddy AI.

</details>

## What it does

### Skills library and deployment

- **Deploy globally or per project.** Turn a skill on or off for any agent with one click, or apply saved **presets** to deploy a whole set of skills at once.
- **Links first, copies when needed.** Deploys using symbolic links (and directory junctions on Windows, which work without Developer Mode or elevated privileges), with tracked copies as an option or fallback. Tracks outdated and locally edited copies so updating refreshes unedited copies without overwriting your edits.
- **Organize and import.** Search your library, add tags and notes, and adopt skills already sitting inside an agent's folder.
- **Find and update skills.** Browse [skills.sh](https://skills.sh), install from GitHub (`owner/repo`), any Git URL, or a local folder, and check for upstream updates.

### Global prompt and project instructions

<div align="center">
<img src="docs/images/prompt.png" width="840" alt="The global prompt, with reusable blocks and the state of each agent's file">
</div>

- **Write once, tailor per agent.** Compose a base prompt from reusable, toggleable blocks, add per-agent additions or overrides, and check the live token estimate and rendered preview for each agent.
- **Syncs across 38 global instruction files.** Writes directly to each agent's file (`CLAUDE.md`, `AGENTS.md`, `GEMINI.md`, `copilot-instructions.md`, Windsurf's `global_rules.md`, and more).
- **Safe with hand-edited files.** If an agent's instruction file was changed outside the app, you review the diff before anything is overwritten, and every write keeps a snapshot you can undo.
- **Project workspace.** Add repositories to manage their project-local skills and inspect or edit the layered instruction files each agent reads in that project (43 built-in agents supported).

### Sync, history, and recovery

- **Sync across machines.** Keep local Git history of your library and sync through any private Git repository, with conflict resolution when a skill diverges between machines.
- **Recoverable trash.** Anything removed or replaced moves to a trash you can restore from, alongside an activity history of past changes.

### Command line (`am`)

Every release bundles `am`, a CLI for scripts and automation that prints JSON:

```sh
am search rust
am add owner/repo my-skill
am deploy my-skill --agent claude_code --agent codex
am deploy my-skill --agent claude_code --project ~/code/api-server
am update
am backup sync
```

Run `am --help` for the full command list.

## Install

Download the latest release from [GitHub Releases](https://github.com/roverflow/agent-manager/releases/latest) (each package includes both the desktop app and `am`, with `SHA256SUMS`):

| Platform | Packages |
| --- | --- |
| **Linux** (x86_64) | `.deb`, `.AppImage`, `.tar.gz` |
| **macOS** (Apple Silicon & Intel) | `.dmg` |
| **Windows** (x86_64) | `.exe` installer, `.zip` |

Or build and run from source with [Rust](https://rustup.rs):

```sh
git clone https://github.com/roverflow/agent-manager
cd agent-manager
cargo run --release
```

Agent Manager is a native desktop app written in Rust with [Rune](https://github.com/anomalyco/rune), with light and dark themes. See [docs/development.md](docs/development.md) for building, testing, and packaging details.

## Code signing

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org). Windows downloads are not signed yet. See the [Code signing policy](docs/code-signing.md).

## Credits

Inspired by [xingkongliang/skills-manager](https://github.com/xingkongliang/skills-manager).

[MIT licensed](LICENSE). The Figtree font is under the [SIL Open Font License](assets/fonts/Figtree-OFL.txt). Agent names and logos belong to their owners.
