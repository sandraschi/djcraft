# Changelog

All notable changes to DJCraft are documented in this file.

## 0.7.4 - 2027-01-01

- fix(mcp): `djcraft-mcp mcp setup` could break a Codex `config.toml` in which the server was written with quotes or in an inline table
- fix(mcp): on Linux and macOS a private client file stays private and keeps its owner, and a linked one stays a link
- fix(mcp): a mapped network drive is refused as `--allow-path` at once. Before, it was registered and the server could open nothing in it
- change(ai): the list of Ollama models suggests `gemma4:12b` instead of `llama3.2`
- change(mcp): when setup leaves an entry as it was, the message says what `--force` overwrites. Removing an entry that is not there succeeds, also in a file with comments

## 0.7.3 - 2026-12-31

- change(app): the space skin is now called "Starship Console", its card style "Pill Bracket" and its backdrop "Starfield Warp". It looks the same. Settings and skin files with the earlier names keep working
- docs: README picture and Owner's Manual show the new names

## 0.7.2 - 2026-12-31

- Fixed: Copy and paste work with other programs, and web links open in the browser. Before, neither did. Languages such as Japanese and Chinese show up properly.
- fix(release): the programs start on a Windows without the Visual C++ runtime. Before, they needed `VCRUNTIME140.dll` and did not start on a fresh Windows
- fix(app): no console window flashes up when ffmpeg, demucs or another helper program runs
- docs: a task-oriented user guide (`docs/guide`), opened with Help > User Guide
- fix(core): the window opens when the MIDI service of Windows does not answer. The app waited for it without end; now it waits four seconds at most, says so on a rescan, and finds controllers once the service answers. `midi-list` and the MCP tools no longer hang either
- fix(audio): no crash on a computer without a sound device when the sound devices are asked for from more than one thread
- fix(mcp): the folder lock (`--allow-path`) holds. A path like `http://../../other/x`, a set file, a crate, a USB export or a link could lead out of the allowed folders, and a missing path was replaced by the server's own folder. Files are now checked in the form in which they are opened; unknown arguments are refused under a lock
- fix(mcp): `djcraft-mcp mcp setup` registers the client with the options it was given, so `--allow-path` and `--require-allow-path` are no longer lost. It ends with an error when an existing entry was left as it was
- fix(mcp): failures come back as errors, also inside `batch`: deck and mixer commands without a running window, a refused `djcraft_dispatch`, tag batches with failed tracks, and crate analysis with tracks that could not be read (new field `failed`)
- fix(mcp): labels: `djcraft_link_probe` (announces a tempo that a running DJCraft can follow) and `djcraft_crate_id3_read` (can save cues) are no longer marked read-only
- fix(mcp): `djcraft_crates_list` no longer adds the demo crates to an empty library

## 0.7.1 - 2026-12-26

- fix(app): the touch remote no longer drops requests that arrive a moment after the connection, as they do over Wi-Fi (Windows and macOS)
- fix(release): the macOS files are named `macos-arm64` instead of `macos-universal`; they were always built for Apple Silicon only

## 0.7.0 - 2026-12-25

- fix(installer): the installer and uninstaller ask to close DJCraft or its CLI when they are running; a silent run stops with exit code 2
- fix(release): the CI builds publish their checksums as `SHA256SUMS-ci-builds.txt`, so they no longer replace `SHA256SUMS.txt`; the MCP bundle no longer claims to have 3 tools
- feat(app): welcome screen on the craft 3-3-1 pattern: one line of identity, three starter cards (set up your gear, play, prepare your crates), three readiness pills from the running application (sound, controller, library) and a remembered "Show this welcome screen on startup". `Help -> Welcome Screen...` and `--welcome` open it again, Escape closes it. It stays away after a crash that reloads decks and when DJCraft is started on a named screen.
- feat(app): the three Warm Vintage skins are in the skin list from the start; nothing has to be written first. `--skin warm-vintage`, `warm-vintage-3d` or `warm-vintage-painted` picks one. A skin folder with the same name in the skins folder wins. "Save the current skin as a file" writes a folder with `atlas.png` when the skin has images. Replaces the three "Add Warm Vintage" buttons and the options `--vintage-skin`, `--vintage-3d-skin` and `--vintage-painted-skin`.
- feat(app): `--frame-times <n>` draws n frames, prints how long the processor worked on them and closes; the master is muted meanwhile.
- feat(app): Warm Vintage (painted). The third art set: every piece of the rendered set repainted in gouache by an image model (FLUX.2 klein 4B, Apache-2.0, run locally in ComfyUI) and cut back to the outline of the rendered piece, so it fits the same regions and colours. Pads and keys are painted once; their other states keep the same brush work. `Add Warm Vintage (painted)` in Settings, or `--vintage-painted-skin`. The atlas (about 470 KB) is built into DJCraft and listed in `ATTRIBUTION.md` as made with an image model; `tools/skin-art/warm_vintage_painted.py` makes it again
- feat(app): card plates of skins with images can be tiled. `"tile": true` in the `card` entry repeats the middle and the edges of the plate at their own size, every second copy mirrored, instead of stretching them; both Warm Vintage skins use it, so their wood grain no longer smears into bands on tall cards. Level meters, the hub of the platter and (with platter art) its resting ring now take their colours from the skin (`fader_slot`, `card_border`, primary text) instead of a fixed dark blue; a light skin keeps a dark well
- docs: removed table rows that earlier edits had put above the title of `README.md` and `docs/SKIN_FILES.md`; the button rows are now in the table of art entries
- feat(app): Warm Vintage (3D). The Warm Vintage pieces modelled and rendered in Blender: fluted knob with a brass collar and a domed cream top, bakelite keys, lamp pads, ridged fader caps, a lacquered walnut plate with a raised brass inlay and a record. Same regions and colours as the vector set, so both sit side by side in the skin list. `Add Warm Vintage (3D)` in Settings, or `--vintage-3d-skin`. The atlas (about 300 KB) is built into DJCraft; `tools/skin-art/warm_vintage_3d.py` renders it again
- feat(app): Warm Vintage, the first art set. `Add the Warm Vintage skin` in Settings, or `--vintage-skin`, writes the skin folder `warm-vintage`: walnut card plates with a brass inlay, cream radio knobs and fader caps, bakelite keys, lamp pads and a record with a cream label, with matching colours. The art is vector work drawn by code (`skin_vintage.rs`, shared drawing code in `skin_paint.rs`); no image file ships. Small skinned keys are now drawn slightly larger than their text box so the rim clears the letters
- feat(app): skins with images, buttons. The buttons of the console (deck transport, hot cue row, mixer, effects, sampler and video strip) are now `SkinButton` (`skin_button.rs`) and take a `button` entry from a skin folder: `off`, optional `hover` and `pressed` drawn as painted, `on` in greys multiplied by the colour of the lit button. Without button art they look as before. The sample skin has button images (its atlas is now 512 x 448). Buttons of menus, Settings, crates and setup are unchanged
- feat(app): skins with images, second step. A skin folder can now also paint channel and pitch faders, the crossfader, performance pads (one grey image per state, coloured by the pad), jog platters (a turning disc and a still overlay) and card backgrounds. Tracks, pads and cards stretch with fixed borders (`slice`). The sample skin is now `sample-steel-console` and covers all of these with images drawn by code. Buttons are not covered. Format: `docs/SKIN_FILES.md`
- refactor(app): knob, fader, crossfader, pads and platter moved from `widgets.rs` to `widget_controls.rs`; skin settings code to `skin_files_ui.rs`
- feat(app): skins with images, first step. A skin folder (`skins\<name>\skin.json` + `atlas.png`, format 2) can paint the rotary knobs from an image: a still cap and a pointer that turns with the value. Other controls keep their painted shapes. `Add the sample skin with images` in Settings, or `--sample-skin`, writes a working example whose knob image DJCraft draws itself. New dependency: `image` (PNG only), which was already in the build through eframe
- feat(app): skin files. A `.json` file in `%LOCALAPPDATA%\djcraft\skins` sets the colours of DJCraft and, if it names them, card decoration and backdrop. Settings has a `Skin files` block (pick, `Save the current skin as a file`, `Reload`); file skins also appear in the top-bar skin list and work with `--skin <file name>`. Files with broken colours or text that would be hard to read are not loaded, with the reason shown. Format: `docs/SKIN_FILES.md`. Plan for skins with images: `docs/BITMAP_SKINS_PLAN.md`
- feat(core,app,cli): play Plex tracks from the server when their files are not reachable. With `Play from the server` (Setup) or `plex-import --from-server` tracks are imported as `plex:...` and fetched into `plex-cache` (default limit 10 GB, oldest files removed first) when a deck loads them or analysis runs; later loads come from the cache. New `File -> Music Sources...` window and `djcraft-cli music-sources`: every music source with its state, the Plex cache size and a button to empty it; the commercial streaming services are listed as needing a partner agreement. New `docs/STREAMING_SERVICES.md` on why they are closed to DJCraft and what an agreement would ask
- feat(core,app,cli): Plex Media Server as a music source. `Setup -> Music -> Plex` connects to a server (default: the one on this computer), lists its music libraries to tick, and previews or imports them on a worker thread: files, tags, year, rating, play count and audio playlists, as crates under `Imported/Plex`. `djcraft-cli plex-check` and `plex-import [--library <name>]... [--all] [--path-from] [--path-to] [--dry-run] [--db] [--save]` do the same. The token comes from the `PLEX_TOKEN` environment variable or the saved `plex.json`, is sent as a header only and never appears in addresses, errors or command lines. Plex has no tempo, key or cues; analysis adds them
- feat(app,core,cli): Home workspace (`View -> Workspace -> HOME`, `djcraft --home`, shown after setup): what is ready (sound, headphones, controller, library), figures counted from the library database (tracks, playing time, share with tempo, key and hot cues, sets played), tempo and Camelot key charts, last added, most played, genres, and this session's audio dropouts. Demo tracks are not counted; recounts run on a worker thread. `djcraft-cli library-stats [--db <file>]` prints the same figures as JSON; the application starts there unless `config-set workspace` says otherwise (`live` for the console as before); after a crash it opens the console with the restored decks
- feat(core,app,cli): run Mixxx controller mappings with their JavaScript part (jog wheels, shift layers, pad modes, LED logic; `controller-scripts` feature, on by default in the application): `Load Mixxx mapping...` in the MIDI dock and `djcraft-cli controller-check <file>`. Plain bindings and LED outputs of a mapping also work in a build without the feature. The script engine runs on its own thread with loop and nesting limits; Mixxx's helper scripts are read from the user's Mixxx installation and are not bundled. All 142 MIDI mappings shipped with Mixxx 2.5.6 run without hardware, 118 without errors; no physical controller was tried (`docs/CONTROLLER_MAPPINGS.md`)
- feat(core,cli,mcp): import rekordbox device exports (the USB stick or SD card prepared for club players): tracks, playlist tree, beatgrid anchor, hot cues and memory cues from `PIONEER/rekordbox/export.pdb` and the analysis files. Format `rekordbox-usb`; setup finds such drives. Checked against public sample exports; cue reading has fixture tests only.
- feat(core,app,cli,mcp): whole-library import with tempo, key, rating, hot cues and playlists from the Mixxx database, VirtualDJ `database.xml`, Serato `database V2` and Engine DJ (`Database2/m.db`). Imports only fill empty fields, never overwrite, and can be previewed first. Setup finds the databases (including the per-drive VirtualDJ ones) and offers Preview and Import; `djcraft-cli library-import`; MCP `djcraft_crate_import` takes the new formats and `dry_run`. Serato and Engine DJ readers are tested with fixtures only.
- feat(app): first-run setup workspace - sound output and headphones, controller, music folders, and import from Serato, VirtualDJ, rekordbox XML and Traktor libraries found on the computer. Opens on first start, with `--setup`, or from `Settings -> Audio -> Run setup again`
- feat(app): controller hot-plug - a known controller (or the one used last time) connects on its own when plugged in, and an unplugged one is reported
- feat(app,core): music folders are saved, scanned on a worker thread into `Library/<folder>` crates, and rescanned for new files at every start (`CrateStore::sync_audio_folder`)
- feat(core): `dj_apps` module detects other DJ applications' libraries and imports the readable ones
- fix(app): the headphone device chosen in the GUI is saved and reopened at the next start; the picker showed a status sentence instead of the device name after a change
- fix(app): a `--screenshot` run no longer writes the session file or connects a controller
- feat(app): crash log. A panic on any thread writes message, location and backtrace to `%LOCALAPPDATA%\djcraft\crash\`; the next start names the log in the status bar
- feat(audio): the master and headphone streams reopen by themselves after the device is unplugged, the driver resets or no device was present at start (retry every 2 s, decks keep their state)
- feat(audio): dropout counter (`Settings -> Audio`); the audio callback waits briefly for the mix lock instead of dropping the buffer, survives a poisoned lock and a panic inside the callback, and no longer allocates per buffer
- feat(audio): the UI no longer shares the mix lock with the audio callback while a stream runs. Deck and mixer sync, track and stem swaps, FX, headphone mix and crossfader settings go through a command queue; replaced tracks are freed on the UI thread; pad and sequencer displays read a snapshot. `live-status` reports `audio_dropouts`
- feat(audio,app): master output device picker and buffer size (`Device default`, 64..2048 frames with latency in ms) in `Settings -> Audio`, saved in `ui.json` and settable with `djcraft-cli config-set master-device` / `audio-buffer`. A device that is not connected or refuses the buffer size falls back and says so
- fix(app): saving GUI preferences no longer drops `ui.json` keys set through `djcraft-cli config-set` (headphone device, recording format, DVS, AI endpoint)
- feat(app): tracks decode and analyse on a worker thread, so loading a deck (file dialog, crates, touch remote, Auto-DJ) no longer freezes the window
- feat(app): session restore. After a crash the decks are reloaded and parked, paused, at their last positions (`session.json`, autosaved every 5 s)

## 0.6.0 - 2026-12-23

Changes since v0.5.0:

- feat(app,audio,core): wire native DirectML GPU batch stemming (`Batch Stem Crate` / `Batch Stem Folder`), Crates GUI Duplicates + Setlist History views, live bidirectional MIDI LED feedback, `Settings -> Stems & Models` (`models-v2` pack installer), deck 1-tap Stem Pads (`ACAP` / `INST` / `DRUMS` / `FULL`) + Key Shift / Camelot `MATCH`, club Energy 1-10 + non-destructive Auto-Cues, and Rekordbox XML `A..H` cues + `<TEMPO>` beatgrid import/export
- feat(audio): integrate Storytold `craft-audio-dsp` master bus insert (flat `simple_eq`, -3 dB peak compressor, BS.1770 integrated loudness metering)
- fix(mcp): negotiate `protocolVersion` dynamically on `initialize`
- feat(i18n): wire Storytold `craft-i18n` shared plumbing and seed 6 locale TSV catalogs (`de`, `es`, `fr`, `ja`, `ko`, `zh`)
- docs(help): expand `HELP.md` with all seven Help Center sections and a fifth Get Started step

## 0.5.0 - 2026-12-08

Changes since v0.4.0 (commit subjects, newest first):

- style: cargo fmt for midi.rs and stems ops.rs
- chore(booklet): vendor self-contained booklet/EPUB generator and refresh clean PDF
- docs(booklet): add parallel EPUB 3 Owner's Manual and prominent README links
- docs(booklet): add 18-page A5 DesignCraft Owner's Manual with inline UI screenshots
- fix(start): make PowerShell 5.1 find its own modules again
- docs: DirectML fix via models-v2 (Split to Slice), measured GPU speeds, gaps and changelog
- stems: DirectML works - models-v2 rewrites Split as Slice (onnxruntime#21007); verdict keyed by model file; models-status reports pack; gpu_compare example; tools/dml
- docs: ClubCraft port log, attribution and notice for ported code and models, live stems docs, gaps, changelog
- app, cli, mcp: native live stems on deck load and STEMS button; stems/models CLI and MCP tools; xtask keeps ORT out of audio/core/wasm
- audio: progressive StemTrack and residual stem mix in the deck (unity = original bit-exact, missing chunks play the original)
- stems: add djcraft-stems, native HTDemucs/RoFormer separation ported from ClubCraft 9afec47 (ONNX Runtime, progressive, FLAC cache)
- docs: ClubCraft parity plan (live stemming first, phased, licence-checked)
- docs(install): use explicit 'Install djcraft from github sandraschi' prompt
- docs(djcraft): add all 5 crate sub-READMEs and link from root README
- feat(mcp-app): add Antigravity SEP-1865 dashboard (ui://djcraft/dashboard.html)
- feat(app,mcp): wire iPad PWA v2 telemetry, SynthCraft pads, stem XF, Traktor NML, smart crates, and setlist export
- feat(core,audio): add Traktor NML, Smart Crates, duplicates, setlist history, and stem crossfader
- feat(wasm): add bundler-free djcraft-wasm DSP engine and interactive HTML5 showcase site
- docs: sync README, HELP, in-app Help, and NEXTGEN_DJ_ROADMAP with Priorities 4-7
- feat(nextgen): add crossfader curves + limiter GR, SynthCraft Aux Return UDP, 3 flagship MIDI profiles + LED out, 24-thread crate analyzer, and CLI/MCP parity
- feat(nextgen): add roadmap, Rekordbox XML import/export, Camelot key/phrase analysis, NCC keylock, and on-deck GPU stems
- feat(bridge): add SynthCraft Pad Bridge (DJPD) and stereo Aux FX Send UDP stream (DJFX)
- feat(link): extend DJLK beacon with playing state, Camelot key, and 127.0.0.1:20809 SynthCraft loopback mirror
- feat(cli+mcp): add 4 ID3 Serato Markers2 cue-point CLI subcommands and MCP tools
- feat(id3): read/write Serato Markers2 GEOB cue points & metadata on import, cue edit, and crate batch
- feat(midi): default active controller profile to ReloopReady instead of RaneSeventyTwoMk2
- Fix stale MCP protocol version string 2024-11-05 to 2026-07-28
- feat(ui): move all toolbar controls into Menu Bar, hide Quick Toolbar by default, and sync Help and docs
- feat(ipad): add optional PIN passcode gate to Touch Remote for safe Tailscale Funnel use
- docs(ipad): document Tailscale tailnet and Tailscale Funnel remote access
- docs: sync README and sub-guides with v0.4.0 skins, Settings, Studio Beatmaker, smart cues, multi-provider AI, and iPad Touch Remote
- feat(ipad): add opt-in LAN Multi-Touch Remote PWA server for iPad and tablet control
- docs(beta): add v0.4.0 GPU screenshots to README and refresh Storytold beta proposal plan
- feat(cues): persist custom hot cue names, colors, and behaviors in SQLite and add CLI skin/settings flags
- docs(build): log v0.4.0 release and NSIS installer build

## [Unreleased]

### Added
- Master bus insert from storytold `craft-audio-dsp` (`d3eec80ea2925008f6ac10e5cd5f6206f7c96c00`): flat `simple_eq`, a peak compressor (threshold -3 dB, ratio 4:1, hard knee), and a BS.1770 integrated loudness reading on `AudioOutput::master_integrated_lufs`.

### Changed
- **Native live stem separation (`crates/djcraft-stems`, ported from ClubCraft)**: HTDemucs and Mel-Band RoFormer run in Rust on ONNX Runtime; no Python, no `demucs` install. Separation is progressive: a deck plays the original immediately and its stems take over chunk by chunk, starting at the playhead (Fast on Goliath's CPU: first stems under the playhead in about 10 s, a whole track at about 2x realtime). Results are cached by content hash as 8-channel FLAC in `%LOCALAPPDATA%\djcraft\Stems` (cache files are compatible with ClubCraft).
- **Residual stem mixing**: stem knobs now cut and boost the real track instead of replacing it with the sum of the stems. All knobs at full plays the original bit-exact (keylock included); regions not separated yet play the original and stems fade in where they are ready.
- CLI `stems-separate`, `stems-status`, `models-status`; MCP `djcraft_stems_separate`, `djcraft_stems_status`, `djcraft_models_status`.
- Models release `models-v1` (Demucs v4, Mel-Band RoFormer vocals, All-In-One; MIT), mirrored from ClubCraft without COCOLA. Install to `%LOCALAPPDATA%\djcraft\Models`.
- **GPU stem separation on Windows (DirectML)**: models release `models-v2` rewrites every `Split` node as `Slice` (ONNX Runtime's DirectML Split kernel returns outputs about 1e4 too large, microsoft/onnxruntime#21007). CPU results are bit-identical; DirectML now matches the CPU (68-101 dB) and Fast separates about 55x realtime on an RTX 4090. Tools and measurements in `tools/dml/`; `gpu_compare` example compares GPU and CPU stems on real audio.
- The DirectML self-check verdict is cached per model file (size, mtime), so new models are re-checked.

### Changed
- The deck STEMS button and track loading use native live separation. Legacy `.djcraft-stems/` sidecar WAVs still load (first) and keep working.

### Known gaps
- GPU separation needs the `models-v2` pack; with `models-v1` it stays on the CPU. CUDA and CoreML backends are not ported yet.
- `Batch Stem Crate` / `Batch Stem Folder` still call Python `demucs`; moving them to the native separator is next.

## [0.4.0] - 2026-11-23

### Added
- **Full-Window 2-Pane Settings Workspace (`WorkspaceMode::Settings`, `Ctrl+,`)**:
  - Replaced the cramped floating settings modal with a dedicated 2-pane Settings workspace (`Appearance & Skins`, `Booth Layouts`, `Audio & Headphone Cue`, `Decks & Beatgrid`, `MIDI & DVS Timecode`, `Auto-DJ & Recording`, `AI & External Bridges`).
- **7 Serato / VirtualDJ Favorite Booth Layout Presets**:
  - One-click **Layouts** menu & Settings presets: `Classic 2-Deck`, `Serato Vertical`, `Extended 4-Deck`, `Scratch / Battle Focus`, `Performance (Sampler + FX)`, `Library / Gig Prep`, and `Video / VJ Booth`.
- **New Skins, Bold Card Decorations & Visible Background Patterns (`skins.rs`, `theme.rs`)**:
  - Added **Star Trek LCARS**, **Baroque Velvet & Gold**, and **Synthwave Outrun** skins (9 curated skins total).
  - Added 5 card decoration styles (`Clean Flat`, `Bold Drop Shadow`, `Neon Outer Glow`, `Baroque Double Frame`, `LCARS Starfleet Bracket`) plus live sliders for Border Thickness, Card Opacity, Color Richness / Accent Boost, and Background Pattern Intensity.
  - Added **Starfield Warp (LCARS)** and **Baroque Gold Damask** animated/ornate backdrops and boosted contrast on all background patterns.
- **Waveform Magnification Controls (`widgets.rs`, `main.rs`)**:
  - Added `-` / Zoom dropdown (`Show All`, `1x`, `2x`, `4x`, `8x`, `16x`) / `+` / `ALL` controls on both horizontal parallel waveforms and vertical waveforms.
- **High-Visibility Scrubber Cue Flags & Right-Click Hot Cue Menu (`widgets.rs`, `main.rs`)**:
  - Upgraded overview scrubber cue markers with dark contrast halos, 2.8px stems, and colored top flag badges.
  - Right-clicking any `CUE 1..4` pad opens a context menu to rename the cue (`Intro`, `Drop`, `Break`, `Vocal`, `Outro`), pick from 8 vivid colors, assign special trigger behaviors (`Standard`, `Gate Hold`, `Auto-Loop 4 Bars`, `Cue & Pause`), or clear the cue.
- **Multi-Provider AI Booth Assistant (`fleet_ai.rs`, `docks.rs`, `settings.rs`)**:
  - Added Provider selector (`Ollama`, `LM Studio`, `OpenAI`, `Anthropic`, `Google Gemini`, `OpenRouter`, `Custom`), live model auto-discovery dropdown (`/api/tags` + `/v1/models`) with Refresh + custom override, and password-masked API key input with automatic env-var fallback.

### Fixed
- **Battle Mixer & Studio Beatmaker Layout (`battle_mixer.rs`, `studio_dock.rs`)**:
  - Switched wide Battle Mixer cards (`>= 640px`) to a balanced 2-column layout (Hardware Mixer left, Headphone PFL & Mix Recorder right) and scaled Studio Beatmaker step pads to fill card width, eliminating dead empty space in light and dark modes.

## [0.3.0] - 2026-11-22

### Added
- **Reloop Ready Hardware Profile & Auto-Detect (`midi.rs`)**:
  - Added built-in `ControllerProfileId::ReloopReady` profile and USB MIDI port auto-detection (`"Reloop Ready"`).
- **Live Loopback IPC, Full-Parity CLI (45 commands) & 35-Tool MCP Server (`ipc.rs`, `config.rs`, `cli.rs`, `djcraft-mcp`)**:
  - Shared `AppConfig` (`%LOCALAPPDATA%\djcraft\ui.json`) across `djcraft`, `djcraft-cli`, and `djcraft-mcp`.
  - Loopback TCP IPC (`%LOCALAPPDATA%\djcraft\live.port`) for live remote control of decks, mixer, crates, hot cues, video, and `Command::dispatch`.
- **Set Automation & Dani's Two-Room Setup (`set_and_rooms.rs`, `output.rs`)**:
  - Added `Set & Two-Room` dock tab with `.djset.json` Set Script Player (`0.5x / 1.0x / 2.0x`), live `REC Macro` recorder, and `Room2AudioOutput` (independent secondary WASAPI output + prepared crate autoplay).
- **Hands-Free AI Lighting Assistant (`lighting.rs`, `lighting_dock.rs`)**:
  - Pure Safe Rust Art-Net 4 (UDP `6454`) and sACN E1.31 (UDP `5568`) DMX512 engine synced to BPM, beat phase, and deck energy (`AutoClub`, `ChillWarm`, `TechnoStrobe`, `LaserTunnel`, `Blackout`) with fixture patcher, 32ch live preview, CLI/MCP controls, and [docs/LIGHTING_AND_LASER_GUIDE.md](docs/LIGHTING_AND_LASER_GUIDE.md).
- **Full-Track Overview Waveform, Quantize, Pitch Range & Auto-DJ (`dsp.rs`, `widgets.rs`, `main.rs`)**:
  - Added `WaveformSummary::overview_peaks`, `compute_auto_gain_linear`, and clickable `paint_overview_waveform` needle-drop bar on each hardware deck.
  - Added beatgrid `quantize` snapping on hot cues, configurable `+-8% / +-16% / +-50%` pitch fader range, and an **Auto-DJ** automix queue (`Auto-DJ` top-bar toggle) that loads the next crate track onto the idle deck and crossfades smoothly near outro.
- **Expanded Clean-Room MIDI Profiles + XML Mapper Importer (`midi.rs`, `docks.rs`)**:
  - Added built-in profiles for **Denon DJ SC6000 / Prime**, **Numark Mixtrack Pro FX**, and **Allen & Heath Xone:K2**, plus runtime `parse_mixxx_midi_xml` / `parse_vdj_mapper_xml` importers (`Import XML Mapper...`).
- **5-Tab Settings Modal (`Ctrl+,`) & Crate-Aware Booth Chat Drawer (`Ctrl+L`) (`settings.rs`)**:
  - Added unified `Settings` window (`Audio`, `Decks & Booth`, `MIDI & DVS`, `Auto-DJ & Rec`, `AI & Bridges`) and a toggleable right-hand `Chat` drawer with live Deck A/B + compatible crate track suggestions.

## [0.2.2] - 2026-11-22

### Added
- **DVS Timecode Vinyl (`djcraft-audio/src/dvs.rs`, `docks.rs`)**:
  - Added 100% Safe Rust (`#![forbid(unsafe_code)]`) quadrature stereo timecode decoder (`DvsDecoder` for `1000 Hz` / `2000 Hz` control vinyl) and live `cpal` audio input (`DvsInputStream`, `list_input_devices`).
  - Exposes audio input picker, carrier selector, Deck A/B routing, and live `LOCKED / NO SIGNAL` speed/pitch/dBFS telemetry in the MIDI & DVS dock.
- **Pure-Rust UDP Multicast Beat & Tempo Link (`djcraft-core/src/link.rs`, `main.rs`)**:
  - Added clean-room MIT/Apache-2.0 UDP multicast beat/tempo clock (`224.76.78.75:20808`, zero GPL) with `LinkEngine` and `LinkBeacon`, plus a top-bar `LINK` toggle pill showing peer count.
- **Daylight Booth Black Text & Visible Backdrops (`skins.rs`)**:
  - Set `DaylightBooth` `text_primary` to pure black (`#000000`) and `text_secondary` to `#0F1218`.
  - Upgraded `BrushedMetal` and `CarbonWeave` backdrop contrast/alpha so both textures remain clearly visible behind translucent panels.

## [0.2.1] - 2026-11-21

### Added
- **3-Band RGB Spectral Waveforms (`dsp.rs`, `widgets.rs`)**:
  - Upgraded `WaveformSummary` to 3-band spectral peaks (`<250 Hz` Crimson/Red, `250-2500 Hz` Emerald/Lime, `>2500 Hz` Electric Cyan) with white-hot transient cores at `1.5px` slice density, full-lane beatgrid/bar lines, active loop highlights, and colored hot-cue flags across both horizontal and vertical waveforms.
- **Per-File Autosaved Hot Cues (`crates_db.rs`, `main.rs`)**:
  - Added `track_cues` SQLite table in `%LOCALAPPDATA%\djcraft\crates.db` (`CrateStore::set_track_hot_cue`, `CrateStore::get_track_hot_cues`).
  - Hot cues (slots 1-4) are autosaved per audio track path when set and automatically restored whenever that track is loaded onto any deck.
- **Booth + Crate Split Workspace (`--booth-crate`)**:
  - Added `BOOTH + CRATE` workspace mode with center vertical waveforms, small (`78px`) interactive platters, hideable `FX Rack` / `Sampler` / `Video` strip, and lower 2-pane crate browser defaulting to the prepared gig crate.
- **Windows GUI & Cross-Platform Release (`v0.2.1`)**:
  - Added `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` so Windows release launches cleanly without a console window.
  - Removed sibling path dependencies, added `xtask ci` (`fmt`, `clippy`, `test`, `layers`, `assets`), verified cross-platform CI (`ubuntu-latest`, `macos-latest`, `windows-latest`), scrubbed RFC-0029 naming, gated external bridges opt-in, added AccessKit slider metadata + keyboard nudge on rotary knobs, and published `v0.2.1` (Linux/macOS/Windows binaries, `djcraft-0.2.1-setup.exe`, and `SHA256SUMS.txt`).

## [0.2.0] - 2026-11-21

### Added
- **6 Console Skins, Sparkle Club Underlay, 2/4-Deck Layout, Vinyl Scratching & i18n (`skins.rs`, `widgets.rs`, `i18n.rs`, `main.rs`)**:
  - Added **Shocking Pink Club** skin and fixed **Daylight Booth (Light)** to high-contrast deep ink (`#020617` / `#1E293B`).
  - Added 4 textured/dynamic underlays (`Solid`, `Brushed Metal`, `Carbon Weave`, animated `Sparkle Club`).
  - Added `2-DECK` (with `A/C` & `B/D` layer switchers) / `4-DECK` stacked layout toggle, interactive forward/reverse vinyl platter scratching (`-4x`..`+4x`), and 7-language i18n (`EN`/`DE`/`FR`/`ES`/`JA`/`KO`/`ZH`).
  - Fixed Deck B start/sync race via explicit `seek_gen` and end-of-frame `sync_audio_and_repaint()`.
  - Split README into lean root `README.md` + 4 focused guides in `docs/` (`AUDIO_AND_MIXING.md`, `CRATES_AND_GIG_PREP.md`, `SKINS_MIDI_AND_VIDEO.md`, `AI_FLEET_AND_MCP.md`) and expanded `HELP.md` + 8-tab Help Center.

## [0.1.0] - 2026-11-20

### Added
- **L1 Audio & Universal `Command::dispatch` Bus (`djcraft-audio`, `djcraft-core`)**:
  - Enforced `#![forbid(unsafe_code)]` across all workspace crates and eliminated `.unwrap()` from PCM synthesis.
  - Full 4-deck state (`DeckA`-`DeckD`), 4-slot hot cues, beat loops, demo crate library, 64-step Undo/Redo transaction stack, and Camelot `compatible_camelot_keys`.
  - Live Windows WASAPI 4-deck audio output (`cpal 0.15`), equal-power crossfader, soft-clip `tanh` limiter, Master Loudness slider + `MUTE`, and per-deck Volume faders.
  - Pure-Rust `symphonia 0.5` audio decoding (MP3, WAV, FLAC, OGG, M4A/AAC), Catmull-Rom varispeed resampling, WSOLA keylock time-stretching, onset autocorrelation beatgrid detection + `Phase Sync`, real-time 3-band kill EQ (`Low`/`Mid`/`High`), and 10 ms `WaveformSummary` real-audio waveforms.
  - 22-command `Command::catalog()` shared by GUI, CLI, and MCP stdio.
- **Native Video Mixer & Detachable Projector (`crates/djcraft-app/src/video.rs`)**:
  - External `ffmpeg` RGB24 frame-pipe decoder for `.mp4`/`.mkv`/`.mov`/`.webm` with companion video autoload and audio-reactive procedural visual fallback.
  - Crossfader alpha-blend preview + Brightness/Contrast/Saturation controls + detachable secondary projector viewport (`ctx.show_viewport_immediate`).
- **Dual-Bus Headphone PFL Pre-Cue & Lossless WAV/FLAC Mix Recording (`output.rs`, `recorder.rs`)**:
  - Added per-deck Pre-Fader Listen (`PFL A/B/C/D`), `Command::TogglePflCue`, and `Command::SetHeadphoneMix` (24-command L1 bus).
  - Added independent secondary WASAPI Headphone output stream (`AudioOutput::list_output_devices`, `set_headphone_device`) fed via a lock-light ring buffer, plus single-device Split Mono Cue (`L=Cue`, `R=Master`), Cue Volume, and Cue/PGM blend.
  - Added non-blocking live lossless 16-bit PCM WAV & FLAC (`ffmpeg`) master mix recording (`REC MIX` / `Rec As...`) saving to `%USERPROFILE%\Music\DJCraft_Recordings\`.
- **Dedicated 2-Pane Crates & Gig Prep Workspace (`crate_view.rs`, `crates_db.rs`)**:
  - Top bar workspace switch (`LIVE CONSOLE` | `CRATES & GIG PREP`) with full-width 2-pane file-oriented Crate/Subcrate tree (`+ Root`, `+ Sub`, `Rename`, `Duplicate`, `Delete`).
  - Persistent `Gig Order (#)` (`CrateSortField::ManualOrder`), `[::]` drag-drop row reordering, `^`/`v` nudge buttons, drag tracks onto crates, and Windows Explorer audio file/folder drag-and-drop import.
  - Hierarchical crates & subcrates (`%LOCALAPPDATA%\djcraft\crates.db`), Serato DJ binary `.crate` (UTF-16BE TLV + `%%` subcrates) & VirtualDJ `.vdjfolder`/`.m3u8` import/export, folder scanner, multi-field sorting, BPM & Camelot harmonic filtering, and per-track Symphonia/`dettato` analysis.
  - Transparent co-located `.djcraft-stems/<track>/{vocals,drums,bass,other}.wav` batch stemming + automatic real-time 4-stem WAV WASAPI mixing.
- **Pro DJ Console UI, 5 Skins & Hardware MIDI (`skins.rs`, `widgets.rs`, `midi.rs`)**:
  - 5 switchable skins (`Rane Seventy-Two Battle`, `Pioneer Club Dark`, `Serato Midnight`, `VirtualDJ Carbon`, `Daylight Booth`), stacked Parallel Waveforms banner, GPU-painted rotary knobs, vertical channel & pitch faders, MAG FOUR crossfader, and 8 RGB MPC pads per deck.
  - Pure-Rust `midir 0.10` USB MIDI controller host with auto-detect profiles for **Rane Twelve MKII**, **Rane Seventy-Two MKII**, **Pioneer DDJ-FLX4**, and **Hercules DJControl**, plus persistent in-app MIDI Learn.
- **AI Booth Chat, Workflows & Fleet Hub (`fleet_ai.rs`)**:
  - Local Ollama (`:11434`) / LM Studio (`:1234`) `/v1/chat/completions` booth assistant, instant NL command execution, Camelot harmonic setlist builder, DJ vocal drops (`speechcraft-cli` / Windows SAPI -> Deck C), and live connectors for `sfx-mcp` (`:11120`), `vfx-mcp` (`:11122`), and `butterchurn-mcp` (`:10878`).
- **Offline `kobimusic/dettato` Audio-to-MIDI Sidecar**:
  - Subprocess CLI adapter (`Command::AnalyzeTrackDettato`, `djcraft-cli analyze-dettato`, `djcraft_analyze_dettato`) parsing `<stem>.json` tuning cents, instrument tracks, and drum hit counts.
- **Pure-Rust `mixxxxx` Video OSC 1.0 Bridge**:
  - Zero-dependency UDP OSC client (`127.0.0.1:11119` in / `11118` out) supporting `/mixxxxx/ping` and `/deck/{1..4}/video_{enabled,fullscreen,brightness,contrast,saturation}`.
  - Exposed in GUI (`Commands` menu + inline Mixxxxx Video Dock), `djcraft-cli` (`mixxxxx-ping`, `mixxxxx-video`), and `djcraft-mcp` (`djcraft_mixxxxx_ping`, `djcraft_mixxxxx_video`).
- **Tier 4 `egui` 0.37 SOTA Desktop Workstation (`djcraft-app`)**:
  - Universal 8-menu Bookend bar (`File`, `Edit`, `View`, `Insert`, `Modify`, `Commands`, `Window`, `Help`) with `switch_on_hover`.
  - 10-item Help suite: fuzzy `Command Palette...` (`Ctrl+K`), `Keyboard Shortcuts...` (`F1`), 8-tab Help Center synced with `HELP.md`, `Licenses & Notices...`, and `About DJCraft`.
  - Fleet `slate-950` dark + `slate-50` light themes, bumped typography, vector-painted Sun/Moon toggle, `Ctrl+Wheel` zoom + clickable `100%` pill, and `%LOCALAPPDATA%\djcraft\ui.json` persistence.
  - GPU-painted CDJ platters, scrolling dual-frequency waveforms with beatgrid ticks / loop bands / hot-cue pins, vertical stereo VU meters, 12-hour Camelot harmonic wheel, and Decks C & D bottom strip.
  - Mandatory `tests::glyph_allowlist` Tofu Guard test (44 tests total passing, `cargo clippy --all-targets -- -D warnings` clean).
- **Packaging**:
  - Audited and built standalone release binaries (`djcraft.exe`, `djcraft-cli.exe`, `djcraft-mcp.exe`) and per-user NSIS installer (`dist/djcraft-0.1.0-setup.exe`) with `SHA256SUMS.txt` and `BUILD_LOG.md`.
