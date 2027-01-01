# Getting started

This chapter takes you from installing DJCraft to mixing two tracks and recording your first transition in about ten minutes.

## Install DJCraft

Download the latest release from GitHub Releases:

- **Per-user Windows installer (recommended)**: run `djcraft-0.7.4-setup.exe`. It installs for your user account without requiring administrator privileges.
- **Plain Windows binaries**: unpack `djcraft.exe` (GUI), `djcraft-cli.exe` (command line) and `djcraft-mcp.exe` (MCP server).
- **Scripted install**: from the repo root, run `scripts/install-craft.ps1`.

Verify downloads against the `SHA256SUMS.txt` file published with each release.

## First launch and the Welcome Screen

When you start `djcraft.exe`:

1. Audio output starts automatically on your default output device. Look for the green `WASAPI:` device indicator in the mixer or open **File -> Settings... (`Ctrl+,`) -> Audio & Headphone Cue** to verify or switch devices.
2. The **Welcome Screen** (`Help -> Welcome Screen...` or `--welcome`) shows three starter cards (set up, play, prepare crates) and readiness checks for sound, controller and library. You can toggle "show on startup" there.

## Play and mix your first two tracks

1. **Load Deck A**: click `AUDIO` / `LOAD` on Deck A (supports MP3, WAV, FLAC, OGG, M4A), drag an audio file straight onto the window, or switch to **View -> Workspace -> BOOTH + CRATE** and click `A` on any track.
2. **Start playback**: click **PLAY** on Deck A (it turns green **PAUSE** while playing), or press `Space`.
3. **Check levels**: confirm the Deck A channel fader (`CH A`) is raised, Master Loudness (`MST`) is above 0%, `MUTE` is off, and the crossfader is centered (`0.0`) or toward Deck A.
4. **Load Deck B**: load a second track onto Deck B and click **PLAY** (or press `Shift+Space`).
5. **Match tempo and blend**: choose **Commands -> Auto-Sync BPM** (or **Phase Sync**), then glide the crossfader smoothly from Deck A to Deck B.
6. **Stop cleanly**: press `Esc` to stop all decks, or click **PAUSE** on each deck.

## Record a short mix

1. Open **Settings -> Auto-DJ & Recording** (or the mixer recorder controls) and pick `WAV` (16-bit PCM, zero external dependencies) or `FLAC` (uses `ffmpeg` if installed on `PATH`).
2. Click **REC MIX** to start recording into `%USERPROFILE%\Music\DJCraft_Recordings\` (or use **Rec As...** to pick a folder).
3. Click **REC MIX** again to stop and flush the file cleanly to disk.

## Next steps

- Explore the layout options and skins in [The workspace](workspace.md).
- Set up headphone pre-cueing (PFL) and stems in [Mixing, decks, stems and recording](mixing-and-decks.md).
- Scan your music folders and analyze BPM/Camelot keys in [Crates, harmonic prep and library import](crates-and-gig-prep.md).
