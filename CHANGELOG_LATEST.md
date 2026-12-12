# DjCraft v0.6.0

Changes since v0.5.0:

- feat(i18n): seed djcraft TSV catalogs, migrate render sites to tl_for
- feat(i18n): wire storytold craft-i18n shared plumbing (English-only)

## Install

Download the per-user `djcraft-0.6.0-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums. The owner's manual is attached as PDF
(print, A5) and EPUB (phone, tablet, e-reader). The exes are unsigned:
Windows SmartScreen may ask, choose "More info" then "Run anyway".

---

_Previous release notes, kept for reference (full history in CHANGELOG.md):_

# DjCraft v0.5.0

Changes since v0.4.0:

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

## Install

Download the per-user `djcraft-0.5.0-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums. The owner's manual is attached as PDF
(print, A5) and EPUB (phone, tablet, e-reader). The exes are unsigned:
Windows SmartScreen may ask, choose "More info" then "Run anyway".
