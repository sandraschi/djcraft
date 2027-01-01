# DjCraft v0.7.4

- Fixed: `djcraft-mcp mcp setup` could break the `config.toml` of Codex when DJCraft was already entered there with quotes or in an inline table.
- Fixed: on Linux and macOS a private settings file of an AI client stays private and keeps its owner, and a linked one stays a link.
- Fixed: a mapped network drive is refused as `--allow-path` at once. Before, it was registered and the server could open nothing in it.
- When setup leaves an entry as it was, the message says what `--force` overwrites. Removing an entry that is not there succeeds.
- The list of Ollama models suggests `gemma4:12b` instead of `llama3.2`.

## New in v0.7.3

- The space skin is now called "Starship Console", its card style "Pill Bracket" and its backdrop "Starfield Warp". It looks the same, and your settings and skin files keep working.
- The Owner's Manual is rebuilt with the new names.

## New in v0.7.2

- Fixed: Copy and paste work with other programs, and web links open in the browser. Before, neither did. Languages such as Japanese and Chinese show up properly.
- The programs start on a Windows without the Visual C++ runtime. Before, they needed `VCRUNTIME140.dll` and did not start on a fresh Windows.
- The window opens when the MIDI service of Windows does not answer; the app waited for it without end.
- No crash on a computer without a sound device.
- No console window flashes up when ffmpeg, demucs or another helper program runs.
- MCP server: the folder lock (`--allow-path`) holds, `mcp setup` keeps the lock you give it, and failures come back as errors. If you use the lock, run `djcraft-mcp mcp setup` again.
- A user guide, opened with Help > User Guide.

## New in v0.7.1

A small fix release on top of v0.7.0:

- The touch remote (phone or tablet) no longer drops a button press when the request arrives a moment late, as can happen over Wi-Fi. This affected Windows and macOS in all earlier versions with the touch remote
- The macOS files are now named `macos-arm64`. They were called `macos-universal` before, but have always been for Apple Silicon only; there is no build for Intel Macs

## New in v0.7.0

Changes since v0.6.0:

**Getting started**

- Welcome screen with three starter cards and live status of sound, controller and library. It can be turned off; `Help -> Welcome Screen...` opens it again
- First-run setup: sound output and headphones, controller, music folders, and import from the DJ programs found on the computer
- Home workspace: what is ready, library figures, tempo and key charts, sets played

**Music and imports**

- Whole-library import from Serato, VirtualDJ, rekordbox (XML and the USB stick or SD card made for club players), Traktor, Engine DJ and Mixxx, with tempo, key, rating, hot cues and playlists where the source has them
- Plex Media Server as a music source, including playing tracks from the server when the files are not reachable
- Music folders are remembered and checked for new files at every start
- Mixxx controller mappings run with their JavaScript part; a known controller connects by itself when it is plugged in

**Safer on stage**

- After a crash the decks are reloaded, paused, at their last positions, and a crash log is written
- Sound comes back by itself after a device is unplugged or its driver resets
- Loading a track no longer freezes the window; the window no longer shares a lock with the sound thread; dropouts are counted in `Settings -> Audio`
- Choose the sound output and buffer size in `Settings -> Audio`

**Looks**

- Three built-in Warm Vintage skins: drawn, rendered in 3D, and repainted by an image model
- Make your own: a `.json` file for colours, or a folder with one image for knobs, faders, pads, platters, cards and buttons. See `docs/SKIN_FILES.md`

**Changed**

- The installer asks you to close DjCraft when it is running, instead of stalling
- Every download now has a published checksum

The full list is in `CHANGELOG.md`.

## Install

Download the per-user `djcraft-0.7.4-setup.exe` (no admin rights, adds a
Start Menu entry and an uninstaller) or the plain `.exe` files below.
`SHA256SUMS.txt` lists the checksums of the Windows downloads made for this release,
`SHA256SUMS-ci-builds.txt` those of the files with a platform in their name, such as
`djcraft-linux-x64`. The exes are unsigned:
Windows SmartScreen may ask, choose "More info" then "Run anyway".
