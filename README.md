# DJCraft

![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)
![Rust 1.90+](https://img.shields.io/badge/rust-1.90%2B-orange?logo=rust)
![MCP stdio](https://img.shields.io/badge/MCP-stdio-purple)
![ArtCraft harness](https://img.shields.io/badge/ArtCraft-harness-green)

**DJCraft Pro** is a local-first, 100% Safe Rust (`#![forbid(unsafe_code)]`) 4-deck audio + video DJ workstation, vinyl scratch engine, 4-stem mixer, MIDI controller host, and Camelot harmonic performance studio. GUI (`djcraft.exe`), CLI (`djcraft-cli.exe`), and MCP (`djcraft-mcp.exe`) all share one L1 `Command::dispatch` bus.

> **User Guide & Owner's Manual**: Start with the task-oriented [**User Guide**](docs/guide/index.md), or download the offline [**EPUB 3 e-book**](https://github.com/sandraschi/djcraft/releases/download/v0.5.0/djcraft-manual-v0.5.0.epub) (Apple Books, Kindle, Kobo, Calibre) or [**Print-Ready A5 PDF**](https://github.com/sandraschi/djcraft/releases/download/v0.5.0/djcraft-manual-v0.5.0.pdf) ([source files](docs/booklet/)).

---

## Screenshots

| Live Console (Battle Dark) | Star Trek LCARS + Starfield Warp |
| :---: | :---: |
| ![DJCraft Live Console](docs/images/djcraft-battle.png) | ![DJCraft LCARS](docs/images/djcraft-lcars.png) |
| **Full-Window Settings (Baroque Velvet & Gold)** | **Crates & Gig Prep (2-Pane)** |
| ![DJCraft Settings Workspace](docs/images/djcraft-settings.png) | ![DJCraft Crates & Gig Prep](docs/images/djcraft-crates.png) |

Generate fresh local screenshots of all views into `docs/images/`:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\capture-screenshots.ps1
```

---

## Install

Tell Claude, Cursor, Antigravity, or OpenCode: **Install djcraft from github sandraschi.**

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\install-craft.ps1
```

Or download the per-user Windows installer (`djcraft-0.7.2-setup.exe`) or plain Windows binaries from [GitHub Releases](https://github.com/sandraschi/djcraft/releases/latest).

---

## Feature Matrix & Sub-Guides

| Area | Status | Guide |
| :--- | :--- | :--- |
| 4-Deck Audio, 3-Band RGB + Overview Waveforms + Phrase Ribbons, Native Camelot Key Analysis, NCC Keylock, Crossfader Curves + **Stem-Aware Neural Crossfader** (`FULL`/`VOC`/`DRM`/`BASS`/`INST`) + Limiter GR, 1-Click GPU 4-Stems, Vinyl Scratching, DVS, Auto-DJ, 3-Pack FX, 4x8 Sampler, Dual-Bus PFL & WAV/FLAC Rec | **Implemented** | [docs/AUDIO_AND_MIXING.md](docs/AUDIO_AND_MIXING.md) |
| Dedicated 2-Pane Crates & Gig Prep UI, `BOOTH + CRATE` Split View, 24-Thread Parallel Crate Analyzer, **Smart Crates & Duplicate Detector**, **Live Setlist History** (`.txt`/`.cue`/`.csv`), Autosaved Smart Hot Cues, Serato `.crate`/ID3, VirtualDJ, **AlphaTheta Rekordbox XML** & **Traktor Pro 4 NML** Import/Export, whole-library import with tempo, key and cues from the Mixxx and VirtualDJ databases and rekordbox device exports (Serato `database V2` and Engine DJ: Partial, fixture-tested only) | **Implemented** | [docs/CRATES_AND_GIG_PREP.md](docs/CRATES_AND_GIG_PREP.md) |
| 9 Skins (incl. LCARS, Baroque, Synthwave, Daylight), 5 Card Decor Styles, 6 Bold Backdrops, 7 Layout Presets, Full-Window Settings (`Ctrl+,`), **12 MIDI Profiles** (incl. DDJ-FLX10, XDJ-AZ, S4 MK3) + LED Out + XML Import, UDP Link & Video | **Implemented** | [docs/SKINS_MIDI_AND_VIDEO.md](docs/SKINS_MIDI_AND_VIDEO.md) |
| Multi-Provider AI Chat (`Ctrl+L`), **iPad Multi-Touch Remote PWA v2** (Live Overview Waveforms + Master VU + SynthCraft Pads + Stem XF + PIN on `:14119`), **SynthCraft Live Bridge** (`DJLK`/`DJPD`/`DJFX` Send + Aux Return `:20811`), Full-Parity CLI & **50-Tool MCP Server** | **Implemented** | [docs/AI_FLEET_AND_MCP.md](docs/AI_FLEET_AND_MCP.md) |
| Hands-Free AI Lighting Assistant (Art-Net 4 UDP `6454` & sACN E1.31 UDP `5568`, BPM/Energy Sync, Fixture Patcher & Budget Gear Guide) | **Implemented** | [docs/LIGHTING_AND_LASER_GUIDE.md](docs/LIGHTING_AND_LASER_GUIDE.md) |
| Skin files: colours, card decoration and backdrop from `.json` files in `%LOCALAPPDATA%\djcraft\skins` (Settings -> Skin files, top-bar skin list, `--skin <file>`), saved from any skin as a start; unreadable colour combinations are refused | **Implemented** | [docs/SKIN_FILES.md](docs/SKIN_FILES.md) |
| Skins with images: a skin folder with `skin.json` and `atlas.png` paints knobs, faders, crossfader, pads, platters, card backgrounds and the console buttons from the image (stretching without smeared borders); controls without an image keep their painted shapes; a sample skin can be written from Settings or with `--sample-skin`. Built in and in the skin list from the start: Warm Vintage (walnut, brass, cream, drawn by code), the same set rendered in 3D (Blender) and the same set repainted by an image model (`--skin warm-vintage`, `warm-vintage-3d`, `warm-vintage-painted`). Card plates can be repeated instead of stretched (`tile`), so wood grain keeps its scale; level meters, platter hub and resting platter ring take their colours from the skin. Buttons outside the console (menus, Settings, crates) stay plain; the sample art is a stand-in drawn by code | **Partial** | [docs/SKIN_FILES.md](docs/SKIN_FILES.md) |
| Skins with images: online skin gallery | **Planned** | [docs/BITMAP_SKINS_PLAN.md](docs/BITMAP_SKINS_PLAN.md) |
| Plex Media Server as a music source: connect in `Setup -> Music -> Plex` or with `djcraft-cli plex-check` / `plex-import`, choose the music libraries, import files, tags, ratings, play counts and audio playlists as crates under `Imported/Plex`; path mapping for music on another machine | **Implemented** | [docs/CLI_AND_MCP.md](docs/CLI_AND_MCP.md) |
| Plex tracks played from the server when the files are not reachable: fetched into a cache (default 10 GB, oldest first out) on load or analysis (`Play from the server`, `plex-import --from-server`) | **Implemented** | [docs/STREAMING_SERVICES.md](docs/STREAMING_SERVICES.md) |
| Music Sources window (`File -> Music Sources...`, `djcraft-cli music-sources`): every source with its state, Plex cache size and emptying | **Implemented** | [docs/STREAMING_SERVICES.md](docs/STREAMING_SERVICES.md) |
| OpenSubsonic servers (Navidrome and others), Jellyfin; Plex sign-in in the application (the token is entered by hand) | **Planned** | [docs/STREAMING_SERVICES.md](docs/STREAMING_SERVICES.md) |
| Commercial streaming services (Beatport, TIDAL, SoundCloud, Spotify, Apple Music): each needs a written partner agreement, DJCraft has none; the application reports them as not available | **Planned** (blocked) | [docs/STREAMING_SERVICES.md](docs/STREAMING_SERVICES.md) |
| Welcome screen: three starter cards (set up, play, prepare crates), readiness of sound, controller and library, remembered "show on startup" (`Help -> Welcome Screen...`, `--welcome`) | **Implemented** | [docs/CLI_AND_MCP.md](docs/CLI_AND_MCP.md) |
| Home workspace: readiness of sound, headphones, controller and library; library figures (tracks, playing time, tempo, key and hot cue coverage), tempo and Camelot key charts, last added, most played, genres, sets played, audio dropouts (`View -> Workspace -> HOME`, `--home`) | **Implemented** | [docs/CLI_AND_MCP.md](docs/CLI_AND_MCP.md) |
| Mixxx controller mappings with their scripts (jog wheels, shift layers, LEDs; checked without hardware only) | **Partial** | [docs/CONTROLLER_MAPPINGS.md](docs/CONTROLLER_MAPPINGS.md) |
| Standalone Release & Per-User NSIS Installer (`SHA256SUMS.txt`) | **Implemented** | [BUILD_LOG.md](BUILD_LOG.md) |
| Bundler-Free WebAssembly DSP (`crates/djcraft-wasm`, `wasm32-unknown-unknown`) & Live Interactive HTML5 DJ Booth Showcase | **Implemented** | [docs/site/index.html](docs/site/index.html) |
| Studio Owner's Manual (Reflowable EPUB 3 for iPhone/Kindle + Print-Ready DesignCraft A5 PDF with inline UI screenshots) | **Implemented** | [djcraft-manual-v0.4.0.epub](docs/booklet/djcraft-manual-v0.4.0.epub) · [djcraft-manual-v0.4.0.pdf](docs/booklet/djcraft-manual-v0.4.0.pdf) · [`.designcraft`](docs/booklet/djcraft-manual-v0.4.0.designcraft) |
| Out-of-Process CLAP & VST3 Audio Plugin Host Sidecar (crash-isolated FX/Master chain for Kilohearts, Airwindows, FabFilter, Valhalla, ShaperBox) | **Planned** | [docs/TIERED_PLAN.md](docs/TIERED_PLAN.md) |

---

## Quick Verification

```powershell
# Full CI gate (fmt, clippy, 254 workspace tests, layer & asset checks)
cargo run -p xtask -- ci

# Headless smoke verification
.\target\release\djcraft.exe --smoke
```

See also: [HELP.md](HELP.md) | [CHANGELOG.md](CHANGELOG.md) | [docs/TIERED_PLAN.md](docs/TIERED_PLAN.md) | [BUILD_LOG.md](BUILD_LOG.md).

Crate sub-READMEs: [`djcraft-core`](crates/djcraft-core/README.md) · [`djcraft-audio`](crates/djcraft-audio/README.md) · [`djcraft-mcp`](crates/djcraft-mcp/README.md) · [`djcraft-app`](crates/djcraft-app/README.md) · [`djcraft-wasm`](crates/djcraft-wasm/README.md).

---

## Lineage - the Storytold craft-app pattern

Storytold ArtCraft ([storytold/artcraft](https://github.com/storytold/artcraft) - "the IDE for artists") was the starting point. Each craft app ships headless-first native Rust binaries sharing one L1 command bus across GUI, CLI, and MCP stdio.
