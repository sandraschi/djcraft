# Mixing, decks, stems and recording

DJCraft runs a 4-deck real-time audio engine (`djcraft-audio`) with zero `unsafe` Rust and strict parameter clamping so accidental drags never blow out your output.

![4-deck live console view](../images/live-console-shocking-pink-4deck.png)

## 3-band RGB waveforms and beatgrid controls

- **Spectral coloring**: Low frequencies (`<250 Hz`) render in crimson/red, Mids (`250-2500 Hz`) in emerald/lime, and Highs (`>2500 Hz`) in electric cyan with bright transient cores, beatgrid/bar lines, active loop bands and colored hot-cue flags.
- **Overview needle-drop**: click or drag anywhere on the full-track overview strip below a deck header to jump immediately.
- **Quantize & pitch range**: turn on beatgrid hot-cue **Quantize** and choose `+-8%`, `+-16%` or `+-50%` pitch fader range in **Settings -> Decks & Beatgrid**.
- **LUFS Auto-Gain**: gentle automatic loudness normalization on track load (toggle in **Settings -> Audio & Headphone Cue**).

## Vinyl platter scratching and Keylock

- **Interactive platter**: drag any deck's motorized jog platter left or right to scratch forward or in reverse (`-4x` to `+4x` speed) with smooth Catmull-Rom varispeed audio.
- **Keylock (`KEYLOCK` / `VINYL`)**: switch between classic pitch-coupled varispeed and Master Tempo keylock (keeps musical pitch constant while changing BPM).
- **Knob precision**: double-click any knob, fader or crossfader to reset to neutral; use `Arrow` keys, `Home` or `0` to nudge a focused rotary knob.

## Crossfader, stems and neural crossfading

- **Stem-Aware Neural Crossfader**: switch the crossfader mode between `FULL`, `VOC` (vocals), `DRM` (drums), `BASS` and `INST` (instruments) to blend individual stems across decks.
- **4-Stem mixer (`VOC`, `DRM`, `BAS`, `OTH`)**: separate tracks into 4 stems on demand or pre-compute hidden sidecar WAV stems in `.djcraft-stems/` via **Batch Stem Crate** / **Batch Stem Folder...** so decks load stems immediately without live CPU spikes.
- **Stem models**: place the stem models pack in `%LOCALAPPDATA%\djcraft\Models`. If models are missing, DJCraft tells you clearly rather than failing silently.

## FX rack, color filter and 4x8 sampler

- **Per-deck color filter & dual 3-slot FX rack**: BPM-synced effects chains assignable per deck.
- **Collapsible 4x8 Live Sampler**: toggle from **View -> Live Sampler Strip (4x8)** for 4 banks of 8 one-shot or loop slots.

## Headphone pre-cueing (PFL)

Click **PFL** on any deck to audition it pre-fader, even when its channel fader is down or the crossfader is on the opposite side. Two monitoring setups are supported in **Settings -> Audio & Headphone Cue**:

1. **Dual-Device Stereo PFL**: pick a dedicated headphone or USB DJ interface output. Main output stays full stereo while headphones get stereo PFL plus a `Cue/PGM` blend knob.
2. **Single-Device Split Mono Cue**: leave Headphone Device on `Off / Split Cue` and turn **SPLIT: ON**. Left ear carries Mono PFL Cue and Right ear carries Mono Master for a standard DJ splitter cable.

## Recording your mix

- Select `WAV` (16-bit PCM) or `FLAC` (transcoded via `ffmpeg` if on `PATH`, otherwise falls back to WAV) in **Settings -> Auto-DJ & Recording**.
- Click **REC MIX** to write directly to `%USERPROFILE%\Music\DJCraft_Recordings\`, or **Rec As...** to choose a destination.
- Always check deck levels with PFL before raising a channel fader and watch the master limiter gain reduction (GR) meter so scratching and FX boosts do not clip the PA.
