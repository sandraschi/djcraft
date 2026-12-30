# MIDI controllers, DVS and live bridges

DJCraft connects to hardware DJ controllers, timecode turntables, network beat-sync peers, tablets, lighting rigs and sibling Craft apps.

## Hardware MIDI controllers (`Settings -> MIDI & DVS Timecode`)

- **12 built-in profiles**: includes Pioneer DDJ-FLX4, DDJ-FLX10, XDJ-AZ, Rane Twelve / Seventy-Two MKII, Hercules DJControl, Denon DJ SC6000 / Prime, Numark Mixtrack Pro FX, Traktor S4 MK3 and Allen & Heath Xone:K2, with MIDI LED output support.
- **Persistent MIDI Learn**: map any button, fader or rotary encoder to a DJCraft control and save the mapping automatically.
- **XML & Mixxx mapper import**: click **Import XML Mapper...** to load your own local VirtualDJ or Mixxx `.xml` controller mappings (Mixxx script support for jog wheels, shift layers and LEDs is partial; see [docs/CONTROLLER_MAPPINGS.md](../CONTROLLER_MAPPINGS.md)).

## DVS Timecode Vinyl

Drive Deck A or Deck B directly from real turntables:

1. Connect your turntable phono preamp or line-in DJ audio interface.
2. Open **Settings -> MIDI & DVS Timecode** (or the `MIDI Controllers` dock).
3. Select the input device, choose `1000 Hz` or `2000 Hz` control vinyl, assign Deck A or Deck B, and click **Start DVS** to control pitch and forward/reverse scratching from vinyl.

## UDP Link Sync

Choose **Commands -> Enable/Disable Link Sync (UDP)** to join the local multicast tempo/phase group (`224.76.78.75:20808`) on your LAN for clean-room peer beat sync.

## iPad Multi-Touch Remote PWA (`:14119`)

Control DJCraft wirelessly from an iPad or tablet on your local network:

- Enable bridges in **Settings -> AI & External Bridges** and set a **PIN** before playing on a shared network.
- Open the reported LAN URL on port `14119` in Safari or Chrome for live overview waveforms, master VU meters, stem crossfader controls and SynthCraft pads.

## SynthCraft Live Bridge (`:20811`)

When running **SynthCraft** alongside DJCraft, the live bridge (`DJLK` / `DJPD` / `DJFX` Send + Aux Return on port `20811`) syncs tempo with DJCraft and lets you trigger SynthCraft stems and pads straight into your mix.

## AI Lighting Assistant (Art-Net & sACN)

Drive DMX fixtures synced to your live BPM and track energy over **Art-Net 4** (UDP `6454`) or **sACN E1.31** (UDP `5568`) with the built-in fixture patcher. For budget DMX gear recommendations and laser safety rules, read [docs/LIGHTING_AND_LASER_GUIDE.md](../LIGHTING_AND_LASER_GUIDE.md).

## Booth AI & Crate Assistant (`Ctrl+L`)

Press `Ctrl+L` (or choose **Commands -> Show/Hide Booth AI Chat Drawer**) to open the side drawer:

- Shows live Deck A/B status and 1-click Camelot harmonic crate matches (`-> B`).
- Runs fast offline natural-language commands (`sync`, `auto dj on`, `load compatible`, `kill bass a`) with zero network calls.
- Optionally connects to any OpenAI-compatible LLM endpoint configured in **Settings -> AI & External Bridges** (note: messages you send in LLM mode go to that endpoint).
