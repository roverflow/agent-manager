# Agent Manager

Agent Manager is a skills and global prompt manager for agents. Since many people use multiple agents throughout their work and multiple harnesses, this acts as a single tool to manage them all.

It is a desktop app written from scratch in Rust, with the UI built on [Rune](https://github.com/anomalyco/rune).

- `xtask/` holds the repo checks, and the packaging described in `docs/development.md`.
- `src/` is the app. `main.rs` starts it, `state.rs` holds what it shows and reads it from the core, `sidebar.rs` and `page.rs` draw it, the folders are screens, and `scenes/` has the made-up states that tests and renders use.
- `crates/` is everything the app can do, without a UI. Start at `am-core`: `App` opens the parts and does what takes more than one of them. Below it:
  - `library`: the skills, tags, notes and presets.
  - `deploy`: which agent folders have which skills, and putting them there.
  - `prompts`: the global prompt and each agent's instruction file.
  - `sources`: getting skills and updates from folders, git and skills.sh.
  - `backup`: git history and sync between machines.
  - `agents`: what is known about each agent, as data.
  - `storage`: documents, the trash, links and copies. All writes go through it.
  - `junction`: links to folders on Windows, for users who may not make symbolic ones. The only `unsafe` code.
- `crates/cli` is `am`, the same features for scripts.
- Rune is pre-release, so don't write its API from memory. Read the source at the `rev` pinned in `Cargo.toml`, starting with `crates/rune/README.md` and `examples/`.

## Goal: a high-trust codebase

Agents write most of this code, so the codebase has to make the right change easy and the wrong change fail a check. We follow poteto's trust pyramid, cheapest layer first:

1. **Codebase.** Deep modules, clear seams, and types that make wrong code hard to write.
2. **Static analysis.** Compiler, clippy, tests, and repo checks in `cargo xtask verify`.
3. **Verification.** Run the real program: headless Rune tests, scripted input, screenshots as evidence.
4. **Prose.** This file and skills, only for judgment calls a check cannot make.
5. **Human review.** Last, and of evidence more than of code.

When a mistake is corrected twice, the fix is a lint, type, or `xtask` check, not another line in this file.

## Skills

- **codebase-design** (Matt Pocock) before deciding module interfaces, seams, or where code lives. Use its terms: module, interface, depth, seam, adapter.
- **grill-with-docs** when a design question changes the domain. Record decisions in `CONTEXT.md` and `docs/adr/` as they land, creating them when the first one does.
- **deslop** on every branch before handing it back: remove comments that restate code, defensive checks on trusted paths, casts that dodge the type system, and deep nesting.
- **thermo-nuclear-code-quality-review** before a branch merges: look for restructurings that delete complexity, block files crossing 1,000 lines, block special-case branches bolted onto shared paths.
- **unslop** for any prose: docs, commit messages, PR descriptions, UI copy.

## Rules

### Before coding
- Restate the task and what "done" means. If unclear, find the answer in code, logs, issues or data first; ask only if you can't.
- Follow existing conventions. Use the repo's real commands and [`cargo xtask verify`](#verify); never invent commands or write your own test runner.
- Don't copy a workaround because it exists elsewhere. If you need one, say so.

### Bugs
- Reproduce on main before fixing; confirm it isn't the reporter's setup.
- If several reports look alike, look for one shared cause first.
- Use TDD: write the failing test, watch it fail, then fix.

### While coding
- Fix root causes. No sleeps, blind retries, broad catches, casts or `any`.
- Smallest diff for the task. No unrelated refactors or reformatting.
- New feature → its own directory. Never grow a large file with unrelated code.
- Mechanical change across many files → use or write a codemod, not hand edits.
- If it needs hacks or special cases, stop: the approach is wrong.
- Never weaken tests, lint, types or CI. No new deps, secrets, migrations or irreversible actions without asking.

### Tests
- No tautological tests: each test must fail when the behaviour it checks breaks.
- Test behaviour through public interfaces. Don't test mocks, constants, framework code, or only that something was called.
- One sharp test beats five shallow ones.

### Done means proven
- Run the real thing with [`cargo xtask verify`](#verify). A passing build is not proof.
- Never say "fixed" or "tested" without evidence.
- End with: what changed, what you ran and the result, what you didn't verify.
- If I correct the same mistake twice, propose a lint rule, type or script that blocks it instead of another line here.

## Verify

```sh
cargo xtask verify
```

This is the only verification command. Run it before handing work back. It runs every check and reports all failures:

- formatting, clippy with warnings denied, and all tests
- the source rules below that clippy can't express, and dependency licences
- the real app, rendering the first frame and every scene to `target/verify/` in light and dark

It needs no display or GPU. A pass proves the app renders, not that it looks right, so open the images after any UI change. Register each new screen or state as a scene in `AppSpec` so it gets rendered too, and cover interactions with a headless `Runtime` test.

If `cargo fmt` or `cargo clippy` is missing, install it (`sudo dnf install rustfmt clippy` on Fedora). Never skip a check.

## What the rules mean in Rust

`cargo xtask verify` checks these rules, except typed errors and branching on agent names, which rely on review. Every new crate needs `[lints] workspace = true`.

- No `unwrap`, `expect`, `todo!`, `dbg!`, or `println!` outside tests and binaries' `main`.
- No `as` casts that can truncate or change sign. Use `try_from` and handle the error.
- No `unsafe`. If a platform API ever needs it, put it in its own crate, with a `// SAFETY:` comment on each block.
- No `#[allow]` without a written reason.
- Errors are typed per module with `thiserror`. No catch-all error that callers cannot match on. Never discard a `Result` with `let _ =`.
- No `thread::sleep` or `tokio::time::sleep` to wait for something to happen. Wait on the event itself.
- Files stay under 1,000 lines.
- Dependencies point one way: the app depends on the crates, and no crate depends on Rune.
- Agent differences, such as paths and file formats, are data the core reads. Don't branch on agent names.
- No dependency with a GPL-family license.
- No `//` comments except `// SAFETY:`. Every public item in a library crate has a `///` doc comment stating what callers must know.

## Data

- State that can be read from disk is read, not recorded: a link into the library is a deployment, and only copies need a record.
- One user action takes one lock and one save, however many skills it covers. Work is proportional to what changed.
- A file or folder that cannot be read is an error, never "absent".

## User files

This app edits files people wrote by hand, such as `~/.claude/CLAUDE.md` and their skill folders.

- Tests and manual checks use a temporary home directory, never the real one. `~/.agent-manager` is a live library.
- Never overwrite or delete a user's file without a way to get it back.
