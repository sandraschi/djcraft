# Controller mappings from Mixxx

Status: **Partial** (2026-12-23). The runtime works and was checked against every MIDI mapping
of the Mixxx 2.5.6 installed on the development machine, without hardware. It has not been
tried with a controller in the hands yet. Read "What was checked" before relying on it at a gig.

## What it does

A Mixxx controller mapping is two things: a `.midi.xml` file that binds MIDI messages to
controls and lists the LEDs, and usually a JavaScript file that does the harder work: jog
wheels, shift layers, pad modes and LED logic. DJCraft can run both.

- The plain bindings and LED outputs of the XML file work in every build.
- The JavaScript part is in the normal build of the application and of `djcraft-cli` (the
  `controller-scripts` feature, on by default since 2026-12-23). A build made without it
  (see "Building") loads the mapping, says so in the report, and runs the plain part only.

While a mapping is loaded it handles the connected controller instead of the built-in profile.
Unloading it switches its LEDs off and returns to the built-in profile.

## Using it

GUI: open the MIDI dock, connect the controller, press **Load Mixxx mapping...** and pick the
`.midi.xml` file. The file dialog opens in the Mixxx controller folder if Mixxx is installed.
The dock then shows the mapping's name, the number of controls and LEDs, whether its scripts
run, and a foldable list of problems, script errors and controls DJCraft has no counterpart
for. LEDs need the controller's MIDI output port; the dock says so when none is connected.

Command line, without the controller:

```
djcraft-cli controller-check "C:\Program Files\Mixxx\controllers\Reloop Beatmix 2-4.midi.xml"
```

This loads the mapping, runs its `init`, operates every bound control once (buttons pressed
and released, knobs turned through their range), lets one second of timers run, runs
`shutdown`, and prints a report as JSON: messages in, messages out, scripts loaded, problems,
script errors and unknown controls. `--scripts <folder>` adds a folder to look for script
files in.

## Mixxx's helper scripts

Most mappings rely on Mixxx's own helper scripts: `common-controller-scripts.js` (loaded for
every mapping), `midi-components-0.0.js` and `lodash.mixxx.js`. These are GPL and are **not
part of DJCraft**. They are read at run time from the folder of the mapping, then from the
Mixxx installation on the computer (`%LOCALAPPDATA%\Mixxx\controllers`,
`%ProgramFiles%\Mixxx\controllers`, `~/.mixxx/controllers`, `/usr/share/mixxx/controllers`,
the macOS application bundle). Without a Mixxx installation, copy the mapping's XML and script
files plus those helper files into one folder.

## Building

```
cargo build --release -p djcraft-app
```

The `controller-scripts` feature of `djcraft-app` is on by default and adds the `boa_engine`
JavaScript engine (pure Rust). To build without it, add `--no-default-features`. In the
`djcraft-core` library the feature stays off unless asked for, so `djcraft-mcp` does not carry
the engine. The CI task (`cargo run -p xtask -- ci`) lints and tests both variants of the
library.

## Safety

Scripts are other people's code, so they are kept away from the audio and the window:

- The engine runs on its own thread with a large stack. A script that calls itself without
  end gets an error instead of overflowing the stack of the application.
- Loops are stopped after 20 million iterations and calls nest at most 2048 deep.
- An error in one handler, timer or LED callback is logged and the mapping keeps running.
- If the engine thread stops after a fault, the mapping goes quiet, the dock reports it and
  the mixer keeps playing. Loading the mapping again restarts it.
- Scripts never touch the mixer directly. They read a copy of the control values; what they
  write is applied by DJCraft through its own commands.

## What is supported

Script interface: `engine.getValue`, `setValue`, `getParameter`, `setParameter`,
`getParameterForValue`, `getDefaultValue`, `getDefaultParameter`, `reset`, `makeConnection`,
`makeUnbufferedConnection`, `connectControl` (also with a function name as text), `trigger`,
`beginTimer`, `stopTimer`, `scratchEnable`, `scratchTick`, `scratchDisable`, `isScratching`,
`getSetting` (the mapping's own settings with their default values), `log`;
`midi.sendShortMsg`, `midi.sendSysexMsg`; `console.*`, `print`, `ColorMapper`; `init` and
`shutdown` of every script file.

Plain binding options: normal, invert, button, switch, diff, selectknob, rot64, rot64inv,
rot64fast, spread64, hercjog, hercjogfast, 14-bit MSB/LSB pairs and pitch bend messages.

Controls with a counterpart in DJCraft:

- Decks (`[Channel1]` to `[Channel4]`): `play`, `start`, `start_play`, `start_stop`, `stop`,
  `cue_default`, `cue_cdj`, `cue_goto`, `cue_gotoandplay`, `cue_gotoandstop`, `back`, `fwd`,
  `volume`, `pfl`, `rate`, `rateRange`, `rate_perm_up/down(_small)`,
  `rate_temp_up/down(_small)`, `jog`, `wheel`, `scratch2`, `scratch2_enable`, `keylock`,
  `quantize`, `slip_enabled`, `sync_enabled`, `beatsync`, `beatsync_tempo`, `beatsync_phase`,
  `LoadSelectedTrack`, `filterLow/Mid/High`, `filterLowKill/MidKill/HighKill`,
  `loop_enabled`, `reloop_toggle`, `reloop_exit`, `loop_halve`, `loop_double`,
  `beatloop_activate`, `beatloop_N_activate` and `beatloop_N_toggle` for whole bars (4, 8, 16,
  32 beats; also the `beatlooproll_` forms, which loop while held), `beatloop_N_enabled`,
  `beatjump`, `beatjump_forward`, `beatjump_backward`, `beatjump_N_forward/backward`,
  `beatjump_size`, `playposition`,
  `hotcue_N_activate/set/clear/goto/gotoandplay/gotoandstop/enabled` (see limits).
  Read-only: `play_indicator`, `cue_indicator`, `track_loaded`, `duration`, `bpm`,
  `file_bpm`, `beat_active`, `end_of_track`.
- Equalizer and filter racks: `[EqualizerRack1_[ChannelN]_Effect1]` `parameter1..3` and
  `button_parameter1..3`; `[QuickEffectRack1_[ChannelN]]` `super1`.
- Mixer (`[Master]`, `[Mixer]`): `crossfader`, `volume` / `gain`, `headMix`, `headVolume` /
  `headGain`.
- Library (`[Library]`, `[Playlist]`): `MoveVertical`, `MoveUp`, `MoveDown`, `ScrollVertical`,
  `ScrollUp`, `ScrollDown`, `SelectTrackKnob`, `SelectNextTrack`, `SelectPrevTrack`,
  `GoToItem`, `LoadSelectedIntoFirstStopped`.

## Limits

- Controls without a counterpart are ignored and listed in the report. The most common in the
  installed mappings: `pregain` (DJCraft has no per-deck gain trim), `loop_in` / `loop_out`
  (no manual loop points), the Mixxx effect units (`[EffectRack1_EffectUnitN]`), samplers,
  `reverse`, `reverseroll`, loops shorter than one bar, `bpm_tap`, `[Master] balance`,
  playlist sidebar navigation and Mixxx skin switches.
- Hot cues: DJCraft decks have 4 hot cue slots. Slots 5 to 8 of a mapping read as empty.
- The browse knob moves a selection that is shown in the status line only; the library list
  does not highlight the row yet.
- `eject` is not available.
- `brake`, `spinback` and `softStart` stop or start the deck at once, without the platter
  effect. Soft takeover calls are accepted and do nothing.
- Jog wheel scratching uses a simple smoothing of the wheel speed, not Mixxx's filter. How it
  feels on a real platter is not tested.
- Mapping settings always have their default values; there is no screen to change them.
- HID and bulk mappings (`.hid.xml`, `.bulk.xml`) are not supported, only MIDI.
- Commands sent by a mapping do not appear in macro recordings.

## What was checked

On 2026-12-23, with `djcraft-cli controller-check` over the 142 `.midi.xml` mappings shipped
with Mixxx 2.5.6 (128 of them with a script part):

- All 142 load and run to the end without a crash or a hang.
- 118 run with no problem and no script error.
- 24 report errors:
  - Calls to something that is not a function, mostly on a single button. Where looked at
    (Pioneer DDJ-SB, Reloop Beatpad, Hercules DJ Control AIR) the mapping names a function its
    script does not define; the others were not looked at (Pioneer
    DDJ-SB and DDJ-SB3, Reloop Beatpad, Numark N4 and NS7, Vestax VCI-400, Gemini CDMP-7000,
    Hercules Inpulse 200 and DJ Control AIR, Soundless joyMIDI, Vestax VCI-100 hile). The rest
    of these mappings runs.
  - Errors in single handlers or callbacks that were not analysed one by one (Denon
    MC6000MK2, Hercules DJ Console 4-Mx, Stanton SCS.1d, Icon P1 Nano, Ion Discover DJ Pro,
    Allen and Heath Xone K2, KANE QuNeo). Some may come from controls DJCraft does not
    have, some from gaps in this runtime.
  - `init` fails, so the mapping is not usable: Behringer BCR2000 and DDM4000.
  - Stopped by the guards: Vestax Spin (waits in empty loops of 10 to 20 million iterations),
    Stanton SCS.3m (nests deeper than 2048 calls).
  - One engine fault inside a handler, caught and logged: Numark NS6II (4 buttons).

This check shows that the scripts run and send LED messages. It does not show that a control
does the right thing on a given controller. Unit tests cover buttons, a shift layer, LEDs,
timers, jog wheel nudge and scratch, settings and error handling with small scripts.

Not checked: any physical controller, including the Reloop Ready on the development desk.
Mixxx 2.5.6 ships no mapping for the Reloop Ready, so that controller keeps using DJCraft's
built-in profile unless a mapping from elsewhere is loaded. The new row in the MIDI dock was
compiled but not looked at in the running application.
