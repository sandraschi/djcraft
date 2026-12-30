# Troubleshooting, FAQ and shortcuts

## Common issues and quick fixes

### A track is loaded on Deck B (or C/D) but I hear nothing
1. Check that **PLAY** is active (button shows green **PAUSE**).
2. Raise the deck's channel volume fader (`CH B`) and confirm `MST` Master Loudness is above 0% and `MUTE` is off.
3. Check the crossfader position: if it is pulled full left (`-1.0`), Deck B is cut out. Double-click the crossfader to center it at `0.0`.
4. Confirm your output device in **Settings -> Audio & Headphone Cue**.

### Headphones play the same mix as the speakers
- With a **USB DJ audio interface or two outputs**: select the second output under Headphone Device in **Settings -> Audio & Headphone Cue**, turn `SPLIT` off, and click **PFL** on the deck you want to cue.
- With a **single laptop headphone jack + DJ splitter cable**: leave Headphone Device on `Off / Split Cue` and turn **SPLIT: ON** (Left = Mono PFL, Right = Mono Master).

### Stem knobs do not separate audio
- Stems require the models pack in `%LOCALAPPDATA%\djcraft\Models`. Without it, DJCraft reports that stem models are missing instead of failing silently.
- For zero live CPU overhead during a gig, pre-render sidecar stems via **Batch Stem Crate** or **Batch Stem Folder...** (stored in `.djcraft-stems/`).

### FLAC recording or video playback falls back or will not play
- Native video playback and FLAC mix transcoding require `ffmpeg` on your system `PATH`.
- If `ffmpeg` is not installed, mix recording automatically falls back to lossless 16-bit `WAV`.

### Where are my settings, crates, hot cues and skins stored?
- **UI settings**: `%LOCALAPPDATA%\djcraft\ui.json`
- **Crates, library & hot cues**: `%LOCALAPPDATA%\djcraft\crates.db` (back this file up before swapping gig laptops)
- **Custom skins**: `%LOCALAPPDATA%\djcraft\skins\`
- **Stem models**: `%LOCALAPPDATA%\djcraft\Models\`
- **Mix recordings**: `%USERPROFILE%\Music\DJCraft_Recordings\`

### Network and safety notes
- **Protect your hearing and PA**: audition tracks with PFL before raising channel faders and keep master output below clipping.
- **iPad Touch Remote (`:14119`)**: always set a PIN in **Settings -> AI & External Bridges** when on a shared venue network.
- **UDP Link (`224.76.78.75:20808`)**: uses local LAN multicast; allow DJCraft through your firewall if peers do not see each other.

---

## Keyboard and mouse shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Space` | Play / Pause Deck A |
| `Shift + Space` | Play / Pause Deck B |
| `Esc` | Stop All Decks (or exit Settings back to the booth) |
| `Ctrl + K` | Open Command Palette |
| `F1` | Open Keyboard Shortcuts |
| `Ctrl + ,` | Open full-window Settings |
| `Ctrl + L` | Toggle Booth AI & Crate Chat Drawer |
| `Ctrl + Z` / `Ctrl + Y` | Undo / Redo (64-step mixer history) |
| `Ctrl + Mouse Wheel` | Zoom UI |
| `Ctrl + 0` | Reset UI zoom to 100% |
| Double-click knob / fader / crossfader | Reset control to neutral |
| `Arrow` keys / `Home` / `0` | Nudge a focused rotary knob |
