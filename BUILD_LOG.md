# DJCraft Build Log

## 2026-12-26 - v0.7.1 Release & NSIS Installer Build

- **Host:** Goliath (Windows 11, x64)
- **Phase 1 Audit (`TAURI_PRODUCTION_PITFALLS.md`):** as for v0.7.0 below; the installer script is unchanged and its install tests were not repeated.
- **Gates:** `cargo run -p xtask -- ci` exit 0, **251 passed**; GitHub CI green on Windows, macOS and Linux for `4b0da93`.
- **Artifacts:** `djcraft.exe` 61,547,008 bytes, `djcraft-cli.exe` 43,288,064, `djcraft-mcp.exe` 29,238,784, `djcraft-0.7.1-setup.exe` 25,424,958, portable zip 37,758,818, `djcraft-v0.7.1.mcpb` 10,371,134.
- **Changed:** the macOS files are named `macos-arm64`; `macos-latest` builds for Apple Silicon only, `macos-universal` was wrong.

## 2026-12-26 - v0.7.0 Release & NSIS Installer Build

- **Host:** Goliath (Windows 11, x64), Rust 1.100.1
- **Phase 1 Audit (`TAURI_PRODUCTION_PITFALLS.md`):**
  - Pure-Rust `egui` app: sections B-G do not apply. Per-user NSIS (`RequestExecutionLevel user`), data folder is not touched.
  - Section I (locked exe): was missing. The installer and uninstaller now ask to close `djcraft.exe` or `djcraft-cli.exe`; a silent run stops with exit code 2 and leaves the app running.
  - Section K: mcpb 9.9 MB, over the 5 MB target; it is one native exe, nothing else is packed.
- **Gates:** `cargo run -p xtask -- ci` exit 0, **250 passed**; GitHub CI green on Windows, macOS and Linux for `e2e16fa`.
- **Installer tested** (built under the test name `DjCraftTest`): install, update over a running app (2), uninstall over a running app (2), update after closing (0), uninstall (0, registry entry gone).
- **Artifacts:** `djcraft.exe` 61,544,960 bytes, `djcraft-cli.exe` 43,286,528, `djcraft-mcp.exe` 29,238,784, `djcraft-0.7.0-setup.exe` 25,422,962, portable zip 37,754,713, `djcraft-v0.7.0.mcpb` 10,370,824.
- **Problems and fixes:**
  - v0.6.0 was published without checksums for the installer, zip and mcpb: the CI upload replaced `SHA256SUMS.txt`. CI now writes `SHA256SUMS-ci-builds.txt`.
  - `target\release\djcraft-mcp.exe` is held open when an MCP client runs it from there, which blocks the release build. Set `CARGO_TARGET_DIR` to another folder for the release instead of stopping the client.

## 2026-11-23 - v0.4.0 Release & NSIS Installer Build

- **Host:** Goliath (Windows 11, x64)
- **Phase 1 Audit (`TAURI_PRODUCTION_PITFALLS.md`):**
  - Pure-Rust `egui` ArtCraft app (no Tauri WebView, no PyInstaller sidecar; sections B-G N/A).
  - Section A / H-J verified: per-user NSIS (`RequestExecutionLevel user`), bundles `djcraft.exe`, `djcraft-cli.exe`, `README.md`, `HELP.md`, `CHANGELOG.md`.
- **Gates (`scripts/release.ps1 -Publish`):**
  - `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`: pass (0 warnings)
  - `cargo test --workspace`: **68 passed, 0 failed**
  - Smoke: `djcraft-cli.exe` + `djcraft-mcp.exe` initialize: pass
- **Artifacts uploaded to GitHub Release `v0.4.0`:**
  - `djcraft.exe` (21.8 MB)
  - `djcraft-cli.exe` (4.3 MB)
  - `djcraft-mcp.exe` (4.1 MB)
  - `djcraft-0.4.0-setup.exe` (7.6 MB, `makensis /V2`: 0 errors)
  - `djcraft-0.4.0-windows-x64-portable.zip`
  - `djcraft-v0.4.0.mcpb` (1.8 MB, manifest validated)
  - `SHA256SUMS.txt`

## 2026-11-22 - v0.3.0 Release & NSIS Installer Build

- **Host:** Goliath (Windows 11, x64)
- **Phase 1 Audit (`TAURI_PRODUCTION_PITFALLS.md`):**
  - Pure-Rust `egui` ArtCraft app (no Tauri WebView, no PyInstaller sidecar; sections B-G N/A).
  - Section A / H-J verified: per-user NSIS (`RequestExecutionLevel user`), bundles `djcraft.exe`, `djcraft-cli.exe`, `README.md`, `HELP.md`, `CHANGELOG.md`.
- **Gates:**
  - `cargo run -p xtask -- ci`: pass (68 tests + `layers` + `assets`)
  - `target\release\djcraft.exe --smoke`: pass (`version: "0.3.0"`, `status: "ready"`, `tofu_free: true`, `command_catalog_count: 28`, `midi_profiles_count: 9`)
  - `target\release\djcraft-cli.exe status`: pass
  - `makensis /V2`: 0 errors -> `dist\djcraft-0.3.0-setup.exe` (7,905,266 bytes), uploaded to GitHub Release `v0.3.0`.

## 2026-11-20 - v0.1.0 Tier 4 Release & NSIS Build

- **Host:** Goliath (Windows 11, x64)
- **Toolchain:** Rust 1.99.0 (Cargo release profile), NSIS `makensis.exe` (`C:\Program Files (x86)\NSIS\makensis.exe`)
- **Phase 1 Audit (`TAURI_PRODUCTION_PITFALLS.md`):**
  - Pure-Rust egui ArtCraft app (no Tauri WebView, no PyInstaller sidecar; sections B-G N/A).
  - Section A / H-J verified: per-user NSIS (`RequestExecutionLevel user`), installs to `%LOCALAPPDATA%\Programs\DjCraft`, bundles `djcraft.exe`, `djcraft-cli.exe`, `README.md`, `HELP.md`, writes Start Menu shortcuts + clean HKCU uninstall keys, no running `djcraft*` processes locked files.
- **Gates:**
  - `cargo clippy --all-targets -- -D warnings`: pass (0 warnings)
  - `cargo test`: **25 passed, 0 failed** (including UDP loopback OSC round-trip for Mixxxxx video bridge)
  - `target\release\djcraft.exe --smoke`: pass (`menu_count: 8`, `help_tabs: 8`, `command_catalog_count: 19`, `dettato_sidecar_available: true`, `mixxxxx_binary_available: true`, `tofu_free: true`)
  - `target\release\djcraft-cli.exe mixxxxx-ping`: pass (`binary_found: true`, sent `/mixxxxx/ping` to `127.0.0.1:11119`)
  - `target\release\djcraft-mcp.exe` `tools/list`: pass (7 MCP tools)
- **Artifacts (`dist/`, gitignored):**
  - `djcraft.exe` (14,409,216 bytes)
  - `djcraft-cli.exe` (1,079,808 bytes)
  - `djcraft-mcp.exe` (665,600 bytes)
  - `djcraft-0.1.0-setup.exe` (4,163,540 bytes, LZMA solid)
  - `SHA256SUMS.txt` generated
- **Warnings / Notes:**
  - NSIS warning 7010 (`CHANGELOG.md` not present; `/nonfatal`, harmless).

## 2026-11-20 - v0.1.0 egui SOTA Polish Pass & NSIS Rebuild

- **UI Upgrades (`crates/djcraft-app/src/{theme,widgets,main}.rs`):**
  - Fleet `slate-950` (`#0a0d12` / `#101a2e` / `#263452`) dark visuals + crisp `slate-50` light visuals + bumped typography (`20px` Heading, `14.5px` Body, `13px` Monospace).
  - Vector-painted Sun/Moon theme toggle, clickable `100%` zoom reset pill, and `%LOCALAPPDATA%\djcraft\ui.json` preference persistence.
  - GPU-painted CDJ platters with strobe dots + BPM readout, scrolling dual-frequency waveforms with beatgrid ticks / loop bands / hot-cue pins, vertical stereo segmented VU meters, and 12-hour Camelot harmonic wheel ring.
  - Full 4-deck UI (bottom Decks C & D strip), inline Mixxxxx Video OSC dock, and slider-to-`Command::dispatch` undo on drag release.
  - Added mandatory `glyph_allowlist` Tofu Guard unit test scanning `main.rs`, `theme.rs`, and `widgets.rs`.
- **Gates:**
  - `cargo clippy --all-targets -- -D warnings`: pass (0 warnings)
  - `cargo test`: **26 passed, 0 failed** (25 core + `tests::glyph_allowlist`)
  - Rebuilt `dist/djcraft.exe` (14,508,032 bytes) and `dist/djcraft-0.1.0-setup.exe` (4,188,716 bytes) + `SHA256SUMS.txt`.

## 2026-11-20 - v0.1.0 Live WASAPI Audio, DSP/Beatgrid, 3-Band Kill EQ & Native Video Mixer

- **Audio & DSP (`4c6c647`, `d9a18ec`, `5738213`):**
  - Added `cpal 0.15.3` live WASAPI 4-deck output (`output.rs`), Master Loudness + Mute, per-deck Volume faders.
  - Added `symphonia 0.5.5` audio file decoding, Catmull-Rom varispeed, WSOLA keylock time-stretching, onset autocorrelation beatgrid detection + `Phase Sync`, real-time 3-band stereo kill EQ, and 10 ms `WaveformSummary` rendering (`dsp.rs`, `widgets.rs`).
  - Added native FFmpeg RGB24 video mixer + audio-reactive fallback + detachable projector viewport (`video.rs`, `main.rs`, `rfd 0.15.4`).
- **Gates:**
  - `cargo clippy --all-targets -- -D warnings`: pass (0 warnings)
  - `cargo test`: **34 passed, 0 failed** (33 core/audio/DSP/EQ/OSC + `tests::glyph_allowlist` scanning `main.rs`, `theme.rs`, `video.rs`, `widgets.rs`)
  - `makensis`: 0 warnings (`CHANGELOG.md` now bundled)
  - Rebuilt `dist/djcraft.exe` (16,624,640 bytes), `dist/djcraft-cli.exe` (1,112,576 bytes), `dist/djcraft-mcp.exe` (698,880 bytes), and `dist/djcraft-0.1.0-setup.exe` (4,812,249 bytes) + `SHA256SUMS.txt`.

## 2026-11-20 - v0.1.0 Crates (Serato/VDJ), Pro Console + Skins, Rane 12/72 MIDI, Transparent Stems, AI & Fleet Hub

- **Features (`dcebdde`, `4c3c046`, `a6d8519`):**
  - Persistent SQLite crates/subcrates (`crates_db.rs`) + Serato `.crate` & VirtualDJ `.vdjfolder`/`.m3u8` import/export (10 MCP tools total).
  - Pro DJ Console overhaul (`skins.rs`, `widgets.rs`, `main.rs`): 5 skins, stacked parallel waveforms, rotary knobs, vertical faders, MAG FOUR crossfader, 8 RGB MPC pads.
  - Hardware MIDI host (`midir 0.10.4`, `midi.rs`) with Rane Twelve MKII, Rane Seventy-Two MKII, Pioneer DDJ-FLX4, Hercules DJControl, and MIDI Learn.
  - Transparent `.djcraft-stems/` batch stemming + real-time 4-stem WAV WASAPI mixing, AI Booth Chat/Workflows (`ureq 2.12.1`, `fleet_ai.rs`), and Fleet Hub (`SpeechCraft`, `sfx-mcp`, `vfx-mcp`, `butterchurn-mcp`).
- **Gates:**
  - `cargo clippy --all-targets -- -D warnings`: pass (0 warnings)
  - `cargo test`: **41 passed, 0 failed** (40 core/audio/DSP/EQ/Crates/MIDI/Stems/AI + `tests::glyph_allowlist`)
  - `makensis`: 0 warnings
  - Rebuilt `dist/djcraft.exe` (20,634,112 bytes), `dist/djcraft-cli.exe` (3,266,560 bytes), `dist/djcraft-mcp.exe` (2,847,744 bytes), and `dist/djcraft-0.1.0-setup.exe` (7,239,756 bytes) + `SHA256SUMS.txt`.
