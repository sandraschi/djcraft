#![forbid(unsafe_code)]
//! DJCraft Core Engine
//!
//! Provides 4-deck orchestration, master crossfader curves,
//! transition planner, undo/redo history, and universal Command::dispatch bus.

pub mod command;
pub mod config;
pub mod controller_script;
pub mod crates_db;
pub mod dj_apps;
pub mod fleet_ai;
pub mod i18n;
pub mod i18n_craft;
pub mod id3_cues;
pub mod ipc;
pub mod library_import;
pub mod library_stats;
pub mod lighting;
pub mod link;
pub mod midi;
mod midi_ready;
pub mod mixxxxx_osc;
pub mod music_sources;
pub mod rekordbox_xml;
pub mod smart_crates;
pub mod traktor_nml;

pub use command::{
    parse_dettato_json, resolve_dettato_binary, Command, CommandSpec, DettatoAnalysis,
    DettatoTrackSummary, DispatchOutcome,
};
pub use config::AppConfig;
pub use crates_db::{
    batch_stem_folder, encode_m3u, encode_serato_crate_bytes, encode_vdj_folder_xml, parse_m3u,
    parse_serato_crate_bytes, parse_vdj_folder_xml, resolve_demucs_binary,
    stem_audio_file_transparent, stem_audio_file_with_device, BatchStemSummary, CrateNode,
    CrateQuery, CrateSortField, CrateStore, CrateTrack, ImportSummary, ParallelAnalysisReport,
    TrackCueMeta,
};
pub use dj_apps::{
    detect_dj_libraries, import_detected_library, DetectedDatabase, DetectedLibrary, DjApp,
    LibraryImportReport, SearchRoots,
};
pub use fleet_ai::{
    butterchurn_sync_bpm, chat_with_booth_ai, fetch_available_models, generate_speech_drop,
    parse_natural_language_command, plan_harmonic_setlist, probe_fleet_health, sfx_search,
    vfx_apply_preset, AiChatConfig, AiProvider, FleetEndpoints, FleetHealthReport,
};
pub use id3_cues::{
    encode_serato_markers2, parse_serato_markers2, read_id3_track_info, write_id3_hot_cues,
    BatchId3Summary, Id3TrackInfo, SeratoCue,
};
pub use ipc::{
    live_port_path, send_ipc_request, send_ipc_request_to_port, start_ipc_server, IpcReceiver,
    IpcRequest, IpcResponse,
};
pub use library_import::plex::{
    fetch_plex_track, is_plex_track, local_audio_path, plex_cache_dir, plex_music_sections,
    plex_server_version, read_plex_library, PlexSection, PlexSettings, PLEX_CACHE_DEFAULT_GB,
    PLEX_LOCAL_URL, PLEX_TOKEN_ENV, PLEX_TRACK_PREFIX,
};
pub use library_import::rekordbox_pdb::rekordbox_export_root;
pub use library_import::{
    read_library, ImportOptions, ImportOutcome, ImportedCue, ImportedLibrary, ImportedPlaylist,
    ImportedTrack, LIBRARY_FORMATS,
};
pub use library_stats::{LastSet, LibraryStats, StatsTrack};
pub use lighting::{
    encode_artnet_dmx, encode_sacn_e131, FixtureKind, LightingEngine, LightingProtocol,
    LightingSceneMode, PatchedFixture,
};
pub use link::{LinkBeacon, LinkEngine};
pub use midi::{
    action_to_command, builtin_profile_rules, encode_midi_led, list_midi_output_ports,
    parse_mixxx_midi_xml, parse_raw_midi, parse_vdj_mapper_xml, ControllerProfileId,
    MidiBindingKey, MidiControllerManager, MidiMappingRule, MidiMsgKind, MidiTargetAction,
    RawMidiEvent,
};
pub use mixxxxx_osc::{
    encode_osc_message, ping_mixxxxx, resolve_mixxxxx_binary, send_deck_video_controls,
    MixxxxxConfig, MixxxxxPingResult, MixxxxxVideoControls, OscArg,
};
pub use music_sources::{
    cache_usage, clear_cache, music_sources, MusicSource, SourceKind, SourceStatus,
    MUSIC_SOURCES_SURVEYED,
};
pub use rekordbox_xml::{
    decode_rekordbox_location, encode_rekordbox_location, encode_rekordbox_xml,
    export_rekordbox_xml_file, import_rekordbox_xml_file, parse_rekordbox_xml, tonality_to_camelot,
    RekordboxCue, RekordboxLibrary, RekordboxPlaylist, RekordboxTrack,
};
pub use smart_crates::{
    export_setlist_file, format_setlist_csv, format_setlist_cue, format_setlist_txt,
    DuplicateGroup, SavedSmartCrate, SetHistoryEntry, SmartCrateRule,
};
pub use traktor_nml::{
    camelot_to_traktor_key, decode_traktor_location, encode_traktor_location, encode_traktor_nml,
    export_traktor_nml_file, import_traktor_nml_file, parse_traktor_nml, traktor_key_to_camelot,
    TraktorCue, TraktorLibrary, TraktorPlaylist, TraktorTrack,
};

use djcraft_audio::{AudioEngine, DeckId, DeckState, FxUnitParams, TrackMeta};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const MAX_UNDO_DEPTH: usize = 64;

#[derive(Error, Debug)]
pub enum DjError {
    #[error("Deck error: {0}")]
    Deck(String),
    #[error("Sidecar error: {0}")]
    Sidecar(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransitionPlan {
    pub from_track: String,
    pub to_track: String,
    pub from_bpm: f64,
    pub to_bpm: f64,
    pub bpm_delta: f64,
    pub harmonic_compatible: bool,
    pub recommended_transition_bars: u32,
    pub suggested_eq_strategy: String,
}

#[derive(Debug, Clone)]
struct MixerSnapshot {
    deck_a: DeckState,
    deck_b: DeckState,
    deck_c: DeckState,
    deck_d: DeckState,
    crossfader: f64,
    master_volume: f64,
    master_muted: bool,
    headphone_volume: f64,
    headphone_cue_mix: f64,
    headphone_split_cue: bool,
    fx_units: [FxUnitParams; 2],
}

pub struct DjOrchestrator {
    pub deck_a: DeckState,
    pub deck_b: DeckState,
    pub deck_c: DeckState,
    pub deck_d: DeckState,
    pub crossfader: f64,    // -1.0 (full Deck A) to +1.0 (full Deck B)
    pub master_volume: f64, // 0.0 to 1.0
    pub master_muted: bool,
    pub headphone_volume: f64,     // 0.0 to 1.0 (Cue bus level)
    pub headphone_cue_mix: f64,    // 0.0 (100% PFL) to 1.0 (100% Master PGM)
    pub headphone_split_cue: bool, // Single-device Split Mono Cue (L=Cue, R=Master)
    pub fx_units: [FxUnitParams; 2],
    pub crate_tracks: Vec<TrackMeta>,
    undo_stack: Vec<MixerSnapshot>,
    redo_stack: Vec<MixerSnapshot>,
}

impl Default for DjOrchestrator {
    fn default() -> Self {
        Self::new()
    }
}

impl DjOrchestrator {
    pub fn new() -> Self {
        let crate_tracks = vec![
            TrackMeta {
                title: "Subterranean Dub".to_string(),
                artist: "Resonant Swarm".to_string(),
                bpm: 126.0,
                musical_key: "8A".to_string(),
                duration_seconds: 384.0,
            },
            TrackMeta {
                title: "Solaris Flare".to_string(),
                artist: "Antigravity Sound".to_string(),
                bpm: 128.0,
                musical_key: "9A".to_string(),
                duration_seconds: 412.0,
            },
            TrackMeta {
                title: "Danube Midnight".to_string(),
                artist: "Vienna Modular".to_string(),
                bpm: 126.0,
                musical_key: "8B".to_string(),
                duration_seconds: 356.0,
            },
            TrackMeta {
                title: "Velvet Acid Pulse".to_string(),
                artist: "Klangwerk".to_string(),
                bpm: 132.0,
                musical_key: "7A".to_string(),
                duration_seconds: 398.0,
            },
        ];

        let mut orch = Self {
            deck_a: AudioEngine::create_deck(DeckId::DeckA),
            deck_b: AudioEngine::create_deck(DeckId::DeckB),
            deck_c: AudioEngine::create_deck(DeckId::DeckC),
            deck_d: AudioEngine::create_deck(DeckId::DeckD),
            crossfader: 0.0,
            master_volume: 0.75,
            master_muted: false,
            headphone_volume: 0.85,
            headphone_cue_mix: 0.35,
            headphone_split_cue: false,
            fx_units: [FxUnitParams::default_unit(0), FxUnitParams::default_unit(1)],
            crate_tracks,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };

        orch.deck_a.loaded_track = orch.crate_tracks.first().cloned();
        orch.deck_a.is_playing = true;
        orch.deck_b.loaded_track = orch.crate_tracks.get(1).cloned();
        orch.deck_c.loaded_track = orch.crate_tracks.get(2).cloned();

        orch
    }

    pub fn deck(&self, id: DeckId) -> &DeckState {
        match id {
            DeckId::DeckA => &self.deck_a,
            DeckId::DeckB => &self.deck_b,
            DeckId::DeckC => &self.deck_c,
            DeckId::DeckD => &self.deck_d,
        }
    }

    pub fn deck_mut(&mut self, id: DeckId) -> &mut DeckState {
        match id {
            DeckId::DeckA => &mut self.deck_a,
            DeckId::DeckB => &mut self.deck_b,
            DeckId::DeckC => &mut self.deck_c,
            DeckId::DeckD => &mut self.deck_d,
        }
    }

    fn snapshot(&self) -> MixerSnapshot {
        MixerSnapshot {
            deck_a: self.deck_a.clone(),
            deck_b: self.deck_b.clone(),
            deck_c: self.deck_c.clone(),
            deck_d: self.deck_d.clone(),
            crossfader: self.crossfader,
            master_volume: self.master_volume,
            master_muted: self.master_muted,
            headphone_volume: self.headphone_volume,
            headphone_cue_mix: self.headphone_cue_mix,
            headphone_split_cue: self.headphone_split_cue,
            fx_units: self.fx_units.clone(),
        }
    }

    fn restore(&mut self, snap: MixerSnapshot) {
        self.deck_a = snap.deck_a;
        self.deck_b = snap.deck_b;
        self.deck_c = snap.deck_c;
        self.deck_d = snap.deck_d;
        self.crossfader = snap.crossfader;
        self.master_volume = snap.master_volume;
        self.master_muted = snap.master_muted;
        self.headphone_volume = snap.headphone_volume;
        self.headphone_cue_mix = snap.headphone_cue_mix;
        self.headphone_split_cue = snap.headphone_split_cue;
        self.fx_units = snap.fx_units;
    }

    pub(crate) fn push_undo(&mut self) {
        let snap = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO_DEPTH {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            let current = self.snapshot();
            self.redo_stack.push(current);
            self.restore(prev);
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            let current = self.snapshot();
            self.undo_stack.push(current);
            self.restore(next);
            true
        } else {
            false
        }
    }

    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn plan_transition(&self) -> Result<TransitionPlan, DjError> {
        let track_a = self
            .deck_a
            .loaded_track
            .as_ref()
            .ok_or_else(|| DjError::Deck("Deck A empty".to_string()))?;
        let track_b = self
            .deck_b
            .loaded_track
            .as_ref()
            .ok_or_else(|| DjError::Deck("Deck B empty".to_string()))?;

        let eff_bpm_a = track_a.bpm * (1.0 + self.deck_a.pitch_bend_pct / 100.0);
        let eff_bpm_b = track_b.bpm * (1.0 + self.deck_b.pitch_bend_pct / 100.0);
        let harmonic =
            AudioEngine::is_camelot_compatible(&track_a.musical_key, &track_b.musical_key);
        let bpm_delta = eff_bpm_b - eff_bpm_a;

        let strategy = if harmonic {
            "Swap basslines at bar 16; fade Deck A vocals while isolating Deck B high-hats"
        } else {
            "Key clash detected: use a 4-bar drum-only loop bridge and hard-cut melodic stems"
        };

        Ok(TransitionPlan {
            from_track: format!("{} - {}", track_a.artist, track_a.title),
            to_track: format!("{} - {}", track_b.artist, track_b.title),
            from_bpm: eff_bpm_a,
            to_bpm: eff_bpm_b,
            bpm_delta,
            harmonic_compatible: harmonic,
            recommended_transition_bars: if bpm_delta.abs() < 4.0 { 32 } else { 16 },
            suggested_eq_strategy: strategy.to_string(),
        })
    }
}
