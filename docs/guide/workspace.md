# The workspace

DJCraft is menu-first so the booth stays uncluttered during a set. Every panel toggle, layout preset and skin is reachable from the top menu bar or the Command Palette (`Ctrl+K`).

![DJCraft Live Console and LCARS skin](../images/djcraft-lcars.png)

## Workspaces (`View -> Workspace`)

Switch between focused full-window views depending on what you are doing:

- **HOME** (`--home`): readiness dashboard for sound, headphones, controller and library, plus library statistics (tracks, playing time, tempo/key/hot-cue coverage), BPM and Camelot charts, recently added, most played, genres, sets played and audio dropouts.
- **LIVE CONSOLE**: full performance booth with decks, waveforms, mixer, FX and optional video/sampler strips.
- **BOOTH + CRATE** (`--booth-crate`): split view combining live decks with your crate browser so you can audition and load tracks (`A`, `B`, `C`, `D`) without leaving the booth.
- **CRATES & GIG PREP** (`--crates`): dedicated 2-pane library manager for crate organization, parallel analysis, smart crates and imports.
- **SETTINGS** (`Ctrl+,` or `--settings`): full-window 2-pane Settings workspace. Press `Esc` to return to the booth.

![DJCraft Full-Window Settings Workspace](../images/djcraft-settings.png)

## Booth layout presets (`View -> Booth Layouts`)

Instead of dragging panels manually, pick one of the 7 built-in layouts:

1. **Classic 2-Deck**
2. **Serato Vertical**
3. **Extended 4-Deck**
4. **Scratch / Battle Focus**
5. **Performance (Sampler + FX)**
6. **Library / Gig Prep**
7. **Video / VJ Booth**

You can also toggle individual panels under **View**: `4-Deck Layout`, `Parallel Waveforms`, `Vertical Waveforms (between decks)`, `Live Video Strip`, `Live Sampler Strip (4x8)`, `Deck A`, `Deck B`, `Decks C & D Strip`, and `Show Quick Toolbar` (hidden by default to keep the top chrome clean).

## Skins, backdrops and custom skin files

Switch looks live from **View -> Console Skin** or **Settings -> Appearance & Skins**:

- **9 built-in skins**: `Battle Console`, `Club Dark`, `Midnight Booth`, `Carbon Deck`, `Shocking Pink Club`, `Daylight Booth (Light)`, `Star Trek LCARS`, `Baroque Velvet & Gold` and `Synthwave Outrun`.
- **Warm Vintage image skins**: built-in walnut/brass/cream variants (`warm-vintage`, `warm-vintage-3d`, `warm-vintage-painted`).
- **6 backdrops**: `Solid`, `Brushed Metal`, `Carbon Weave`, `Sparkle Club`, `Starfield Warp (LCARS)` and `Baroque Gold Damask` with a live Pattern Intensity slider.
- **5 card decoration styles**: `Clean Flat`, `Bold Drop Shadow`, `Neon Outer Glow`, `Baroque Double Frame` and `LCARS Starfleet Bracket`, plus Border Thickness, Card Opacity and Color Boost sliders.
- **Custom skin files**: save any skin as a starting `.json` file under `%LOCALAPPDATA%\djcraft\skins`, or use a skin folder with `skin.json` and `atlas.png` (see [docs/SKIN_FILES.md](../SKIN_FILES.md)). Unreadable color combinations are refused automatically.

## Command palette, zoom and languages

- **Command Palette (`Ctrl+K`)**: search and trigger any engine command by name.
- **UI Zoom**: `Ctrl + Mouse Wheel` to zoom, `Ctrl + 0` to reset to 100%.
- **Languages (i18n)**: 7 interface languages (`EN`, `DE`, `FR`, `ES`, `JA`, `KO`, `ZH`), saved in `%LOCALAPPDATA%\djcraft\ui.json`.
- **Undo / Redo**: `Ctrl+Z` and `Ctrl+Y` step through a 64-step mixer history.
