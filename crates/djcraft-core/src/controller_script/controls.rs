#![forbid(unsafe_code)]
//! The control table: what a Mixxx control name (`[Channel1] play`, `rate`, `hotcue_2_activate`)
//! means for the DJCraft mixer, in both directions.
//!
//! Reading turns mixer state into control values (for LEDs and for scripts that ask).
//! Writing turns a control value into a change of mixer state: faders and knobs are set
//! directly, buttons become commands so that they go through the normal dispatch path.
//! Names without a DJCraft counterpart are remembered and reported once.

use std::collections::BTreeSet;

use djcraft_audio::DeckId;

use crate::command::Command;
use crate::DjOrchestrator;

const DECKS: [DeckId; 4] = [DeckId::DeckA, DeckId::DeckB, DeckId::DeckC, DeckId::DeckD];
/// Hot cue pads DJCraft has per deck.
const HOT_CUES: usize = 4;

/// Something a control asks of the application rather than of the mixer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HostAction {
    /// Load the track selected in the library.
    LoadSelected(DeckId),
    Eject(DeckId),
    /// Move the library selection by this many rows.
    Browse(i32),
}

/// What writing a control asks for beyond the direct change of mixer state.
#[derive(Debug, Clone)]
pub enum Effect {
    Command(Command),
    Host(HostAction),
}

/// How a control takes a value from a plain (script-less) MIDI binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlKind {
    /// Flips on every press: play, keylock, headphone cue.
    Toggle,
    /// 1 while held, 0 when released.
    Push,
    /// A fader or knob, addressed by its 0..1 parameter.
    Pot,
    /// Takes the number as it comes (jog ticks, list scrolling).
    Raw,
}

/// A control group this table understands.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Group {
    Deck(usize),
    Eq(usize),
    QuickEffect(usize),
    Master,
    Library,
}

fn channel_index(text: &str) -> Option<usize> {
    let n: usize = text
        .strip_prefix("[Channel")?
        .strip_suffix(']')?
        .parse()
        .ok()?;
    (1..=4).contains(&n).then(|| n - 1)
}

fn parse_group(group: &str) -> Option<Group> {
    if let Some(deck) = channel_index(group) {
        return Some(Group::Deck(deck));
    }
    if let Some(inner) = group
        .strip_prefix("[EqualizerRack1_")
        .and_then(|g| g.strip_suffix("_Effect1]"))
    {
        return channel_index(inner).map(Group::Eq);
    }
    if let Some(inner) = group
        .strip_prefix("[QuickEffectRack1_")
        .and_then(|g| g.strip_suffix(']'))
    {
        return channel_index(inner).map(Group::QuickEffect);
    }
    match group {
        "[Master]" | "[Mixer]" | "[Main]" => Some(Group::Master),
        "[Library]" | "[Playlist]" => Some(Group::Library),
        _ => None,
    }
}

/// Splits `hotcue_3_activate` into (3.0, "activate") for the given prefix.
fn numbered<'a>(key: &'a str, prefix: &str) -> Option<(f64, &'a str)> {
    let rest = key.strip_prefix(prefix)?;
    let (number, action) = rest.split_once('_')?;
    Some((number.parse().ok()?, action))
}

const TOGGLES: [&str; 12] = [
    "play",
    "keylock",
    "pfl",
    "quantize",
    "slip_enabled",
    "sync_enabled",
    "repeat",
    "filterLowKill",
    "filterMidKill",
    "filterHighKill",
    "button_parameter1",
    "mute",
];
const POTS: [&str; 16] = [
    "volume",
    "rate",
    "pregain",
    "crossfader",
    "headMix",
    "headVolume",
    "headGain",
    "gain",
    "balance",
    "playposition",
    "filterLow",
    "filterMid",
    "filterHigh",
    "super1",
    "mix",
    "meta",
];
const RAW: [&str; 12] = [
    "jog",
    "scratch2",
    "wheel",
    "beatjump",
    "SelectTrackKnob",
    "SelectPlaylist",
    "MoveVertical",
    "MoveHorizontal",
    "MoveFocus",
    "ScrollVertical",
    "ScrollHorizontal",
    "rateRange",
];

/// How a plain MIDI binding should feed this control.
pub fn control_kind(key: &str) -> ControlKind {
    if TOGGLES.contains(&key) || key.starts_with("button_parameter") {
        ControlKind::Toggle
    } else if POTS.contains(&key) || key.starts_with("parameter") {
        ControlKind::Pot
    } else if RAW.contains(&key) {
        ControlKind::Raw
    } else {
        ControlKind::Push
    }
}

/// Equaliser gain: parameter 0.5 is unity, the upper half reaches 4.
fn eq_to_parameter(value: f64) -> f64 {
    if value <= 1.0 {
        value / 2.0
    } else {
        0.5 + (value - 1.0) / 6.0
    }
}

fn eq_from_parameter(parameter: f64) -> f64 {
    if parameter <= 0.5 {
        parameter * 2.0
    } else {
        1.0 + (parameter - 0.5) * 6.0
    }
}

fn is_eq(group: &str, key: &str) -> bool {
    matches!(parse_group(group), Some(Group::Eq(_))) && key.starts_with("parameter")
        || matches!(key, "filterLow" | "filterMid" | "filterHigh")
}

fn is_bipolar(key: &str) -> bool {
    matches!(key, "rate" | "crossfader" | "headMix" | "balance")
}

/// The 0..1 position of a control for `value`.
pub fn value_to_parameter(group: &str, key: &str, value: f64) -> f64 {
    let parameter = if is_eq(group, key) {
        eq_to_parameter(value)
    } else if is_bipolar(key) {
        (value + 1.0) / 2.0
    } else {
        value
    };
    parameter.clamp(0.0, 1.0)
}

/// The control value for a 0..1 position.
pub fn parameter_to_value(group: &str, key: &str, parameter: f64) -> f64 {
    let parameter = parameter.clamp(0.0, 1.0);
    if is_eq(group, key) {
        eq_from_parameter(parameter)
    } else if is_bipolar(key) {
        parameter * 2.0 - 1.0
    } else {
        parameter
    }
}

/// Connects control names to one mixer. Holds the little state Mixxx controls have and the
/// DJCraft mixer does not (a held tempo nudge, the gain before an EQ kill, the last loop size).
#[derive(Debug, Default)]
pub struct ControlBridge {
    unknown: BTreeSet<String>,
    /// Tempo offset (percent) added while a nudge button is held or the jog wheel turns.
    temp_rate: [f64; 4],
    jog_rate: [f64; 4],
    jog_ticks: [f64; 4],
    scratch_speed: [f64; 4],
    /// EQ gains saved while a band is killed: deck x (low, mid, high).
    killed: [[Option<f64>; 3]; 4],
    last_loop_bars: [u32; 4],
    beatjump_size: [f64; 4],
}

impl ControlBridge {
    pub fn new() -> Self {
        Self {
            scratch_speed: [0.0; 4],
            last_loop_bars: [1; 4],
            beatjump_size: [4.0; 4],
            ..Self::default()
        }
    }

    /// Control names that were written but mean nothing to DJCraft, numbers replaced by `N`.
    pub fn unknown_controls(&self) -> Vec<String> {
        self.unknown.iter().cloned().collect()
    }

    fn note_unknown(&mut self, group: &str, key: &str) {
        let pattern: String = format!("{group} {key}")
            .chars()
            .map(|c| if c.is_ascii_digit() { 'N' } else { c })
            .collect();
        let mut collapsed = String::with_capacity(pattern.len());
        for c in pattern.chars() {
            if !(c == 'N' && collapsed.ends_with('N')) {
                collapsed.push(c);
            }
        }
        self.unknown.insert(collapsed);
    }

    /// Reports every control value that follows from the mixer state.
    pub fn read_all(&self, orch: &DjOrchestrator, mut report: impl FnMut(&str, &str, f64)) {
        let flag = |on: bool| if on { 1.0 } else { 0.0 };
        for (i, id) in DECKS.iter().enumerate() {
            let deck = orch.deck(*id);
            let group = format!("[Channel{}]", i + 1);
            let track = deck.loaded_track.as_ref();
            let duration = track.map(|t| t.duration_seconds).unwrap_or(0.0);
            let file_bpm = track.map(|t| t.bpm).unwrap_or(0.0);
            let own_rate = deck.pitch_bend_pct - self.temp_rate[i] - self.jog_rate[i];
            let range = deck.pitch_range_pct.max(1.0);
            let mut put = |key: &str, value: f64| report(&group, key, value);
            put("play", flag(deck.is_playing));
            put("play_indicator", flag(deck.is_playing));
            put(
                "cue_indicator",
                flag(deck.is_cue_active && !deck.is_playing),
            );
            put("volume", deck.volume_fader);
            put("rate", (own_rate / range).clamp(-1.0, 1.0));
            put("rateRange", range / 100.0);
            put("keylock", flag(deck.keylock));
            put("pfl", flag(deck.pfl_cue));
            put("quantize", flag(deck.quantize));
            put("slip_enabled", flag(deck.slip_mode));
            put("track_loaded", flag(track.is_some()));
            put("duration", duration);
            put(
                "playposition",
                if duration > 0.0 {
                    (deck.position_seconds / duration).clamp(0.0, 1.0)
                } else {
                    0.0
                },
            );
            put("file_bpm", file_bpm);
            put("bpm", file_bpm * (1.0 + deck.pitch_bend_pct / 100.0));
            put("loop_enabled", flag(deck.loop_bars.is_some()));
            put("scratch2_enable", flag(deck.scratch_velocity.is_some()));
            let beat_active = if file_bpm > 0.0 && deck.is_playing {
                let beat = 60.0 / file_bpm;
                let phase = (deck.position_seconds - deck.beatgrid_offset_sec).rem_euclid(beat);
                phase < beat * 0.2
            } else {
                false
            };
            put("beat_active", flag(beat_active));
            put(
                "end_of_track",
                flag(deck.is_playing && duration > 0.0 && duration - deck.position_seconds < 30.0),
            );
            for slot in 0..8 {
                let set = deck
                    .hot_cue_seconds
                    .get(slot)
                    .is_some_and(|cue| cue.is_some());
                put(&format!("hotcue_{}_enabled", slot + 1), flag(set));
                put(&format!("hotcue_{}_status", slot + 1), flag(set));
            }
            for bars in [1u32, 2, 4, 8] {
                put(
                    &format!("beatloop_{}_enabled", bars * 4),
                    flag(deck.loop_bars == Some(bars)),
                );
            }
            put("filterLow", deck.eq_low);
            put("filterMid", deck.eq_mid);
            put("filterHigh", deck.eq_high);

            let eq = format!("[EqualizerRack1_[Channel{}]_Effect1]", i + 1);
            for (band, gain) in [deck.eq_low, deck.eq_mid, deck.eq_high].iter().enumerate() {
                report(&eq, &format!("parameter{}", band + 1), *gain);
                report(
                    &eq,
                    &format!("button_parameter{}", band + 1),
                    flag(self.killed[i][band].is_some()),
                );
            }
            report(
                &format!("[QuickEffectRack1_[Channel{}]]", i + 1),
                "super1",
                (deck.color_filter + 1.0) / 2.0,
            );
        }
        for group in ["[Master]", "[Mixer]"] {
            report(group, "crossfader", orch.crossfader);
            report(group, "volume", orch.master_volume);
            report(group, "gain", orch.master_volume);
            report(group, "headMix", orch.headphone_cue_mix * 2.0 - 1.0);
            report(group, "headVolume", orch.headphone_volume);
            report(group, "headGain", orch.headphone_volume);
            report(group, "num_decks", 4.0);
            report(group, "num_samplers", 0.0);
        }
        report("[App]", "num_decks", 4.0);
        report("[App]", "num_samplers", 0.0);
    }

    /// Call once per frame: turns collected jog wheel movement into a short tempo nudge (or a
    /// small move when the deck is stopped) and lets the nudge fade when the wheel rests.
    pub fn tick(&mut self, orch: &mut DjOrchestrator) {
        for (i, id) in DECKS.iter().enumerate() {
            let ticks = std::mem::take(&mut self.jog_ticks[i]);
            let deck = orch.deck_mut(*id);
            deck.pitch_bend_pct -= self.jog_rate[i];
            self.jog_rate[i] = 0.0;
            if ticks == 0.0 {
                continue;
            }
            if deck.is_playing {
                self.jog_rate[i] = (ticks * 0.6).clamp(-12.0, 12.0);
                deck.pitch_bend_pct += self.jog_rate[i];
            } else if deck.scratch_velocity.is_none() {
                let end = deck
                    .loaded_track
                    .as_ref()
                    .map(|t| t.duration_seconds)
                    .unwrap_or(0.0);
                deck.position_seconds = (deck.position_seconds + ticks * 0.01).clamp(0.0, end);
                deck.seek_gen = deck.seek_gen.wrapping_add(1);
            }
        }
    }

    /// Writes one control. Faders and knobs change the mixer here; buttons come back as
    /// effects for the caller to dispatch.
    pub fn apply(
        &mut self,
        orch: &mut DjOrchestrator,
        group: &str,
        key: &str,
        value: f64,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        let known = match parse_group(group) {
            Some(Group::Deck(i)) => self.apply_deck(orch, i, key, value, &mut effects),
            Some(Group::Eq(i)) => self.apply_eq(orch, i, key, value),
            Some(Group::QuickEffect(i)) => match key {
                "super1" => {
                    orch.deck_mut(DECKS[i]).color_filter = (value * 2.0 - 1.0).clamp(-1.0, 1.0);
                    true
                }
                _ => false,
            },
            Some(Group::Master) => apply_master(orch, key, value),
            Some(Group::Library) => apply_library(orch, key, value, &mut effects),
            None => false,
        };
        if !known {
            self.note_unknown(group, key);
        }
        effects
    }

    fn apply_eq(&mut self, orch: &mut DjOrchestrator, i: usize, key: &str, value: f64) -> bool {
        let deck = orch.deck_mut(DECKS[i]);
        let bands = [&mut deck.eq_low, &mut deck.eq_mid, &mut deck.eq_high];
        let band_of = |prefix: &str| {
            key.strip_prefix(prefix)
                .and_then(|n| n.parse::<usize>().ok())
                .filter(|n| (1..=3).contains(n))
                .map(|n| n - 1)
        };
        if let Some(band) = band_of("parameter") {
            // A killed band keeps its knob position for when the kill is released.
            match &mut self.killed[i][band] {
                Some(saved) => *saved = value.clamp(0.0, 2.0),
                None => *bands[band] = value.clamp(0.0, 2.0),
            }
            return true;
        }
        if let Some(band) = band_of("button_parameter") {
            self.kill(bands, i, band, value > 0.0);
            return true;
        }
        false
    }

    fn kill(&mut self, bands: [&mut f64; 3], i: usize, band: usize, on: bool) {
        let [low, mid, high] = bands;
        let gain = match band {
            0 => low,
            1 => mid,
            _ => high,
        };
        match (on, self.killed[i][band]) {
            (true, None) => {
                self.killed[i][band] = Some(*gain);
                *gain = 0.0;
            }
            (false, Some(saved)) => {
                *gain = saved;
                self.killed[i][band] = None;
            }
            _ => {}
        }
    }

    fn apply_deck(
        &mut self,
        orch: &mut DjOrchestrator,
        i: usize,
        key: &str,
        value: f64,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let id = DECKS[i];
        let on = value > 0.0;
        let mut command = |c: Command| effects.push(Effect::Command(c));
        let deck = orch.deck_mut(id);
        let end = deck
            .loaded_track
            .as_ref()
            .map(|t| t.duration_seconds)
            .unwrap_or(0.0);
        let seek = |deck: &mut djcraft_audio::DeckState, to: f64| {
            deck.position_seconds = to.clamp(0.0, end.max(0.0));
            deck.seek_gen = deck.seek_gen.wrapping_add(1);
        };
        match key {
            "play" => {
                if deck.is_playing != on {
                    command(Command::PlayPause { deck: id });
                }
            }
            "stop" => {
                if on && deck.is_playing {
                    command(Command::PlayPause { deck: id });
                }
            }
            "cue_default" | "cue_cdj" | "cue_gotoandstop" | "cue_goto" | "start_stop" => {
                if on {
                    command(Command::CueReturn { deck: id });
                }
            }
            "cue_gotoandplay" | "start_play" => {
                if on {
                    seek(deck, 0.0);
                    if !deck.is_playing {
                        command(Command::PlayPause { deck: id });
                    }
                }
            }
            "start" => {
                if on {
                    seek(deck, 0.0);
                }
            }
            "playposition" => seek(deck, value * end),
            "volume" => deck.volume_fader = value.clamp(0.0, 1.0),
            "rate" => {
                deck.pitch_bend_pct = value.clamp(-1.0, 1.0) * deck.pitch_range_pct
                    + self.temp_rate[i]
                    + self.jog_rate[i];
            }
            "rateRange" => deck.pitch_range_pct = (value * 100.0).clamp(1.0, 100.0),
            "rate_temp_up" | "rate_temp_down" | "rate_temp_up_small" | "rate_temp_down_small" => {
                let size = if key.ends_with("small") { 1.0 } else { 4.0 };
                let sign = if key.contains("_up") { 1.0 } else { -1.0 };
                deck.pitch_bend_pct -= self.temp_rate[i];
                self.temp_rate[i] = if on { sign * size } else { 0.0 };
                deck.pitch_bend_pct += self.temp_rate[i];
            }
            "rate_perm_up" | "rate_perm_down" | "rate_perm_up_small" | "rate_perm_down_small" => {
                if on {
                    let size = if key.ends_with("small") { 0.1 } else { 1.0 };
                    let sign = if key.contains("_up") { 1.0 } else { -1.0 };
                    let range = deck.pitch_range_pct;
                    deck.pitch_bend_pct = (deck.pitch_bend_pct + sign * size).clamp(-range, range);
                }
            }
            "jog" | "wheel" => self.jog_ticks[i] += value,
            "scratch2" => {
                self.scratch_speed[i] = value;
                if deck.scratch_velocity.is_some() {
                    deck.scratch_velocity = Some(value);
                }
            }
            "scratch2_enable" => {
                deck.scratch_velocity = on.then_some(self.scratch_speed[i]);
            }
            "keylock" => {
                if deck.keylock != on {
                    command(Command::ToggleKeylock { deck: id });
                }
            }
            "pfl" => {
                if deck.pfl_cue != on {
                    command(Command::TogglePflCue { deck: id });
                }
            }
            "slip_enabled" => {
                if deck.slip_mode != on {
                    command(Command::ToggleSlipMode { deck: id });
                }
            }
            "quantize" => deck.quantize = on,
            "sync_enabled" | "beatsync" | "beatsync_tempo" => {
                if on {
                    command(Command::AutoSyncBeatgrid);
                }
            }
            "beatsync_phase" => {
                if on {
                    command(Command::PhaseSyncBeatgrid);
                }
            }
            "LoadSelectedTrack" => {
                if on {
                    effects.push(Effect::Host(HostAction::LoadSelected(id)));
                }
            }
            "eject" => {
                if on {
                    effects.push(Effect::Host(HostAction::Eject(id)));
                }
            }
            "filterLow" => deck.eq_low = value.clamp(0.0, 2.0),
            "filterMid" => deck.eq_mid = value.clamp(0.0, 2.0),
            "filterHigh" => deck.eq_high = value.clamp(0.0, 2.0),
            "filterLowKill" | "filterMidKill" | "filterHighKill" => {
                let band = match key {
                    "filterLowKill" => 0,
                    "filterMidKill" => 1,
                    _ => 2,
                };
                let bands = [&mut deck.eq_low, &mut deck.eq_mid, &mut deck.eq_high];
                self.kill(bands, i, band, on);
            }
            "loop_enabled" | "reloop_toggle" | "reloop_exit" | "beatloop_activate" => {
                let wanted = match key {
                    "loop_enabled" => on,
                    "beatloop_activate" => true,
                    _ => deck.loop_bars.is_none(),
                };
                if key == "loop_enabled" || on {
                    let bars = wanted.then_some(self.last_loop_bars[i]);
                    if deck.loop_bars != bars {
                        command(Command::SetLoopBars { deck: id, bars });
                    }
                }
            }
            "loop_halve" | "loop_double" => {
                if on {
                    let bars = &mut self.last_loop_bars[i];
                    *bars = if key == "loop_halve" {
                        (*bars / 2).max(1)
                    } else {
                        (*bars * 2).min(32)
                    };
                    if deck.loop_bars.is_some() {
                        command(Command::SetLoopBars {
                            deck: id,
                            bars: Some(*bars),
                        });
                    }
                }
            }
            "beatjump_size" => self.beatjump_size[i] = value.clamp(0.03125, 64.0),
            "beatjump" => {
                if value != 0.0 {
                    command(Command::BeatJump {
                        deck: id,
                        beats: value,
                    });
                }
            }
            "beatjump_forward" | "beatjump_backward" | "fwd" | "back" => {
                if on {
                    let sign = if matches!(key, "beatjump_forward" | "fwd") {
                        1.0
                    } else {
                        -1.0
                    };
                    command(Command::BeatJump {
                        deck: id,
                        beats: sign * self.beatjump_size[i],
                    });
                }
            }
            _ => {
                return self.apply_numbered(deck, id, i, key, on, effects);
            }
        }
        true
    }

    /// Hot cues, sized beat jumps and sized loops.
    fn apply_numbered(
        &mut self,
        deck: &mut djcraft_audio::DeckState,
        id: DeckId,
        i: usize,
        key: &str,
        on: bool,
        effects: &mut Vec<Effect>,
    ) -> bool {
        if let Some((number, action)) = numbered(key, "hotcue_") {
            let slot = number as usize;
            if !(1..=HOT_CUES).contains(&slot) {
                // Pads 5 to 8 exist on many controllers; DJCraft has four per deck.
                return (5..=8).contains(&slot);
            }
            let slot = slot - 1;
            match action {
                "clear" => {
                    if on {
                        deck.hot_cue_seconds[slot] = None;
                    }
                }
                "set" => {
                    if on {
                        effects.push(Effect::Command(Command::SetHotCue { deck: id, slot }));
                    }
                }
                "activate" | "goto" | "gotoandplay" | "gotoandstop" | "activatecue" => {
                    if on {
                        match deck.hot_cue_seconds[slot] {
                            Some(at) => {
                                deck.position_seconds = at;
                                deck.seek_gen = deck.seek_gen.wrapping_add(1);
                                let play = action == "gotoandplay" && !deck.is_playing;
                                let stop = action == "gotoandstop" && deck.is_playing;
                                if play || stop {
                                    effects.push(Effect::Command(Command::PlayPause { deck: id }));
                                }
                            }
                            None if action == "activate" => {
                                effects
                                    .push(Effect::Command(Command::SetHotCue { deck: id, slot }));
                            }
                            None => {}
                        }
                    }
                }
                _ => return false,
            }
            return true;
        }
        if let Some((beats, action)) = numbered(key, "beatjump_") {
            let sign = match action {
                "forward" => 1.0,
                "backward" => -1.0,
                _ => return false,
            };
            if on {
                effects.push(Effect::Command(Command::BeatJump {
                    deck: id,
                    beats: sign * beats,
                }));
            }
            return true;
        }
        let roll = key.starts_with("beatlooproll_");
        let prefix = if roll { "beatlooproll_" } else { "beatloop_" };
        if let Some((beats, action)) = numbered(key, prefix) {
            if !matches!(action, "toggle" | "activate") {
                return false;
            }
            // DJCraft loops are whole bars; shorter loops have no counterpart.
            if beats < 4.0 {
                return false;
            }
            let bars = (beats / 4.0).round() as u32;
            let wanted = if on {
                if action == "toggle" && deck.loop_bars == Some(bars) {
                    None
                } else {
                    Some(bars)
                }
            } else if roll {
                None
            } else {
                return true;
            };
            if wanted.is_some() {
                self.last_loop_bars[i] = bars;
            }
            if deck.loop_bars != wanted {
                effects.push(Effect::Command(Command::SetLoopBars {
                    deck: id,
                    bars: wanted,
                }));
            }
            return true;
        }
        false
    }
}

fn apply_master(orch: &mut DjOrchestrator, key: &str, value: f64) -> bool {
    match key {
        "crossfader" => orch.crossfader = value.clamp(-1.0, 1.0),
        "volume" | "gain" => orch.master_volume = value.clamp(0.0, 1.0),
        "headMix" => orch.headphone_cue_mix = ((value + 1.0) / 2.0).clamp(0.0, 1.0),
        "headVolume" | "headGain" => orch.headphone_volume = value.clamp(0.0, 1.0),
        _ => return false,
    }
    true
}

fn apply_library(orch: &DjOrchestrator, key: &str, value: f64, effects: &mut Vec<Effect>) -> bool {
    let rows = match key {
        "MoveVertical" | "ScrollVertical" | "SelectTrackKnob" => value as i32,
        "MoveDown" | "ScrollDown" | "SelectNextTrack" => i32::from(value > 0.0),
        "MoveUp" | "ScrollUp" | "SelectPrevTrack" => -i32::from(value > 0.0),
        "GoToItem" | "LoadSelectedIntoFirstStopped" => {
            if value > 0.0 {
                let free = DECKS
                    .iter()
                    .find(|id| !orch.deck(**id).is_playing)
                    .copied()
                    .unwrap_or(DeckId::DeckA);
                effects.push(Effect::Host(HostAction::LoadSelected(free)));
            }
            return true;
        }
        _ => return false,
    };
    if rows != 0 {
        effects.push(Effect::Host(HostAction::Browse(rows)));
    }
    true
}

#[cfg(test)]
#[path = "controls_tests.rs"]
mod tests;
