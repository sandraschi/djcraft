# Rules for agents in Craft repositories

Source: `standards/app-agents.md` in storytold/craft-contrib.

## This repository

- **Workspace**: `djcraft` (pure-Rust 4-deck audio/video DJ workstation)
- **Crates**:
  - `crates/djcraft-audio` - real-time audio engine (`cpal`, `symphonia`), FX, sampler (UI-free)
  - `crates/djcraft-core` - command bus, crates/subcrates SQLite store, MIDI, Camelot, interop (UI-free)
  - `crates/djcraft-app` - `egui`/`eframe` desktop GUI (`djcraft`) + CLI (`djcraft-cli`)
  - `crates/djcraft-mcp` - MCP stdio server (`djcraft-mcp`)
  - `xtask` - `cargo run -p xtask -- ci` (`fmt`, `clippy`, `test`, `layers`, `assets`)
- **Checks**: Run `cargo run -p xtask -- ci` before committing or opening a PR.
- **Safety**: `#![forbid(unsafe_code)]`, zero `unwrap()`/`expect()`/`panic!()` in non-test code.
- **Naming (RFC-0029)**: User-facing skin names and UI labels must stay generic (`docs/feature-names.md`).


## Fleet rules: line endings and branches

- Line endings are LF only (UTF-8, no BOM); only `.bat` and `.cmd` keep CRLF. The repo's
  `.gitattributes` (`* text=auto eol=lf`) and `.editorconfig` enforce this; do not remove or
  loosen them. If a tool wrote CRLF, convert your own files back to LF before committing, and
  never commit a whole-file line-ending diff.
- One trunk: work on the default branch. Do not leave `agent/*`, feature or WIP branches behind.
  If a risky change needs isolation, use a short-lived branch or worktree, rebase it onto the
  trunk, merge it and delete it before you finish.
- Before pushing, `git fetch` and rebase onto the remote trunk. Never force-push the trunk.
- Full rules: `mcp-central-docs/templates/agent_kit/AGENTS.md` and
  `mcp-central-docs/standards/GIT_AND_GITHUB.md`.
