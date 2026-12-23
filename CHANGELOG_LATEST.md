# DjCraft v0.6.0

Changes since v0.5.0:

- Native DirectML GPU / CPU batch stemming (`Batch Stem Crate` & `Batch Stem Folder`) via `djcraft-stems` with cross-process `heavy.lock` (removes Python `demucs` runtime dependency from the GUI)
- Crates GUI views for Duplicate Track Finder and Live Setlist History (with `.txt` / `.cue` / `.csv` export)
- Live bidirectional MIDI LED output (`midir::MidiOutputConnection` diff-only LED sync)
- `Settings -> Stems & Models (GPU)` panel showing `models-v2` DirectML status + folder pack installer
- Deck 1-tap Stem Pads (`ACAP` / `INST` / `DRUMS` / `FULL`) and live Key Shift (`-12..+12` semitones) + 1-click Camelot `MATCH`
- ClubCraft Phase 2 analysis: Club Energy `1..=10`, non-destructive Auto-Cues (`Start`, `Mix In`, `Build`, `Drop`, `Break`, `Mix Out`), and Rekordbox XML Hot Cues `A..H` + `<TEMPO>` beatgrid import/export
- Storytold `craft-audio-dsp` master bus insert (`simple_eq`, -3 dB peak compressor, BS.1770 integrated loudness)
- Storytold `craft-i18n` shared plumbing with 6 embedded locale TSV catalogs (`de`, `es`, `fr`, `ja`, `ko`, `zh`)
- MCP `initialize` `protocolVersion` negotiation and expanded `HELP.md`

## Install

Download the per-user `djcraft-0.6.0-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums. The exes are unsigned:
Windows SmartScreen may ask, choose "More info" then "Run anyway".
