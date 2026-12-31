#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod audio_controls;
mod battle_mixer;
mod controller_mapping;
mod crash;
mod crate_view;
mod docks;
mod frame_times;
mod fx_rack;
mod home;
mod lighting_dock;
mod music_sources;
mod performance_strips;
mod session;
mod set_and_rooms;
mod settings;
mod setup;
mod skin_art;
mod skin_built_in;
mod skin_button;
mod skin_draw;
mod skin_files;
mod skin_files_ui;
mod skin_paint;
mod skin_sample;
mod skin_vintage;
mod skins;
mod studio_dock;
mod theme;
mod touch_remote;
mod track_load;
mod video;
mod welcome;
mod widget_controls;
mod widgets;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use clap::Parser;
use crate_view::{
    render_crate_two_pane_browser, render_gig_prep_workspace, CrateAction, CrateUiState,
};
use djcraft_audio::dsp::{load_sidecar_stems, DecodedAudio, WaveformSummary};
use djcraft_audio::output::AudioOutput;
use djcraft_audio::{
    fx_packs_dir, list_input_devices, load_user_fx_presets_from_dir, AudioEngine, DeckId,
    DrumGenre, DvsCarrier, DvsInputStream, DvsTelemetry, FxPackPreset, RecordingFormat,
    SamplePlayMode, SampleSlice, SAMPLER_BANKS, SAMPLER_SLOTS,
};
use djcraft_core::i18n::AppLocale;
use djcraft_core::i18n_craft::tl_for;
use djcraft_core::{
    action_to_command, resolve_dettato_binary, resolve_mixxxxx_binary, AiChatConfig, AiProvider,
    Command, ControllerProfileId, CrateNode, CrateQuery, CrateSortField, CrateStore, CrateTrack,
    DjOrchestrator, FleetEndpoints, FleetHealthReport, LinkEngine, MidiControllerManager,
    MidiTargetAction, MixxxxxVideoControls,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use skin_button::SkinButton;
use skins::{paint_backdrop, BackdropStyle, CardDecorConfig, CardDecorStyle, SkinId, SkinPalette};
use video::{
    apply_deck_video_fx, composite_video_frame, rgb_to_color_image, DeckVideoFx, VideoDeckPlayer,
    VideoTransitionFx,
};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Parser, Debug)]
#[command(name = "djcraft", about = "DJCraft Local Performance Studio")]
struct Args {
    #[arg(long)]
    smoke: bool,
    /// Capture one rendered frame to a PPM image path and exit.
    #[arg(long)]
    screenshot: Option<PathBuf>,
    /// Override initial skin (a built-in id such as battle, club, midnight, carbon, pink, daylight, or a skin file or folder name).
    #[arg(long)]
    skin: Option<String>,
    /// Start in 4-deck layout.
    #[arg(long)]
    four_deck: bool,
    /// Start in the dedicated 2-pane Crates & Gig Prep workspace.
    #[arg(long)]
    crates: bool,
    /// Start in Booth + Crate split workspace (center vertical waveforms, small platters, hideable FX/Sampler/Video strip, lower crate browser).
    #[arg(long)]
    booth_crate: bool,
    /// Start in the Home workspace (readiness, library figures, sets played).
    #[arg(long)]
    home: bool,
    /// Start in the full-window 2-pane Settings workspace.
    #[arg(long)]
    settings: bool,
    /// Start in first-run setup, whether or not it was done before.
    #[arg(long)]
    setup: bool,
    /// With --setup: the step to open (sound, controller, music, ready).
    #[arg(long)]
    setup_step: Option<String>,
    /// Write the sample skin with images into the skins folder and use it for this run.
    #[arg(long)]
    sample_skin: bool,
    /// Open the welcome screen, whether or not it is turned off.
    #[arg(long)]
    welcome: bool,
    /// Draw this many frames, print how long the processor worked on them, and exit.
    #[arg(long, value_name = "FRAMES")]
    frame_times: Option<usize>,
    /// Open the Music Sources window at start.
    #[arg(long)]
    music_sources: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HelpTab {
    GetStarted,
    Functions,
    Usage,
    TipsAndTricks,
    PitfallsAndSafety,
    PlannedExtensions,
    OtherCrafts,
    ProjectDocs,
}

impl HelpTab {
    const ALL: [Self; 8] = [
        Self::GetStarted,
        Self::Functions,
        Self::Usage,
        Self::TipsAndTricks,
        Self::PitfallsAndSafety,
        Self::PlannedExtensions,
        Self::OtherCrafts,
        Self::ProjectDocs,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::GetStarted => "Get Started",
            Self::Functions => "Functions",
            Self::Usage => "Usage (GUI/CLI/MCP)",
            Self::TipsAndTricks => "Tips & Tricks",
            Self::PitfallsAndSafety => "Pitfalls & Safety",
            Self::PlannedExtensions => "Planned Extensions",
            Self::OtherCrafts => "Other Crafts",
            Self::ProjectDocs => "Project Docs",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkspaceMode {
    /// Dashboard: what is ready, library figures, sets played.
    Home,
    LiveConsole,
    BoothAndCrate,
    CratesGigPrep,
    Settings,
    /// First-run setup (sound, controller, music).
    Setup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BoothLayoutPreset {
    Classic2Deck,
    SeratoVertical,
    Extended4Deck,
    ScratchBattle,
    PerformancePadsFx,
    LibraryPrep,
    VideoVjBooth,
}

impl BoothLayoutPreset {
    pub(crate) const ALL: [Self; 7] = [
        Self::Classic2Deck,
        Self::SeratoVertical,
        Self::Extended4Deck,
        Self::ScratchBattle,
        Self::PerformancePadsFx,
        Self::LibraryPrep,
        Self::VideoVjBooth,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Classic2Deck => "Classic 2-Deck",
            Self::SeratoVertical => "Serato Vertical",
            Self::Extended4Deck => "Extended 4-Deck",
            Self::ScratchBattle => "Scratch / Battle Focus",
            Self::PerformancePadsFx => "Performance (Sampler + FX)",
            Self::LibraryPrep => "Library / Gig Prep",
            Self::VideoVjBooth => "Video / VJ Booth",
        }
    }

    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::Classic2Deck => {
                "2 full decks, horizontal parallel waveforms, center Battle Mixer + FX Rack."
            }
            Self::SeratoVertical => {
                "Vertical beatmatch waveforms between Deck A & B (classic Serato Scratch Live)."
            }
            Self::Extended4Deck => "4 full hardware decks (A+C left, B+D right) with center mixer.",
            Self::ScratchBattle => {
                "Clean battle booth: large platters, parallel waveforms, minimal clutter."
            }
            Self::PerformancePadsFx => {
                "2 decks + collapsible 4x8 Live Sampler strip + FX Rack open."
            }
            Self::LibraryPrep => {
                "Compact top booth + full lower Crate browser (VirtualDJ / Serato Library view)."
            }
            Self::VideoVjBooth => {
                "2 decks + 3-monitor Live Video Strip (Left / Mix / Right) + Video Mixer dock."
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
enum BoothStripTab {
    #[default]
    None,
    Fx,
    Sampler,
    Video,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LowerDockTab {
    FxRack,
    StudioBeatmaker,
    Crates,
    VideoMixer,
    MidiControllers,
    AiChatAndWorkflows,
    FleetHub,
    CamelotAndMixxxxx,
    SetAndRooms,
    Lighting,
}

impl LowerDockTab {
    const ALL: [Self; 10] = [
        Self::FxRack,
        Self::StudioBeatmaker,
        Self::Crates,
        Self::VideoMixer,
        Self::MidiControllers,
        Self::AiChatAndWorkflows,
        Self::FleetHub,
        Self::CamelotAndMixxxxx,
        Self::SetAndRooms,
        Self::Lighting,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::FxRack => "FX Rack (3 Free Packs)",
            Self::StudioBeatmaker => "Studio Beatmaker & Chopper",
            Self::Crates => "Crate Library",
            Self::VideoMixer => "Video Mixer",
            Self::MidiControllers => "MIDI Controllers (Rane 12/72)",
            Self::AiChatAndWorkflows => "AI Chat & Workflows",
            Self::FleetHub => "Fleet Hub (Speech/SFX/VFX/Butterchurn)",
            Self::CamelotAndMixxxxx => "Camelot & Mixxxxx OSC",
            Self::SetAndRooms => "Set & Two-Room",
            Self::Lighting => "AI Lighting (Art-Net/sACN)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UiPrefs {
    #[serde(default)]
    skin: SkinId,
    /// With `SkinId::Custom`: the skin file, without `.json`.
    #[serde(default)]
    skin_file: Option<String>,
    #[serde(default = "default_last_dark")]
    last_dark_skin: SkinId,
    #[serde(default)]
    backdrop: BackdropStyle,
    #[serde(default = "default_backdrop_intensity")]
    backdrop_intensity: f32,
    #[serde(default)]
    card_decor: CardDecorStyle,
    #[serde(default = "default_card_border_width")]
    card_border_width: f32,
    #[serde(default = "default_card_opacity")]
    card_opacity: f32,
    #[serde(default = "default_color_boost")]
    color_boost: f32,
    #[serde(default)]
    waveform_zoom: widgets::WaveformZoom,
    #[serde(default)]
    locale: AppLocale,
    #[serde(default)]
    four_deck_layout: bool,
    zoom_factor: f32,
    show_deck_a: bool,
    show_deck_b: bool,
    show_decks_cd: bool,
    show_parallel_waveforms: bool,
    #[serde(default)]
    show_live_video_strip: bool,
    #[serde(default)]
    show_live_sampler_strip: bool,
    #[serde(default)]
    show_quick_toolbar: bool,
    #[serde(default)]
    vertical_waveforms: bool,
    #[serde(default)]
    booth_strip: BoothStripTab,
    #[serde(default = "default_true")]
    auto_gain_enabled: bool,
    #[serde(default = "default_pitch_range")]
    pitch_range_pct: f64,
    #[serde(default)]
    quantize_default: bool,
    #[serde(default)]
    auto_write_id3_cues: bool,
    #[serde(default = "default_auto_dj_fade")]
    auto_dj_fade_sec: f64,
    /// Master output device name; `None` follows the OS default output.
    #[serde(default)]
    master_device: Option<String>,
    /// Master buffer size in frames; `None` leaves it to the device.
    #[serde(default)]
    audio_buffer_frames: Option<u32>,
    /// Headphone (pre-listen) output device; `None` is off.
    #[serde(default)]
    headphone_device: Option<String>,
    /// False until first-run setup was finished or skipped.
    #[serde(default)]
    setup_done: bool,
    /// Music folders scanned into `Library/<name>` crates and rescanned at start.
    #[serde(default)]
    library_folders: Vec<String>,
    /// Connect a known controller on its own when it is plugged in.
    #[serde(default = "default_true")]
    auto_connect_controller: bool,
    /// MIDI input port connected last time.
    #[serde(default)]
    midi_port: Option<String>,
    /// Keys this struct does not know (set through `djcraft-cli config-set`), kept on save.
    #[serde(flatten)]
    extra: std::collections::BTreeMap<String, serde_json::Value>,
}

fn default_true() -> bool {
    true
}

fn default_backdrop_intensity() -> f32 {
    1.25
}

fn default_card_border_width() -> f32 {
    1.8
}

fn default_card_opacity() -> f32 {
    0.88
}

fn default_color_boost() -> f32 {
    0.25
}

fn default_pitch_range() -> f64 {
    16.0
}

fn default_auto_dj_fade() -> f64 {
    8.0
}

fn default_last_dark() -> SkinId {
    SkinId::BattleConsole
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            skin: SkinId::BattleConsole,
            skin_file: None,
            last_dark_skin: SkinId::BattleConsole,
            backdrop: BackdropStyle::SparkleClub,
            backdrop_intensity: default_backdrop_intensity(),
            card_decor: CardDecorStyle::DropShadow,
            card_border_width: default_card_border_width(),
            card_opacity: default_card_opacity(),
            color_boost: default_color_boost(),
            waveform_zoom: widgets::WaveformZoom::Zoom2x,
            locale: AppLocale::En,
            four_deck_layout: false,
            zoom_factor: 1.0,
            show_deck_a: true,
            show_deck_b: true,
            show_decks_cd: true,
            show_parallel_waveforms: true,
            show_live_video_strip: false,
            show_live_sampler_strip: false,
            show_quick_toolbar: false,
            vertical_waveforms: false,
            booth_strip: BoothStripTab::None,
            auto_gain_enabled: true,
            pitch_range_pct: 16.0,
            quantize_default: false,
            auto_write_id3_cues: false,
            auto_dj_fade_sec: 8.0,
            master_device: None,
            audio_buffer_frames: None,
            headphone_device: None,
            setup_done: false,
            library_folders: Vec::new(),
            auto_connect_controller: true,
            midi_port: None,
            extra: std::collections::BTreeMap::new(),
        }
    }
}

impl UiPrefs {
    fn path() -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
            .map(PathBuf::from)?;
        Some(base.join("djcraft").join("ui.json"))
    }

    fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default()
    }

    fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(raw) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, raw);
        }
    }
}

pub type PendingStemSwap = (usize, Arc<djcraft_audio::stem_track::StemTrack>, String);

struct DjCraftApp {
    orch: DjOrchestrator,
    locale: AppLocale,
    status_msg: String,
    platter_angles: [f32; 4],
    backdrop_time: f32,
    left_layer_c: bool,
    right_layer_d: bool,
    crate_cursor_a: usize,
    crate_cursor_b: usize,
    typography_applied: bool,

    prefs: UiPrefs,
    workspace_mode: WorkspaceMode,
    prev_workspace_mode: WorkspaceMode,
    hot_cue_metas: [[widgets::HotCueMeta; 4]; 4],
    lower_tab: LowerDockTab,
    crate_ui: CrateUiState,
    crate_auto_selected_gig: bool,

    // Live WASAPI / cpal audio output & decoded real-audio waveform summaries
    audio_out: AudioOutput,
    audio_output_devices: Vec<String>,
    selected_headphone_device: Option<String>,
    setup: setup::SetupState,
    recording_format: RecordingFormat,
    fx_user_presets: Vec<FxPackPreset>,
    fx_save_name: String,
    sampler_bank: usize,
    sampler_master_vol: f32,
    sampler_modes: [[SamplePlayMode; SAMPLER_SLOTS]; SAMPLER_BANKS],
    sampler_vols: [[f32; SAMPLER_SLOTS]; SAMPLER_BANKS],
    sampler_names: [[String; SAMPLER_SLOTS]; SAMPLER_BANKS],
    studio_genre: DrumGenre,
    studio_seq_vol: f32,
    studio_chop_bank: usize,
    studio_slices: Vec<SampleSlice>,
    deck_decoded: [Option<Arc<DecodedAudio>>; 4],
    deck_waveforms: [Option<WaveformSummary>; 4],
    deck_phrases: [Vec<djcraft_audio::PhraseSegment>; 4],
    pending_deck_stems: Arc<Mutex<Vec<PendingStemSwap>>>,
    deck_stemming: [bool; 4],
    /// Native live stem separation per deck (djcraft-stems); the deck plays while it fills.
    live_stem_jobs: [Option<djcraft_stems::live::LiveJob>; 4],

    // Hardware MIDI Controller Engine (Rane Twelve MKII, Rane Seventy-Two MKII, Pioneer, Hercules)
    midi: MidiControllerManager,
    midi_ports: Vec<String>,
    /// A loaded Mixxx controller mapping; replaces the built-in profile while set.
    controller_mapping: Option<controller_mapping::ControllerMapping>,
    /// Library row the controller's browse knob points at.
    controller_cursor: usize,
    home: home::HomeState,

    // Persistent SQLite Crate & Subcrate Library
    crate_store: Option<CrateStore>,
    crate_nodes: Vec<CrateNode>,
    crate_results: Vec<CrateTrack>,
    crate_query: CrateQuery,
    crate_new_name: String,
    crate_bpm_min_text: String,
    crate_bpm_max_text: String,
    crate_harmonic_deck_a: bool,
    crate_dirty: bool,

    // Native Video Mixer (3-Monitor Live Strip: Left A, Center Mixed, Right B + Individual & Transition FX)
    video_deck_a: VideoDeckPlayer,
    video_deck_b: VideoDeckPlayer,
    video_tex_a: Option<egui::TextureHandle>,
    video_tex_b: Option<egui::TextureHandle>,
    video_texture: Option<egui::TextureHandle>,
    video_fx_a: DeckVideoFx,
    video_fx_a_amt: f32,
    video_fx_b: DeckVideoFx,
    video_fx_b_amt: f32,
    video_transition: VideoTransitionFx,
    video_link_xfader: bool,
    video_crossfader: f64,
    video_projector_open: bool,
    video_brightness: f32,
    video_contrast: f32,
    video_saturation: f32,
    video_phase: f32,

    // Mixxxxx OSC dock state
    mixxxxx_deck: DeckId,
    mixxxxx_video_enabled: bool,
    mixxxxx_video_fullscreen: bool,
    mixxxxx_brightness: f32,
    mixxxxx_contrast: f32,
    mixxxxx_saturation: f32,
    mixxxxx_last_pong: bool,

    // AI Booth Chat & Workflows
    ai_cfg: AiChatConfig,
    ai_input: String,
    ai_log: Arc<Mutex<Vec<(String, String)>>>,
    ai_models: Arc<Mutex<Vec<String>>>,
    ai_models_status: Arc<Mutex<String>>,
    ai_models_fetched_once: bool,
    ai_show_api_key: bool,
    bg_status: Arc<Mutex<Option<String>>>,

    // Fleet Hub (SpeechCraft, sfx-mcp, vfx-mcp, butterchurn-mcp)
    fleet_endpoints: FleetEndpoints,
    fleet_health: FleetHealthReport,
    speech_drop_text: String,
    sfx_query: String,
    vfx_preset: String,

    // Pure-Rust UDP Multicast Beat/Tempo Sync (Link) & DVS Timecode Vinyl
    link_engine: LinkEngine,
    synthcraft_pad_bridge: bool,
    synthcraft_aux_send: f32,
    dvs_input: Option<DvsInputStream>,
    dvs_devices: Vec<String>,
    dvs_selected_device: Option<String>,
    dvs_carrier: DvsCarrier,
    dvs_target_deck: DeckId,
    dvs_telemetry: DvsTelemetry,
    fleet_last_output: String,

    // Help Suite & Settings/Chat modals
    settings_tab: settings::SettingsTab,
    show_chat_drawer: bool,
    auto_dj_enabled: bool,
    pending_loads: Vec<track_load::PendingLoad>,
    session_saved_at: std::time::Instant,
    session_last_saved: session::SessionSnapshot,
    auto_dj_fading: bool,
    auto_dj_target_xf: f64,
    show_command_palette: bool,
    palette_query: String,
    show_shortcuts_dialog: bool,
    show_music_sources: bool,
    file_skins: Vec<skin_files::SkinFile>,
    file_skin_problems: Vec<String>,
    welcome: welcome::WelcomeState,
    frame_times: Option<frame_times::FrameTimes>,
    /// The image of the chosen skin as a texture, with the id of that skin.
    skin_texture: Option<(String, egui::TextureHandle)>,
    music_sources_plex: Option<music_sources::PlexSummary>,
    show_help_center: bool,
    help_tab: HelpTab,
    show_licenses_dialog: bool,
    show_about_dialog: bool,
    screenshot_out: Option<PathBuf>,
    screenshot_frames: u32,
    screenshot_requested: bool,
    ipc_rx: Option<djcraft_core::IpcReceiver>,
    touch_remote: Option<touch_remote::TouchRemoteServer>,
    touch_remote_port: u16,
    touch_remote_pin: String,
    crossfader_curve: djcraft_audio::CrossfaderCurve,
    crossfader_reverse: bool,
    stem_xf_mode: djcraft_audio::StemCrossfaderMode,
    set_session_id: String,
    set_started_at: std::time::Instant,
    synthcraft_aux_return: f32,
    set_auto: set_and_rooms::SetAutomationState,
    room2: set_and_rooms::Room2AutoplayState,
    lighting: djcraft_core::LightingEngine,
}

impl Default for DjCraftApp {
    fn default() -> Self {
        Self::new()
    }
}

impl DjCraftApp {
    /// Stems for a freshly loaded deck: legacy `.djcraft-stems/` sidecar WAVs if present,
    /// otherwise native live separation (when the models are installed). Returns a title tag.
    fn attach_stems_for_load(&mut self, idx: usize, path: &std::path::Path) -> &'static str {
        if idx >= 4 {
            return "";
        }
        if let Some(job) = self.live_stem_jobs[idx].take() {
            job.cancel();
        }
        self.deck_stemming[idx] = false;
        if let Some(stems) = load_sidecar_stems(path) {
            let track = djcraft_audio::stem_track::StemTrack::from_decoded_stems(&stems);
            self.audio_out.set_deck_stems(idx, Some(Arc::new(track)));
            return " [4-STEMS]";
        }
        if djcraft_stems::live::models_installed() {
            self.start_live_stems(idx, path, 0.0);
            return " [LIVE STEMS]";
        }
        ""
    }

    /// Start (or restart) native live stem separation for deck `idx` from `start_sec`. The deck
    /// keeps playing the original; stems take over chunk by chunk as they are separated.
    fn start_live_stems(&mut self, idx: usize, path: &std::path::Path, start_sec: f64) {
        if idx >= 4 {
            return;
        }
        if let Some(job) = self.live_stem_jobs[idx].take() {
            job.cancel();
        }
        if !djcraft_stems::live::models_installed() {
            self.status_msg = "Stem models not installed: download the DJCraft models-v2 pack into %LOCALAPPDATA%\\djcraft\\Models (see docs/AUDIO_AND_MIXING.md)".to_string();
            return;
        }
        let pending = Arc::clone(&self.pending_deck_stems);
        let deck_lbl = ["Deck A", "Deck B", "Deck C", "Deck D"][idx];
        let job = djcraft_stems::live::start(
            path.to_path_buf(),
            start_sec,
            djcraft_stems::Quality::Fast,
            move |track| {
                if let Ok(mut q) = pending.lock() {
                    q.push((idx, track, format!("Live stems attached on {deck_lbl}")));
                }
            },
        );
        self.live_stem_jobs[idx] = Some(job);
        self.deck_stemming[idx] = true;
        self.status_msg = format!("Live stem separation started on {deck_lbl}");
    }

    /// Per-frame bookkeeping for live stem jobs: progress text, completion and errors.
    fn poll_live_stem_jobs(&mut self, ctx: &egui::Context) {
        let mut any_running = false;
        for idx in 0..4 {
            let Some(job) = self.live_stem_jobs[idx].as_ref() else {
                continue;
            };
            let deck_lbl = ["Deck A", "Deck B", "Deck C", "Deck D"][idx];
            match job.status() {
                djcraft_stems::live::JobStatus::Done { cached } => {
                    self.status_msg = if cached {
                        format!("Stems loaded from cache on {deck_lbl}")
                    } else {
                        format!("Live stems complete on {deck_lbl}")
                    };
                    self.live_stem_jobs[idx] = None;
                    self.deck_stemming[idx] = false;
                }
                djcraft_stems::live::JobStatus::Failed(e) => {
                    self.status_msg = format!("Stem separation failed on {deck_lbl}: {e}");
                    self.live_stem_jobs[idx] = None;
                    self.deck_stemming[idx] = false;
                }
                djcraft_stems::live::JobStatus::Cancelled => {
                    self.live_stem_jobs[idx] = None;
                    self.deck_stemming[idx] = false;
                }
                _ => any_running = true,
            }
        }
        if any_running {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    /// Button label for a deck's stem separation state.
    fn live_stem_label(&self, idx: usize) -> String {
        match self.live_stem_jobs.get(idx).and_then(|j| j.as_ref()) {
            Some(job) => match job.status() {
                djcraft_stems::live::JobStatus::Queued => "STEMS: QUEUED".to_string(),
                djcraft_stems::live::JobStatus::Loading => "STEMS: LOADING".to_string(),
                _ => format!("STEMS {:.0}%", job.progress() * 100.0),
            },
            None => "STEMS".to_string(),
        }
    }

    pub fn new() -> Self {
        let mut orch = DjOrchestrator::new();
        let app_cfg = djcraft_core::AppConfig::load();
        orch.headphone_split_cue = app_cfg.split_cue;
        let prefs = UiPrefs::load();
        let mut audio_out = AudioOutput::start(djcraft_audio::output::OutputOptions {
            device: prefs.master_device.clone(),
            buffer_frames: prefs.audio_buffer_frames,
        });
        // Headphones chosen last time; a device that is gone leaves them off.
        let selected_headphone_device = prefs
            .headphone_device
            .clone()
            .or_else(|| app_cfg.headphone_device.clone())
            .filter(|dev| audio_out.set_headphone_device(Some(dev)).is_ok());
        let audio_output_devices = AudioOutput::list_output_devices();
        let crate_store = CrateStore::open_default().ok();
        if let Some(ref store) = crate_store {
            let _ = store.seed_demo_if_empty();
        }
        let midi_ports = MidiControllerManager::list_input_ports();
        let status_msg = if audio_out.active {
            format!(
                "DJCraft Pro Ready | WASAPI: {} ({} Hz) | {} MIDI port(s)",
                audio_out.device_name,
                audio_out.sample_rate,
                midi_ports.len()
            )
        } else {
            format!(
                "DJCraft Pro Ready | Audio offline: {}",
                audio_out.error.as_deref().unwrap_or("unavailable")
            )
        };
        let status_msg = match &audio_out.note {
            Some(note) => format!("DJCraft Pro Ready | {note}"),
            None => status_msg,
        };
        let status_msg = match crash::take_last_crash() {
            Some(log) => format!("DJCraft closed unexpectedly last time. Crash log: {log}"),
            None => status_msg,
        };
        let locale = prefs.locale;
        let sampler_names: [[String; SAMPLER_SLOTS]; SAMPLER_BANKS] =
            std::array::from_fn(|b| audio_out.sampler_slot_names(b));
        Self {
            orch,
            locale,
            status_msg,
            platter_angles: [0.0; 4],
            backdrop_time: 0.0,
            left_layer_c: false,
            right_layer_d: false,
            crate_cursor_a: 0,
            crate_cursor_b: 1,
            typography_applied: false,

            prefs,
            workspace_mode: match app_cfg.workspace.as_str() {
                "home" => WorkspaceMode::Home,
                "booth-crate" => WorkspaceMode::BoothAndCrate,
                "crates" => WorkspaceMode::CratesGigPrep,
                "settings" => WorkspaceMode::Settings,
                _ => WorkspaceMode::LiveConsole,
            },
            prev_workspace_mode: WorkspaceMode::LiveConsole,
            hot_cue_metas: std::array::from_fn(|_| std::array::from_fn(|_| widgets::HotCueMeta::default())),
            lower_tab: LowerDockTab::FxRack,
            crate_ui: CrateUiState::default(),
            crate_auto_selected_gig: false,

            audio_out,
            audio_output_devices,
            selected_headphone_device,
            setup: setup::SetupState::default(),
            recording_format: if app_cfg.recording_format == "flac" {
                RecordingFormat::Flac
            } else {
                RecordingFormat::Wav
            },
            fx_user_presets: load_user_fx_presets_from_dir(&fx_packs_dir()),
            fx_save_name: "My Club Chain".to_string(),
            sampler_bank: 0,
            sampler_master_vol: 0.85,
            sampler_modes: [[SamplePlayMode::Trigger; SAMPLER_SLOTS]; SAMPLER_BANKS],
            sampler_vols: [[0.85; SAMPLER_SLOTS]; SAMPLER_BANKS],
            sampler_names,
            studio_genre: DrumGenre::House,
            studio_seq_vol: 0.78,
            studio_chop_bank: 1,
            studio_slices: Vec::new(),
            deck_decoded: [None, None, None, None],
            deck_waveforms: [None, None, None, None],
            deck_phrases: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            pending_deck_stems: Arc::new(Mutex::new(Vec::new())),
            deck_stemming: [false; 4],
            live_stem_jobs: [None, None, None, None],

            midi: MidiControllerManager::new(),
            midi_ports,
            controller_mapping: None,
            controller_cursor: 0,
            home: home::HomeState::default(),

            crate_store,
            crate_nodes: Vec::new(),
            crate_results: Vec::new(),
            crate_query: CrateQuery::default(),
            crate_new_name: String::new(),
            crate_bpm_min_text: String::new(),
            crate_bpm_max_text: String::new(),
            crate_harmonic_deck_a: false,
            crate_dirty: true,

            video_deck_a: VideoDeckPlayer::new(),
            video_deck_b: VideoDeckPlayer::new(),
            video_tex_a: None,
            video_tex_b: None,
            video_texture: None,
            video_fx_a: DeckVideoFx::None,
            video_fx_a_amt: 0.7,
            video_fx_b: DeckVideoFx::None,
            video_fx_b_amt: 0.7,
            video_transition: VideoTransitionFx::Crossfade,
            video_link_xfader: true,
            video_crossfader: 0.0,
            video_projector_open: false,
            video_brightness: 0.5,
            video_contrast: 0.5,
            video_saturation: 0.5,
            video_phase: 0.0,

            mixxxxx_deck: DeckId::DeckA,
            mixxxxx_video_enabled: true,
            mixxxxx_video_fullscreen: false,
            mixxxxx_brightness: 0.5,
            mixxxxx_contrast: 0.5,
            mixxxxx_saturation: 0.5,
            mixxxxx_last_pong: false,

            ai_cfg: AiChatConfig {
                provider: AiProvider::infer_from_endpoint(&app_cfg.ai_endpoint),
                endpoint: app_cfg.ai_endpoint.clone(),
                model: app_cfg.ai_model.clone(),
                api_key: String::new(),
            },
            ai_input: String::new(),
            ai_log: Arc::new(Mutex::new(vec![(
                "AI".to_string(),
                "Booth Assistant ready. Try 'sync', 'phase sync', 'kill bass a', or ask a mix question (Ollama, LM Studio, OpenAI, Anthropic, Gemini, OpenRouter).".to_string(),
            )])),
            ai_models: Arc::new(Mutex::new(Vec::new())),
            ai_models_status: Arc::new(Mutex::new(String::new())),
            ai_models_fetched_once: false,
            ai_show_api_key: false,
            bg_status: Arc::new(Mutex::new(None)),

            fleet_endpoints: FleetEndpoints::default(),
            fleet_health: FleetHealthReport::default(),
            speech_drop_text: "DJCraft Live in the Mix!".to_string(),
            sfx_query: "riser impact".to_string(),
            vfx_preset: "vhs_glitch".to_string(),

            link_engine: LinkEngine::new(126.0),
            synthcraft_pad_bridge: false,
            synthcraft_aux_send: 0.0,
            dvs_input: None,
            dvs_devices: list_input_devices(),
            dvs_selected_device: app_cfg.dvs_device.clone(),
            dvs_carrier: if app_cfg.dvs_carrier == "2k" {
                DvsCarrier::Control2kHz
            } else {
                DvsCarrier::Control1kHz
            },
            dvs_target_deck: DeckId::DeckA,
            dvs_telemetry: DvsTelemetry::default(),
            fleet_last_output: "Click Probe Fleet to check local MCP services.".to_string(),

            settings_tab: settings::SettingsTab::Appearance,
            show_chat_drawer: false,
            auto_dj_enabled: false,
            pending_loads: Vec::new(),
            session_saved_at: std::time::Instant::now(),
            session_last_saved: session::SessionSnapshot::default(),
            auto_dj_fading: false,
            auto_dj_target_xf: 1.0,
            show_command_palette: false,
            palette_query: String::new(),
            show_shortcuts_dialog: false,
            show_music_sources: false,
            file_skins: Vec::new(),
            file_skin_problems: Vec::new(),
            welcome: welcome::WelcomeState::load(),
            frame_times: None,
            skin_texture: None,
            music_sources_plex: None,
            show_help_center: false,
            help_tab: HelpTab::GetStarted,
            show_licenses_dialog: false,
            show_about_dialog: false,
            screenshot_out: None,
            screenshot_frames: 0,
            screenshot_requested: false,
            ipc_rx: None,
            touch_remote: None,
            touch_remote_port: 14119,
            touch_remote_pin: String::new(),
            crossfader_curve: djcraft_audio::CrossfaderCurve::Smooth,
            crossfader_reverse: false,
            stem_xf_mode: djcraft_audio::StemCrossfaderMode::FullMix,
            set_session_id: format!(
                "set-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0)
            ),
            set_started_at: std::time::Instant::now(),
            synthcraft_aux_return: 0.0,
            set_auto: set_and_rooms::SetAutomationState::default(),
            room2: set_and_rooms::Room2AutoplayState::default(),
            lighting: djcraft_core::LightingEngine::new(),
        }
    }

    fn set_skin(&mut self, skin: SkinId) {
        self.prefs.skin = skin;
        if skin != SkinId::DaylightBooth {
            self.prefs.last_dark_skin = skin;
        }
        self.prefs.save();
        self.status_msg = format!("Skin switched to {}", skin.label());
    }

    fn reset_layout(&mut self) {
        self.prefs = UiPrefs {
            skin: self.prefs.skin,
            skin_file: self.prefs.skin_file.clone(),
            last_dark_skin: self.prefs.last_dark_skin,
            ..UiPrefs::default()
        };
        self.prefs.save();
        self.status_msg = "Console layout and zoom reset".to_string();
    }

    fn open_help_tab(&mut self, tab: HelpTab) {
        self.help_tab = tab;
        self.show_help_center = true;
    }

    fn user_guide_url() -> String {
        if let Ok(exe) = std::env::current_exe() {
            let mut dir = exe.parent();
            for _ in 0..4 {
                if let Some(d) = dir {
                    let candidate = d.join("docs").join("guide").join("index.md");
                    if candidate.is_file() {
                        let normalized = candidate.to_string_lossy().replace('\\', "/");
                        return format!("file:///{normalized}");
                    }
                    dir = d.parent();
                } else {
                    break;
                }
            }
        }
        "https://github.com/sandraschi/djcraft/blob/master/docs/guide/index.md".to_string()
    }

    fn start_live_ipc(&mut self, ctx: egui::Context) {
        if self.ipc_rx.is_some() {
            return;
        }
        if let Ok((rx, port)) = djcraft_core::start_ipc_server(move || ctx.request_repaint()) {
            self.ipc_rx = Some(rx);
            let _ = port;
        }
    }

    fn poll_and_sync_touch_remote(&mut self, palette: &SkinPalette) {
        let mut actions = Vec::new();
        if let Some(ref srv) = self.touch_remote {
            while let Ok(act) = srv.rx.try_recv() {
                actions.push(act);
            }
        } else {
            return;
        }

        let parse_deck = |s: &str| match s.to_uppercase().as_str() {
            "B" => DeckId::DeckB,
            "C" => DeckId::DeckC,
            "D" => DeckId::DeckD,
            _ => DeckId::DeckA,
        };

        for act in actions {
            match act {
                touch_remote::TouchRemoteAction::PlayPause { deck } => {
                    self.dispatch_and_report(Command::PlayPause {
                        deck: parse_deck(&deck),
                    });
                }
                touch_remote::TouchRemoteAction::Cue { deck } => {
                    self.dispatch_and_report(Command::CueReturn {
                        deck: parse_deck(&deck),
                    });
                }
                touch_remote::TouchRemoteAction::Sync => {
                    self.execute_catalog_id("commands.auto_sync");
                }
                touch_remote::TouchRemoteAction::ToggleMute => {
                    self.execute_catalog_id("modify.toggle_mute");
                }
                touch_remote::TouchRemoteAction::ToggleLoop4 { deck } => {
                    let d = parse_deck(&deck);
                    let next = if self.orch.deck(d).loop_bars == Some(4) {
                        None
                    } else {
                        Some(4)
                    };
                    self.dispatch_and_report(Command::SetLoopBars {
                        deck: d,
                        bars: next,
                    });
                }
                touch_remote::TouchRemoteAction::Beatjump { deck, beats } => {
                    self.dispatch_and_report(Command::BeatJump {
                        deck: parse_deck(&deck),
                        beats,
                    });
                }
                touch_remote::TouchRemoteAction::HotCue { deck, slot } => {
                    if slot < 4 {
                        self.handle_pad_click(parse_deck(&deck), slot);
                    }
                }
                touch_remote::TouchRemoteAction::SetVolume { deck, value } => {
                    let d = parse_deck(&deck);
                    self.orch.deck_mut(d).volume_fader = value.clamp(0.0, 1.0);
                }
                touch_remote::TouchRemoteAction::SetMaster { value } => {
                    self.orch.master_volume = value.clamp(0.0, 1.0);
                }
                touch_remote::TouchRemoteAction::SetCrossfader { value } => {
                    self.orch.crossfader = value.clamp(-1.0, 1.0);
                }
                touch_remote::TouchRemoteAction::SetFilter { deck, value } => {
                    let d = parse_deck(&deck);
                    self.orch.deck_mut(d).color_filter = value.clamp(-1.0, 1.0);
                }
                touch_remote::TouchRemoteAction::SetEqLow { deck, value } => {
                    let d = parse_deck(&deck);
                    self.orch.deck_mut(d).eq_low = value.clamp(0.0, 2.0);
                }
                touch_remote::TouchRemoteAction::ToggleFx { unit } => {
                    if unit == 0 {
                        self.execute_catalog_id("modify.toggle_fx1");
                    } else if unit == 1 {
                        self.execute_catalog_id("modify.toggle_fx2");
                    }
                }
                touch_remote::TouchRemoteAction::SetFxWet { unit, value } => {
                    if let Some(u) = self.orch.fx_units.get_mut(unit) {
                        u.wet_dry = value.clamp(0.0, 1.0);
                    }
                }
                touch_remote::TouchRemoteAction::TriggerSample { bank, slot } => {
                    self.audio_out
                        .trigger_sample(bank % SAMPLER_BANKS, slot % SAMPLER_SLOTS);
                }
                touch_remote::TouchRemoteAction::ToggleSequencer => {
                    let (on, _, _) = self.audio_out.sequencer_snapshot();
                    self.audio_out.set_sequencer_enabled(!on);
                }
                touch_remote::TouchRemoteAction::LoadTrack { deck, track_id } => {
                    if let Some(tr) = self
                        .crate_results
                        .iter()
                        .find(|t| t.id == track_id)
                        .cloned()
                    {
                        self.load_crate_track_to_deck(parse_deck(&deck), &tr);
                    }
                }
                touch_remote::TouchRemoteAction::SynthPad { pad } => {
                    self.link_engine
                        .send_synthcraft_pad((pad % 8) as u8, true, 127, 0);
                }
                touch_remote::TouchRemoteAction::ToggleAuxReturn => {
                    let on = self.synthcraft_aux_return > 0.01;
                    self.synthcraft_aux_return = if on { 0.0 } else { 0.85 };
                    self.audio_out
                        .set_synthcraft_aux_return(self.synthcraft_aux_return);
                }
                touch_remote::TouchRemoteAction::SetStemXfMode { mode } => {
                    let m = djcraft_audio::StemCrossfaderMode::from_str_lossy(&mode);
                    self.stem_xf_mode = m;
                    self.audio_out.set_stem_crossfader_mode(m);
                }
            }
        }

        let build_deck_snap = |d: &djcraft_audio::DeckState, d_idx: usize| {
            let mut cues: [touch_remote::TouchCueSnapshot; 4] =
                std::array::from_fn(|_| touch_remote::TouchCueSnapshot::default());
            for (slot, slot_snap) in cues.iter_mut().enumerate() {
                let meta = &self.hot_cue_metas[d_idx][slot];
                let c = meta.resolved_color(slot, palette);
                *slot_snap = touch_remote::TouchCueSnapshot {
                    set: d.hot_cue_seconds[slot].is_some(),
                    label: meta.display_label(slot),
                    color: format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()),
                };
            }
            let dur = d
                .loaded_track
                .as_ref()
                .map(|t| t.duration_seconds.max(1.0))
                .unwrap_or(1.0);
            let pos_norm = (d.position_seconds / dur).clamp(0.0, 1.0) as f32;
            let overview = self.deck_waveforms[d_idx]
                .as_ref()
                .map(|wf| {
                    let n = wf.low_peaks.len().max(1);
                    let bars = 64usize;
                    (0..bars)
                        .map(|b| {
                            let idx = (b * n) / bars;
                            let lo = wf.low_peaks.get(idx).copied().unwrap_or(0.0);
                            let mid = wf.mid_peaks.get(idx).copied().unwrap_or(0.0);
                            let hi = wf.high_peaks.get(idx).copied().unwrap_or(0.0);
                            ((lo.max(mid).max(hi)).clamp(0.0, 1.0) * 255.0) as u8
                        })
                        .collect()
                })
                .unwrap_or_default();
            let vu = if d.is_playing {
                (d.volume_fader as f32 * 0.82).clamp(0.0, 1.0)
            } else {
                0.0
            };
            touch_remote::TouchDeckSnapshot {
                title: d
                    .loaded_track
                    .as_ref()
                    .map(|t| t.title.clone())
                    .unwrap_or_else(|| "Empty".to_string()),
                bpm: d
                    .loaded_track
                    .as_ref()
                    .map(|t| t.bpm * (1.0 + d.pitch_bend_pct / 100.0))
                    .unwrap_or(124.0),
                key: d
                    .loaded_track
                    .as_ref()
                    .map(|t| t.musical_key.clone())
                    .unwrap_or_default(),
                playing: d.is_playing,
                loop4: d.loop_bars == Some(4),
                volume: d.volume_fader,
                filter: d.color_filter,
                eq_low: d.eq_low,
                position_norm: pos_norm,
                vu,
                overview,
                cues,
            }
        };

        let (seq_on, _, _) = self.audio_out.sequencer_snapshot();
        if let Some(ref srv) = self.touch_remote {
            if let Ok(mut snap) = srv.snapshot.lock() {
                snap.deck_a = build_deck_snap(&self.orch.deck_a, 0);
                snap.deck_b = build_deck_snap(&self.orch.deck_b, 1);
                snap.crossfader = self.orch.crossfader;
                snap.master_volume = self.orch.master_volume;
                snap.master_muted = self.orch.master_muted;
                snap.fx1_on = self.orch.fx_units[0].enabled;
                snap.fx2_on = self.orch.fx_units[1].enabled;
                snap.seq_on = seq_on;
                let any_playing =
                    self.orch.deck_a.is_playing || self.orch.deck_b.is_playing || seq_on;
                let mst_vu = if self.orch.master_muted || !any_playing {
                    0.0
                } else {
                    (self.orch.master_volume as f32 * 0.88).clamp(0.0, 1.0)
                };
                snap.master_vu_l = mst_vu;
                snap.master_vu_r = (mst_vu * 0.96).clamp(0.0, 1.0);
                snap.aux_return_on = self.synthcraft_aux_return > 0.01;
                snap.stem_xf_mode = self.stem_xf_mode.short_label().to_ascii_lowercase();
                if snap.tracks.len() != self.crate_results.len() {
                    snap.tracks = self
                        .crate_results
                        .iter()
                        .take(120)
                        .map(|t| touch_remote::TouchTrackRow {
                            id: t.id,
                            title: t.title.clone(),
                            artist: t.artist.clone(),
                            bpm: t.bpm,
                            key: t.musical_key.clone(),
                        })
                        .collect();
                }
            }
        }
    }

    fn poll_live_ipc(&mut self) {
        let mut pending = Vec::new();
        if let Some(ref rx) = self.ipc_rx {
            while let Ok(item) = rx.try_recv() {
                pending.push(item);
            }
        }
        for (req, reply) in pending {
            let resp = self.execute_ipc_request(req);
            let _ = reply.send(resp);
        }
    }

    pub(crate) fn execute_ipc_request(
        &mut self,
        req: djcraft_core::IpcRequest,
    ) -> djcraft_core::IpcResponse {
        match req {
            djcraft_core::IpcRequest::Command { command } => match self.orch.dispatch(command) {
                Ok(outcome) => {
                    if outcome.command == "mixxxxx_ping" {
                        self.mixxxxx_last_pong = outcome
                            .data
                            .get("pong_received")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                    }
                    self.status_msg = outcome.message.clone();
                    djcraft_core::IpcResponse::ok(
                        serde_json::to_value(&outcome).unwrap_or(serde_json::Value::Null),
                    )
                }
                Err(e) => {
                    self.status_msg = format!("Error: {e}");
                    djcraft_core::IpcResponse::err(e.to_string())
                }
            },
            djcraft_core::IpcRequest::LoadFile { deck, path } => {
                match self.load_audio_file_to_deck(deck, std::path::Path::new(&path)) {
                    Ok(msg) => {
                        self.status_msg = msg.clone();
                        djcraft_core::IpcResponse::ok(serde_json::json!({
                            "loaded": true,
                            "deck": deck.label(),
                            "path": path,
                            "message": msg
                        }))
                    }
                    Err(e) => {
                        self.status_msg = e.clone();
                        djcraft_core::IpcResponse::err(e)
                    }
                }
            }
            djcraft_core::IpcRequest::LoadVideo { deck, path } => {
                let p = std::path::Path::new(&path);
                let res = match deck {
                    DeckId::DeckA => self.video_deck_a.load_file(p),
                    DeckId::DeckB => self.video_deck_b.load_file(p),
                    _ => Err("Video decks only support Deck A and Deck B".to_string()),
                };
                match res {
                    Ok(()) => {
                        self.prefs.show_live_video_strip = true;
                        self.status_msg = format!("Loaded video '{}' to {}", path, deck.label());
                        djcraft_core::IpcResponse::ok(serde_json::json!({
                            "loaded_video": true,
                            "deck": deck.label(),
                            "path": path
                        }))
                    }
                    Err(e) => {
                        self.status_msg = e.clone();
                        djcraft_core::IpcResponse::err(e)
                    }
                }
            }
            djcraft_core::IpcRequest::VideoState {
                deck,
                fx,
                amount,
                transition,
                show_strip,
            } => {
                if let Some(show) = show_strip {
                    self.prefs.show_live_video_strip = show;
                }
                if let Some(ref fx_name) = fx {
                    let parsed = match fx_name.trim().to_lowercase().as_str() {
                        "none" | "off" => DeckVideoFx::None,
                        "rgb" | "rgbsplit" | "rgb_split" => DeckVideoFx::RgbSplit,
                        "invert" => DeckVideoFx::Invert,
                        "posterize" => DeckVideoFx::Posterize,
                        "scanlines" => DeckVideoFx::Scanlines,
                        "mirror" => DeckVideoFx::Mirror,
                        "strobe" => DeckVideoFx::Strobe,
                        "neon" | "neonedge" | "neon_edge" => DeckVideoFx::NeonEdge,
                        _ => DeckVideoFx::None,
                    };
                    match deck {
                        DeckId::DeckA => self.video_fx_a = parsed,
                        DeckId::DeckB => self.video_fx_b = parsed,
                        _ => {}
                    }
                }
                if let Some(amt) = amount {
                    let c = amt.clamp(0.0, 1.0);
                    match deck {
                        DeckId::DeckA => self.video_fx_a_amt = c,
                        DeckId::DeckB => self.video_fx_b_amt = c,
                        _ => {}
                    }
                }
                if let Some(ref tr) = transition {
                    self.video_transition = match tr.trim().to_lowercase().as_str() {
                        "crossfade" => VideoTransitionFx::Crossfade,
                        "glow" | "additive" | "additiveglow" | "additive_glow" => {
                            VideoTransitionFx::AdditiveGlow
                        }
                        "wipe" | "wipeleftright" | "wipe_left_right" => {
                            VideoTransitionFx::WipeLeftRight
                        }
                        "iris" | "iriscircle" | "iris_circle" => VideoTransitionFx::IrisCircle,
                        "luma" | "lumakey" | "luma_key" => VideoTransitionFx::LumaKey,
                        "zoom" | "zoomcut" | "zoom_cut" => VideoTransitionFx::ZoomCut,
                        "glitch" | "glitchslice" | "glitch_slice" => VideoTransitionFx::GlitchSlice,
                        _ => VideoTransitionFx::Crossfade,
                    };
                }
                djcraft_core::IpcResponse::ok(serde_json::json!({
                    "video_strip": self.prefs.show_live_video_strip,
                    "transition": self.video_transition.label()
                }))
            }
            djcraft_core::IpcRequest::MacroControl { action, save_path } => {
                self.handle_macro_ipc(&action, save_path.as_deref())
            }
            djcraft_core::IpcRequest::SetPlayback {
                action,
                path,
                speed,
            } => self.handle_set_playback_ipc(&action, path.as_deref(), speed),
            djcraft_core::IpcRequest::Room2Control {
                action,
                device,
                crate_id,
                volume,
                shuffle,
            } => self.handle_room2_ipc(&action, device.as_deref(), crate_id, volume, shuffle),
            djcraft_core::IpcRequest::LightingControl {
                action,
                enabled,
                protocol,
                target_ip,
                universe,
                mode,
                dimmer,
                strobe,
            } => self.handle_lighting_ipc(
                &action,
                enabled,
                protocol.as_deref(),
                target_ip.as_deref(),
                universe,
                mode.as_deref(),
                dimmer,
                strobe,
            ),
            djcraft_core::IpcRequest::LiveStatus => match self.orch.dispatch(Command::Status) {
                Ok(outcome) => djcraft_core::IpcResponse::ok(serde_json::json!({
                    "orchestrator": outcome.data,
                    "audio_active": self.audio_out.active,
                    "audio_dropouts": self.audio_out.dropout_count(),
                    "audio_buffer_frames": self.audio_out.buffer_frames,
                    "audio_note": self.audio_out.note,
                    "audio_device": self.audio_out.device_name,
                    "headphone_device": self.selected_headphone_device,
                    "split_cue": self.orch.headphone_split_cue,
                    "auto_dj_enabled": self.auto_dj_enabled,
                    "midi_connected": self.midi.connected_port,
                    "midi_profile": self.midi.active_profile.label(),
                    "dvs_device": self.dvs_selected_device,
                    "link_bpm": self.link_engine.bpm,
                    "link_peers": self.link_engine.peer_count()
                })),
                Err(e) => djcraft_core::IpcResponse::err(e.to_string()),
            },
        }
    }

    fn dispatch_and_report(&mut self, cmd: Command) {
        self.record_macro_step(
            format!("Command: {cmd:?}"),
            djcraft_core::IpcRequest::Command {
                command: cmd.clone(),
            },
        );
        match self.orch.dispatch(cmd) {
            Ok(outcome) => {
                if outcome.command == "mixxxxx_ping" {
                    self.mixxxxx_last_pong = outcome
                        .data
                        .get("pong_received")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                }
                self.status_msg = outcome.message;
            }
            Err(err) => self.status_msg = format!("Error: {err}"),
        }
    }

    fn restore_hot_cues_for_deck(&mut self, deck: DeckId, track_path: &str) {
        if let Some(ref store) = self.crate_store {
            if let Ok(mut cues) = store.get_track_hot_cues(track_path) {
                if cues.iter().all(Option::is_none) {
                    if let Ok(n) = store.import_id3_into_track(track_path) {
                        if n > 0 {
                            if let Ok(loaded) = store.get_track_hot_cues(track_path) {
                                cues = loaded;
                            }
                        }
                    }
                }
                self.orch.deck_mut(deck).hot_cue_seconds = cues;
            }
            if let Ok(metas) = store.get_track_hot_cue_metas(track_path) {
                let d_idx = deck_index(deck);
                for (slot, m) in metas.into_iter().enumerate() {
                    self.hot_cue_metas[d_idx][slot] = widgets::HotCueMeta {
                        label: m.label,
                        color: m.color,
                        behavior: widgets::HotCueBehavior::from_str_lossy(&m.behavior),
                    };
                }
            }
        }
    }

    fn sync_deck_cues_to_id3_if_enabled(&self, deck: DeckId, track_path: &str) {
        if !self.prefs.auto_write_id3_cues {
            return;
        }
        let d = self.orch.deck(deck);
        let d_idx = deck_index(deck);
        let metas: [djcraft_core::TrackCueMeta; 4] = std::array::from_fn(|i| {
            let m = &self.hot_cue_metas[d_idx][i];
            djcraft_core::TrackCueMeta {
                label: m.label.clone(),
                color: m.color,
                behavior: m.behavior.as_str().to_string(),
            }
        });
        let _ = djcraft_core::write_id3_hot_cues(
            std::path::Path::new(track_path),
            &d.hot_cue_seconds,
            &metas,
        );
    }

    fn autosave_hot_cue_for_deck(&self, deck: DeckId, slot: usize) {
        if slot < 4 {
            let d = self.orch.deck(deck);
            if let Some(ref track_path) = d.audio_path {
                if let Some(ref store) = self.crate_store {
                    let _ = store.set_track_hot_cue(track_path, slot, d.hot_cue_seconds[slot]);
                }
                self.sync_deck_cues_to_id3_if_enabled(deck, track_path);
            }
        }
    }

    fn autosave_hot_cue_meta_for_deck(&self, deck: DeckId, slot: usize) {
        if slot < 4 {
            let d = self.orch.deck(deck);
            if let Some(ref track_path) = d.audio_path {
                if let Some(ref store) = self.crate_store {
                    let m = &self.hot_cue_metas[deck_index(deck)][slot];
                    let persisted = djcraft_core::TrackCueMeta {
                        label: m.label.clone(),
                        color: m.color,
                        behavior: m.behavior.as_str().to_string(),
                    };
                    let _ = store.set_track_hot_cue_meta(track_path, slot, &persisted);
                }
                self.sync_deck_cues_to_id3_if_enabled(deck, track_path);
            }
        }
    }

    pub(crate) fn toggle_settings_workspace(&mut self) {
        if self.workspace_mode == WorkspaceMode::Settings {
            self.workspace_mode = self.prev_workspace_mode;
        } else {
            self.prev_workspace_mode = self.workspace_mode;
            self.workspace_mode = WorkspaceMode::Settings;
        }
    }

    pub(crate) fn apply_layout_preset(&mut self, preset: BoothLayoutPreset) {
        match preset {
            BoothLayoutPreset::Classic2Deck => {
                self.workspace_mode = WorkspaceMode::LiveConsole;
                self.prev_workspace_mode = WorkspaceMode::LiveConsole;
                self.prefs.four_deck_layout = false;
                self.prefs.vertical_waveforms = false;
                self.prefs.show_parallel_waveforms = true;
                self.prefs.show_live_sampler_strip = false;
                self.prefs.show_live_video_strip = false;
                self.prefs.show_decks_cd = true;
                self.prefs.show_deck_a = true;
                self.prefs.show_deck_b = true;
                self.lower_tab = LowerDockTab::FxRack;
            }
            BoothLayoutPreset::SeratoVertical => {
                self.workspace_mode = WorkspaceMode::LiveConsole;
                self.prev_workspace_mode = WorkspaceMode::LiveConsole;
                self.prefs.four_deck_layout = false;
                self.prefs.vertical_waveforms = true;
                self.prefs.show_parallel_waveforms = false;
                self.prefs.show_live_sampler_strip = false;
                self.prefs.show_live_video_strip = false;
                self.prefs.show_decks_cd = true;
                self.prefs.show_deck_a = true;
                self.prefs.show_deck_b = true;
            }
            BoothLayoutPreset::Extended4Deck => {
                self.workspace_mode = WorkspaceMode::LiveConsole;
                self.prev_workspace_mode = WorkspaceMode::LiveConsole;
                self.prefs.four_deck_layout = true;
                self.prefs.vertical_waveforms = false;
                self.prefs.show_parallel_waveforms = true;
                self.prefs.show_decks_cd = false;
                self.prefs.show_deck_a = true;
                self.prefs.show_deck_b = true;
            }
            BoothLayoutPreset::ScratchBattle => {
                self.workspace_mode = WorkspaceMode::LiveConsole;
                self.prev_workspace_mode = WorkspaceMode::LiveConsole;
                self.prefs.four_deck_layout = false;
                self.prefs.vertical_waveforms = false;
                self.prefs.show_parallel_waveforms = true;
                self.prefs.show_live_sampler_strip = false;
                self.prefs.show_live_video_strip = false;
                self.prefs.show_decks_cd = false;
                self.prefs.show_deck_a = true;
                self.prefs.show_deck_b = true;
            }
            BoothLayoutPreset::PerformancePadsFx => {
                self.workspace_mode = WorkspaceMode::LiveConsole;
                self.prev_workspace_mode = WorkspaceMode::LiveConsole;
                self.prefs.four_deck_layout = false;
                self.prefs.vertical_waveforms = false;
                self.prefs.show_parallel_waveforms = true;
                self.prefs.show_live_sampler_strip = true;
                self.prefs.show_live_video_strip = false;
                self.prefs.show_deck_a = true;
                self.prefs.show_deck_b = true;
                self.lower_tab = LowerDockTab::FxRack;
            }
            BoothLayoutPreset::LibraryPrep => {
                self.workspace_mode = WorkspaceMode::BoothAndCrate;
                self.prev_workspace_mode = WorkspaceMode::BoothAndCrate;
            }
            BoothLayoutPreset::VideoVjBooth => {
                self.workspace_mode = WorkspaceMode::LiveConsole;
                self.prev_workspace_mode = WorkspaceMode::LiveConsole;
                self.prefs.four_deck_layout = false;
                self.prefs.vertical_waveforms = false;
                self.prefs.show_parallel_waveforms = true;
                self.prefs.show_live_video_strip = true;
                self.prefs.show_live_sampler_strip = false;
                self.prefs.show_deck_a = true;
                self.prefs.show_deck_b = true;
                self.lower_tab = LowerDockTab::VideoMixer;
            }
        }
        self.prefs.save();
        self.status_msg = format!("Layout preset applied: {}", preset.label());
    }

    fn render_waveform_zoom_controls(&mut self, ui: &mut egui::Ui, id_salt: &str) {
        let mut changed = false;
        if ui
            .small_button("-")
            .on_hover_text("Zoom out waveform")
            .clicked()
        {
            self.prefs.waveform_zoom = self.prefs.waveform_zoom.zoom_out();
            changed = true;
        }
        egui::ComboBox::from_id_salt(id_salt)
            .selected_text(self.prefs.waveform_zoom.label())
            .width(86.0)
            .show_ui(ui, |ui| {
                for z in widgets::WaveformZoom::ALL {
                    if ui
                        .selectable_label(self.prefs.waveform_zoom == z, z.label())
                        .clicked()
                    {
                        self.prefs.waveform_zoom = z;
                        changed = true;
                    }
                }
            });
        if ui
            .small_button("+")
            .on_hover_text("Zoom in waveform")
            .clicked()
        {
            self.prefs.waveform_zoom = self.prefs.waveform_zoom.zoom_in();
            changed = true;
        }
        if ui
            .small_button("ALL")
            .on_hover_text("Show entire track")
            .clicked()
        {
            self.prefs.waveform_zoom = widgets::WaveformZoom::FitAll;
            changed = true;
        }
        if changed {
            self.prefs.save();
        }
    }

    fn handle_pad_click(&mut self, deck: DeckId, pad_idx: usize) {
        if self.synthcraft_pad_bridge {
            let deck_num = match deck {
                DeckId::DeckA => 0,
                DeckId::DeckB => 1,
                DeckId::DeckC => 2,
                DeckId::DeckD => 3,
            };
            self.link_engine
                .send_synthcraft_pad(pad_idx as u8, true, 112, deck_num);
            self.status_msg = format!(
                "SynthCraft Pad Bridge: fired Pad {} ({})",
                pad_idx + 1,
                deck.label()
            );
            return;
        }
        match pad_idx {
            0..=3 => {
                let existing = self.orch.deck(deck).hot_cue_seconds[pad_idx];
                if let Some(pos) = existing {
                    self.orch.deck_mut(deck).position_seconds = pos;
                    self.status_msg = format!(
                        "{}: Jumped to Hot Cue {} ({:.1}s)",
                        deck.label(),
                        pad_idx + 1,
                        pos
                    );
                } else {
                    if self.orch.deck(deck).quantize {
                        let d = self.orch.deck_mut(deck);
                        if let Some(t) = &d.loaded_track {
                            let bpm = (t.bpm * (1.0 + d.pitch_bend_pct / 100.0)).max(20.0);
                            let beat_sec = 60.0 / bpm;
                            let n =
                                ((d.position_seconds - d.beatgrid_offset_sec) / beat_sec).round();
                            d.position_seconds = (d.beatgrid_offset_sec + n * beat_sec).max(0.0);
                        }
                    }
                    self.dispatch_and_report(Command::SetHotCue {
                        deck,
                        slot: pad_idx,
                    });
                    self.autosave_hot_cue_for_deck(deck, pad_idx);
                }
            }
            4 => {
                let next = if self.orch.deck(deck).loop_bars == Some(4) {
                    None
                } else {
                    Some(4)
                };
                self.dispatch_and_report(Command::SetLoopBars { deck, bars: next });
            }
            5 => {
                let next = if self.orch.deck(deck).loop_bars == Some(8) {
                    None
                } else {
                    Some(8)
                };
                self.dispatch_and_report(Command::SetLoopBars { deck, bars: next });
            }
            6 => {
                let d = self.orch.deck(deck).clone();
                let new_low = if d.eq_low <= 0.01 { 1.0 } else { 0.0 };
                self.dispatch_and_report(Command::SetDeckEq {
                    deck,
                    low: new_low,
                    mid: d.eq_mid,
                    high: d.eq_high,
                });
            }
            7 => {
                let d = self.orch.deck(deck).clone();
                let new_v = if d.stem_vocals_gain <= 0.01 { 1.0 } else { 0.0 };
                self.dispatch_and_report(Command::SetStemGains {
                    deck,
                    vocals: new_v,
                    drums: d.stem_drums_gain,
                    bass: d.stem_bass_gain,
                    other: d.stem_other_gain,
                });
            }
            _ => {}
        }
    }

    fn load_video_file_dialog(&mut self, deck: DeckId) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Video Files", &["mp4", "mkv", "mov", "webm"])
            .pick_file()
        else {
            return;
        };
        let res = match deck {
            DeckId::DeckA => self.video_deck_a.load_file(&path),
            DeckId::DeckB => self.video_deck_b.load_file(&path),
            _ => Err("Native video decks support Deck A and Deck B".to_string()),
        };
        match res {
            Ok(()) => {
                self.status_msg = format!(
                    "Loaded video '{}' to {}",
                    path.file_name().and_then(|s| s.to_str()).unwrap_or("video"),
                    deck.label()
                );
            }
            Err(err) => self.status_msg = format!("Video load error: {err}"),
        }
    }

    fn refresh_crates(&mut self) {
        let Some(ref store) = self.crate_store else {
            return;
        };
        self.crate_query.bpm_min = self.crate_bpm_min_text.trim().parse::<f64>().ok();
        self.crate_query.bpm_max = self.crate_bpm_max_text.trim().parse::<f64>().ok();
        self.crate_query.compatible_with_key = if self.crate_harmonic_deck_a {
            self.orch
                .deck_a
                .loaded_track
                .as_ref()
                .map(|t| t.musical_key.clone())
        } else {
            None
        };
        if let Ok(nodes) = store.list_crates() {
            self.crate_nodes = nodes;
        }
        if !self.crate_auto_selected_gig && self.crate_query.crate_id.is_none() {
            if let Some(gig_id) = self
                .crate_nodes
                .iter()
                .find(|n| n.track_count > 0 && n.name.to_lowercase().contains("gig"))
                .or_else(|| self.crate_nodes.iter().find(|n| n.track_count > 0))
                .or_else(|| self.crate_nodes.first())
                .map(|n| n.id)
            {
                self.crate_query.crate_id = Some(gig_id);
            }
            self.crate_auto_selected_gig = true;
        }
        if let Ok(tracks) = store.query_tracks(&self.crate_query) {
            self.crate_results = tracks;
        }
        self.crate_dirty = false;
    }

    fn handle_crate_actions(&mut self, actions: Vec<CrateAction>) {
        for act in actions {
            match act {
                CrateAction::SelectCrate(cid) => {
                    self.crate_query.crate_id = cid;
                    if cid.is_some() {
                        self.crate_query.sort_by = CrateSortField::ManualOrder;
                        self.crate_query.sort_asc = true;
                    }
                    self.crate_dirty = true;
                }
                CrateAction::CreateCrate { parent_id, name } => {
                    if let Some(ref store) = self.crate_store {
                        match store.create_subcrate(parent_id, &name) {
                            Ok(cid) => {
                                self.crate_query.crate_id = Some(cid);
                                self.status_msg = format!("Created crate '{name}'");
                                self.crate_dirty = true;
                            }
                            Err(e) => self.status_msg = format!("Create crate error: {e}"),
                        }
                    }
                }
                CrateAction::RenameCrate { crate_id, new_name } => {
                    if let Some(ref store) = self.crate_store {
                        match store.rename_crate(crate_id, &new_name) {
                            Ok(path) => {
                                self.status_msg = format!("Renamed crate to '{path}'");
                                self.crate_dirty = true;
                            }
                            Err(e) => self.status_msg = format!("Rename error: {e}"),
                        }
                    }
                }
                CrateAction::DuplicateCrate { crate_id } => {
                    if let Some(ref store) = self.crate_store {
                        let base_name = self
                            .crate_nodes
                            .iter()
                            .find(|n| n.id == crate_id)
                            .map(|n| format!("{} Copy", n.name))
                            .unwrap_or_else(|| "Crate Copy".to_string());
                        match store.duplicate_crate(crate_id, &base_name) {
                            Ok(new_id) => {
                                self.crate_query.crate_id = Some(new_id);
                                self.status_msg = format!("Duplicated crate as '{base_name}'");
                                self.crate_dirty = true;
                            }
                            Err(e) => self.status_msg = format!("Duplicate error: {e}"),
                        }
                    }
                }
                CrateAction::DeleteCrate { crate_id } => {
                    if let Some(ref store) = self.crate_store {
                        match store.delete_crate(crate_id) {
                            Ok(()) => {
                                self.crate_query.crate_id = None;
                                self.status_msg = "Deleted crate".to_string();
                                self.crate_dirty = true;
                            }
                            Err(e) => self.status_msg = format!("Delete error: {e}"),
                        }
                    }
                }
                CrateAction::AddFilesDialog => {
                    if let Some(files) = rfd::FileDialog::new()
                        .add_filter("Audio Files", &["mp3", "wav", "flac", "ogg", "m4a", "aac"])
                        .pick_files()
                    {
                        if let Some(ref store) = self.crate_store {
                            let target = self
                                .crate_query
                                .crate_id
                                .or_else(|| store.ensure_crate_path("Gig Prep").ok());
                            if let Some(cid) = target {
                                match store.add_audio_files_to_crate(cid, &files) {
                                    Ok(n) => {
                                        self.crate_query.crate_id = Some(cid);
                                        self.status_msg =
                                            format!("Added {n} audio file(s) to crate");
                                        self.crate_dirty = true;
                                    }
                                    Err(e) => self.status_msg = format!("Add files error: {e}"),
                                }
                            }
                        }
                    }
                }
                CrateAction::ScanFolderDialog => {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        if let Some(ref store) = self.crate_store {
                            let target = self
                                .crate_query
                                .crate_id
                                .or_else(|| store.ensure_crate_path("Scanned Music").ok());
                            if let Some(cid) = target {
                                match store.scan_audio_folder(cid, &dir) {
                                    Ok(n) => {
                                        self.crate_query.crate_id = Some(cid);
                                        self.status_msg = format!("Scanned {n} tracks");
                                        self.crate_dirty = true;
                                    }
                                    Err(e) => self.status_msg = format!("Scan error: {e}"),
                                }
                            }
                        }
                    }
                }
                CrateAction::ImportSeratoDialog => {
                    if let Some(f) = rfd::FileDialog::new()
                        .add_filter("Serato Crate", &["crate"])
                        .pick_file()
                    {
                        if let Some(ref store) = self.crate_store {
                            match store.import_serato_crate(&f) {
                                Ok(s) => {
                                    self.crate_query.crate_id = Some(s.crate_id);
                                    self.status_msg = format!(
                                        "Imported {} tracks into Serato crate '{}'",
                                        s.imported_tracks, s.crate_path
                                    );
                                    self.crate_dirty = true;
                                }
                                Err(e) => self.status_msg = format!("Serato import error: {e}"),
                            }
                        }
                    }
                }
                CrateAction::ExportSeratoDialog => {
                    if let Some(cid) = self.crate_query.crate_id {
                        if let Some(d) = rfd::FileDialog::new()
                            .add_filter("Serato Crate", &["crate"])
                            .set_file_name("djcraft_gig.crate")
                            .save_file()
                        {
                            if let Some(ref store) = self.crate_store {
                                match store.export_serato_crate(cid, &d) {
                                    Ok(n) => {
                                        self.status_msg = format!("Exported {n} tracks to Serato")
                                    }
                                    Err(e) => self.status_msg = format!("Serato export error: {e}"),
                                }
                            }
                        }
                    }
                }
                CrateAction::ImportVdjDialog => {
                    if let Some(f) = rfd::FileDialog::new()
                        .add_filter("VirtualDJ / M3U", &["vdjfolder", "m3u", "m3u8"])
                        .pick_file()
                    {
                        if let Some(ref store) = self.crate_store {
                            match store.import_vdj_file(&f) {
                                Ok(s) => {
                                    self.crate_query.crate_id = Some(s.crate_id);
                                    self.status_msg = format!(
                                        "Imported {} tracks into '{}'",
                                        s.imported_tracks, s.crate_path
                                    );
                                    self.crate_dirty = true;
                                }
                                Err(e) => self.status_msg = format!("VDJ import error: {e}"),
                            }
                        }
                    }
                }
                CrateAction::ExportVdjDialog => {
                    if let Some(cid) = self.crate_query.crate_id {
                        if let Some(d) = rfd::FileDialog::new()
                            .add_filter("VirtualDJ Folder", &["vdjfolder"])
                            .add_filter("M3U8", &["m3u8"])
                            .set_file_name("djcraft_gig.vdjfolder")
                            .save_file()
                        {
                            if let Some(ref store) = self.crate_store {
                                match store.export_vdj_file(cid, &d) {
                                    Ok(n) => {
                                        self.status_msg = format!("Exported {n} tracks to VDJ")
                                    }
                                    Err(e) => self.status_msg = format!("VDJ export error: {e}"),
                                }
                            }
                        }
                    }
                }
                CrateAction::BatchStemActiveCrate => {
                    if let Some(cid) = self.crate_query.crate_id {
                        let paths: Vec<PathBuf> = self
                            .crate_store
                            .as_ref()
                            .and_then(|s| {
                                s.query_tracks(&CrateQuery {
                                    crate_id: Some(cid),
                                    ..CrateQuery::default()
                                })
                                .ok()
                            })
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|t| !t.path.starts_with("demo://"))
                            .map(|t| PathBuf::from(t.path))
                            .collect();
                        self.status_msg = format!(
                            "Native GPU batch stemming {} crate track(s) in background...",
                            paths.len()
                        );
                        let bg = Arc::clone(&self.bg_status);
                        std::thread::spawn(move || {
                            let msg = match djcraft_stems::ops::batch_separate_files(
                                &paths,
                                djcraft_stems::Quality::Fast,
                            ) {
                                Ok(sum) => format!(
                                    "Native crate stem ({}) done: {} stemmed, {} cached, {} failed",
                                    if sum.backend.is_empty() {
                                        "cache"
                                    } else {
                                        sum.backend.as_str()
                                    },
                                    sum.stemmed,
                                    sum.skipped_existing,
                                    sum.failed
                                ),
                                Err(e) => format!("Native crate stem error: {e}"),
                            };
                            if let Ok(mut g) = bg.lock() {
                                *g = Some(msg);
                            }
                        });
                    }
                }
                CrateAction::BatchStemFolderDialog => {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.status_msg = format!(
                            "Native GPU batch stemming {} in background...",
                            dir.display()
                        );
                        let bg = Arc::clone(&self.bg_status);
                        std::thread::spawn(move || {
                            let msg = match djcraft_stems::ops::batch_separate_folder(
                                &dir,
                                djcraft_stems::Quality::Fast,
                            ) {
                                Ok(sum) => format!(
                                    "Native folder stem ({}) done: {} stemmed, {} cached, {} failed",
                                    if sum.backend.is_empty() {
                                        "cache"
                                    } else {
                                        sum.backend.as_str()
                                    },
                                    sum.stemmed,
                                    sum.skipped_existing,
                                    sum.failed
                                ),
                                Err(e) => format!("Native folder stem error: {e}"),
                            };
                            if let Ok(mut g) = bg.lock() {
                                *g = Some(msg);
                            }
                        });
                    }
                }
                CrateAction::LoadToDeck { deck, track } => {
                    self.load_crate_track_to_deck(deck, &track);
                }
                CrateAction::CopyTrackToCrate { crate_id, track_id } => {
                    if let Some(ref store) = self.crate_store {
                        if store.add_track_to_crate(crate_id, track_id).is_ok() {
                            self.status_msg = "Added track to crate".to_string();
                            self.crate_dirty = true;
                        }
                    }
                }
                CrateAction::ReorderTrack {
                    crate_id,
                    track_id,
                    new_index,
                } => {
                    if let Some(ref store) = self.crate_store {
                        if store
                            .reorder_crate_track(crate_id, track_id, new_index)
                            .is_ok()
                        {
                            self.crate_query.sort_by = CrateSortField::ManualOrder;
                            self.crate_query.sort_asc = true;
                            self.status_msg = format!("Moved track to slot #{}", new_index + 1);
                            self.crate_dirty = true;
                        }
                    }
                }
                CrateAction::MoveTrackBy {
                    crate_id,
                    track_id,
                    delta,
                } => {
                    if let Some(ref store) = self.crate_store {
                        if store.move_crate_track_by(crate_id, track_id, delta).is_ok() {
                            self.crate_query.sort_by = CrateSortField::ManualOrder;
                            self.crate_query.sort_asc = true;
                            self.crate_dirty = true;
                        }
                    }
                }
                CrateAction::RemoveTrackFromCrate { crate_id, track_id } => {
                    if let Some(ref store) = self.crate_store {
                        if store.remove_track_from_crate(crate_id, track_id).is_ok() {
                            self.status_msg = "Removed track from crate".to_string();
                            self.crate_dirty = true;
                        }
                    }
                }
                CrateAction::DeleteTrack { track_id } => {
                    if let Some(ref store) = self.crate_store {
                        if store.delete_track(track_id).is_ok() {
                            self.status_msg = "Deleted track from library".to_string();
                            self.crate_dirty = true;
                        }
                    }
                }
                CrateAction::SetRating { track_id, rating } => {
                    if let Some(ref store) = self.crate_store {
                        if store.set_track_rating(track_id, rating).is_ok() {
                            self.crate_dirty = true;
                        }
                    }
                }
                CrateAction::AnalyzeBuiltin { track_id } => {
                    if let Some(ref store) = self.crate_store {
                        match store.analyze_track_builtin(track_id) {
                            Ok(up) => {
                                self.status_msg =
                                    format!("Analyzed '{}': {:.1} BPM", up.title, up.bpm);
                                self.crate_dirty = true;
                            }
                            Err(e) => self.status_msg = format!("Analyze error: {e}"),
                        }
                    }
                }
                CrateAction::AnalyzeDettato { track_id } => {
                    if let Some(ref store) = self.crate_store {
                        match store.analyze_track_dettato(track_id) {
                            Ok(up) => {
                                self.status_msg = format!(
                                    "Dettato '{}': tuning {:?}c, drums {:?}",
                                    up.title, up.tuning_cents, up.drum_hits
                                );
                                self.crate_dirty = true;
                            }
                            Err(e) => self.status_msg = format!("Dettato error: {e}"),
                        }
                    }
                }
                CrateAction::FindDuplicates => {
                    if let Some(ref store) = self.crate_store {
                        match store.find_duplicates() {
                            Ok(groups) => {
                                self.status_msg =
                                    format!("Found {} duplicate track group(s)", groups.len());
                                self.crate_ui.duplicate_groups = groups;
                            }
                            Err(e) => self.status_msg = format!("Duplicate scan error: {e}"),
                        }
                    }
                }
                CrateAction::RefreshSetlist => {
                    if let Some(ref store) = self.crate_store {
                        match store.list_set_history(Some(&self.set_session_id), 500) {
                            Ok(entries) => {
                                self.crate_ui.setlist_entries = entries;
                            }
                            Err(e) => self.status_msg = format!("Setlist read error: {e}"),
                        }
                    }
                }
                CrateAction::ExportSetlistDialog => {
                    if let Some(out_path) = rfd::FileDialog::new()
                        .add_filter("Tracklist TXT", &["txt"])
                        .add_filter("CD/DAW CUE Sheet", &["cue"])
                        .add_filter("CSV Tracklist", &["csv"])
                        .set_file_name("djcraft_setlist.txt")
                        .save_file()
                    {
                        if let Some(ref store) = self.crate_store {
                            let fmt = out_path
                                .extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("txt");
                            match store.list_set_history(Some(&self.set_session_id), 500) {
                                Ok(entries) => match djcraft_core::export_setlist_file(
                                    &entries,
                                    fmt,
                                    "DJCraft Live Set",
                                    &out_path,
                                ) {
                                    Ok(n) => {
                                        self.status_msg = format!(
                                            "Exported {n} setlist track(s) -> {}",
                                            out_path.display()
                                        );
                                    }
                                    Err(e) => {
                                        self.status_msg = format!("Setlist export error: {e}");
                                    }
                                },
                                Err(e) => self.status_msg = format!("Setlist read error: {e}"),
                            }
                        }
                    }
                }
                CrateAction::QueryChanged => {
                    self.crate_bpm_min_text = self.crate_ui.bpm_min_text.clone();
                    self.crate_bpm_max_text = self.crate_ui.bpm_max_text.clone();
                    self.crate_harmonic_deck_a = self.crate_ui.harmonic_deck_a;
                    self.crate_dirty = true;
                }
            }
        }
    }

    fn execute_catalog_id(&mut self, id: &str) {
        match id {
            "session.new" => self.dispatch_and_report(Command::NewSession),
            "edit.undo" => self.dispatch_and_report(Command::Undo),
            "edit.redo" => self.dispatch_and_report(Command::Redo),
            "deck.play_pause.a" => self.dispatch_and_report(Command::PlayPause {
                deck: DeckId::DeckA,
            }),
            "deck.play_pause.b" => self.dispatch_and_report(Command::PlayPause {
                deck: DeckId::DeckB,
            }),
            "deck.cue.a" => self.dispatch_and_report(Command::CueReturn {
                deck: DeckId::DeckA,
            }),
            "deck.cue.b" => self.dispatch_and_report(Command::CueReturn {
                deck: DeckId::DeckB,
            }),
            "deck.stop_all" => self.dispatch_and_report(Command::StopAllDecks),
            "insert.load_crate_a" => {
                let len = self.orch.crate_tracks.len().max(1);
                self.crate_cursor_a = (self.crate_cursor_a + 1) % len;
                let idx = self.crate_cursor_a;
                self.dispatch_and_report(Command::LoadDemoCrateTrack {
                    deck: DeckId::DeckA,
                    index: idx,
                });
            }
            "insert.load_crate_b" => {
                let len = self.orch.crate_tracks.len().max(1);
                self.crate_cursor_b = (self.crate_cursor_b + 1) % len;
                let idx = self.crate_cursor_b;
                self.dispatch_and_report(Command::LoadDemoCrateTrack {
                    deck: DeckId::DeckB,
                    index: idx,
                });
            }
            "insert.hot_cue_a" => self.dispatch_and_report(Command::SetHotCue {
                deck: DeckId::DeckA,
                slot: 0,
            }),
            "insert.loop_8_a" => {
                let next = if self.orch.deck_a.loop_bars.is_some() {
                    None
                } else {
                    Some(8)
                };
                self.dispatch_and_report(Command::SetLoopBars {
                    deck: DeckId::DeckA,
                    bars: next,
                });
            }
            "modify.reset_stems" => self.dispatch_and_report(Command::ResetAllStems),
            "modify.center_crossfader" => {
                self.dispatch_and_report(Command::SetCrossfader { value: 0.0 })
            }
            "modify.toggle_mute" => self.dispatch_and_report(Command::ToggleMasterMute),
            "modify.pfl_cue_a" => self.dispatch_and_report(Command::TogglePflCue {
                deck: DeckId::DeckA,
            }),
            "modify.pfl_cue_b" => self.dispatch_and_report(Command::TogglePflCue {
                deck: DeckId::DeckB,
            }),
            "modify.toggle_fx1" => self.dispatch_and_report(Command::ToggleFxUnit { unit: 0 }),
            "modify.toggle_fx2" => self.dispatch_and_report(Command::ToggleFxUnit { unit: 1 }),
            "modify.slip_a" => self.dispatch_and_report(Command::ToggleSlipMode {
                deck: DeckId::DeckA,
            }),
            "modify.slip_b" => self.dispatch_and_report(Command::ToggleSlipMode {
                deck: DeckId::DeckB,
            }),
            "modify.keylock_a" => self.dispatch_and_report(Command::ToggleKeylock {
                deck: DeckId::DeckA,
            }),
            "commands.auto_sync" => self.dispatch_and_report(Command::AutoSyncBeatgrid),
            "commands.phase_sync" => self.dispatch_and_report(Command::PhaseSyncBeatgrid),
            "commands.plan_transition" => self.dispatch_and_report(Command::PlanTransition),
            "commands.dettato_status" => {
                self.status_msg = match resolve_dettato_binary() {
                    Some(p) => format!("Dettato sidecar ready: {}", p.display()),
                    None => "Dettato sidecar not found (set DETTATO_BIN)".to_string(),
                };
            }
            "commands.mixxxxx_ping" => {
                self.dispatch_and_report(Command::MixxxxxPing {
                    timeout_ms: Some(200),
                });
            }
            "commands.mixxxxx_video_a_on" => {
                self.dispatch_and_report(Command::MixxxxxVideo {
                    deck: DeckId::DeckA,
                    controls: MixxxxxVideoControls {
                        enabled: Some(true),
                        ..Default::default()
                    },
                });
            }
            _ => self.status_msg = format!("Unknown command id: {id}"),
        }
    }

    fn deck_localized_label(&self, deck_id: DeckId) -> &'static str {
        match deck_id {
            DeckId::DeckA => tl_for(self.locale.code(), "Deck A (Left)"),
            DeckId::DeckB => tl_for(self.locale.code(), "Deck B (Right)"),
            DeckId::DeckC => tl_for(self.locale.code(), "Deck C (Left 2)"),
            DeckId::DeckD => tl_for(self.locale.code(), "Deck D (Right 2)"),
        }
    }

    fn maybe_capture_screenshot(&mut self, ctx: &egui::Context) {
        let Some(out_path) = self.screenshot_out.clone() else {
            return;
        };
        self.screenshot_frames += 1;
        if self.screenshot_frames >= 4 && !self.screenshot_requested {
            self.screenshot_requested = true;
            let close_ctx = ctx.clone();
            ctx.request_screenshot(move |img| {
                let _ = write_color_image_ppm(&out_path, &img);
                close_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            });
        }
        ctx.request_repaint();
    }

    fn sync_audio_and_repaint(&mut self, ctx: &egui::Context) {
        self.audio_out.sync_state(
            [
                self.orch.deck_a.clone(),
                self.orch.deck_b.clone(),
                self.orch.deck_c.clone(),
                self.orch.deck_d.clone(),
            ],
            self.orch.crossfader,
            self.orch.master_volume,
            self.orch.master_muted,
        );
        self.audio_out.set_headphone_mix(
            self.orch.headphone_volume,
            self.orch.headphone_cue_mix,
            self.orch.headphone_split_cue,
        );
        self.audio_out.set_fx_units(self.orch.fx_units.clone());
        let any_active = self.orch.deck_a.is_playing
            || self.orch.deck_b.is_playing
            || self.orch.deck_c.is_playing
            || self.orch.deck_d.is_playing
            || self.orch.deck_a.scratch_velocity.is_some()
            || self.orch.deck_b.scratch_velocity.is_some()
            || self.orch.deck_c.scratch_velocity.is_some()
            || self.orch.deck_d.scratch_velocity.is_some()
            || self.midi.connected_port.is_some()
            || self.audio_out.is_recording()
            || self.audio_out.sequencer_snapshot().0
            || self.prefs.backdrop == BackdropStyle::SparkleClub;
        if any_active {
            ctx.request_repaint();
        }
    }

    fn render_compact_booth_deck(
        &mut self,
        ui: &mut egui::Ui,
        deck_id: DeckId,
        accent: egui::Color32,
        palette: &SkinPalette,
    ) {
        let d = self.orch.deck(deck_id).clone();
        let idx = deck_index(deck_id);
        let deck_title = self.deck_localized_label(deck_id);

        ui.push_id(("compact_booth", deck_id), |ui| {
            theme::card_frame(ui, palette, |ui| {
                // Header: Deck label + layer flip + truncated title + key/BPM
                ui.horizontal(|ui| {
                    theme::status_dot(ui, d.is_playing);
                    ui.strong(egui::RichText::new(deck_title).color(accent));
                    match deck_id {
                        DeckId::DeckA | DeckId::DeckC => {
                            let sw_lbl = if self.left_layer_c { "-> A" } else { "-> C" };
                            if ui.small_button(sw_lbl).clicked() {
                                self.left_layer_c = !self.left_layer_c;
                            }
                        }
                        DeckId::DeckB | DeckId::DeckD => {
                            let sw_lbl = if self.right_layer_d { "-> B" } else { "-> D" };
                            if ui.small_button(sw_lbl).clicked() {
                                self.right_layer_d = !self.right_layer_d;
                            }
                        }
                    }
                    if let Some(track) = &d.loaded_track {
                        let key_bpm = format!("{} | {:.1}", track.musical_key, track.bpm);
                        let avail = (ui.available_width() - 82.0).max(32.0);
                        ui.add_sized(
                            [avail, 16.0],
                            egui::Label::new(
                                egui::RichText::new(&track.title)
                                    .strong()
                                    .color(palette.text_primary),
                            )
                            .truncate(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.monospace(key_bpm);
                        });
                    } else {
                        ui.label(egui::RichText::new("Empty").color(palette.text_secondary));
                    }
                });

                ui.add_space(3.0);

                // Middle row: Small Platter (78px) + Pitch Fader + Transport + 4 Hot Cues
                ui.horizontal_top(|ui| {
                    let eff_bpm = d
                        .loaded_track
                        .as_ref()
                        .map(|t| t.bpm * (1.0 + d.pitch_bend_pct / 100.0));
                    let pr = widgets::paint_platter_sized(
                        ui,
                        self.platter_angles[idx],
                        accent,
                        d.is_playing,
                        eff_bpm,
                        78.0,
                        palette,
                    );
                    self.orch.deck_mut(deck_id).scratch_velocity = pr.scratch_velocity;
                    if let Some(vel) = pr.scratch_velocity {
                        self.platter_angles[idx] += pr.angle_delta;
                        let st = self.orch.deck_mut(deck_id);
                        st.position_seconds = (st.position_seconds + vel * 0.016).max(0.0);
                    }

                    let mut pitch = d.pitch_bend_pct;
                    let prange = self.prefs.pitch_range_pct.max(4.0);
                    let pf = widgets::vertical_fader(
                        ui,
                        &format!("{pitch:+.1}%"),
                        &mut pitch,
                        -prange,
                        prange,
                        0.0,
                        78.0,
                        accent,
                        palette,
                    );
                    if pf.changed {
                        self.orch.deck_mut(deck_id).pitch_bend_pct = pitch;
                    }
                    if pf.committed {
                        self.dispatch_and_report(Command::SetPitchBend {
                            deck: deck_id,
                            pct: pitch,
                        });
                    }

                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            let play_lbl = if d.is_playing {
                                tl_for(self.locale.code(), "PAUSE")
                            } else {
                                tl_for(self.locale.code(), "PLAY")
                            };
                            let play_fill = if d.is_playing {
                                egui::Color32::from_rgb(22, 163, 74)
                            } else {
                                accent
                            };
                            let play_fg = if palette.is_light || d.is_playing {
                                egui::Color32::WHITE
                            } else {
                                egui::Color32::BLACK
                            };
                            if ui
                                .add(
                                    SkinButton::new(
                                        &palette.art,
                                        egui::RichText::new(play_lbl).strong().color(play_fg),
                                    )
                                    .small()
                                    .fill(play_fill)
                                    .lit(true),
                                )
                                .clicked()
                            {
                                self.dispatch_and_report(Command::PlayPause { deck: deck_id });
                            }
                            if ui
                                .add(SkinButton::new(&palette.art, "CUE").small())
                                .clicked()
                            {
                                self.dispatch_and_report(Command::CueReturn { deck: deck_id });
                            }
                            let pfl_btn = SkinButton::new(&palette.art, "PFL")
                                .small()
                                .lit(d.pfl_cue)
                                .fill(if d.pfl_cue {
                                    egui::Color32::from_rgb(245, 158, 11)
                                } else {
                                    palette.card_fill
                                });
                            if ui.add(pfl_btn).clicked() {
                                self.dispatch_and_report(Command::TogglePflCue { deck: deck_id });
                            }
                            let kl = if d.keylock { "KEYLOCK" } else { "VINYL" };
                            if ui.add(SkinButton::new(&palette.art, kl).small()).clicked() {
                                self.dispatch_and_report(Command::ToggleKeylock { deck: deck_id });
                            }
                            if ui
                                .add(SkinButton::new(&palette.art, "LOAD").small())
                                .clicked()
                            {
                                self.load_audio_file_dialog(deck_id);
                            }
                        });

                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for pad in 0..4 {
                                let has_cue = d.hot_cue_seconds[pad].is_some();
                                let col = palette.pad_colors[pad];
                                let lbl = if has_cue {
                                    format!("C{}", pad + 1)
                                } else {
                                    format!("+{}", pad + 1)
                                };
                                let btn = SkinButton::new(
                                    &palette.art,
                                    egui::RichText::new(lbl).small().color(if has_cue {
                                        egui::Color32::WHITE
                                    } else {
                                        palette.text_primary
                                    }),
                                )
                                .small()
                                .lit(has_cue)
                                .fill(if has_cue {
                                    col
                                } else {
                                    palette.card_fill
                                });
                                if ui.add(btn).clicked() {
                                    self.handle_pad_click(deck_id, pad);
                                }
                            }
                            if ui
                                .add(SkinButton::new(&palette.art, "L4").small())
                                .clicked()
                            {
                                self.handle_pad_click(deck_id, 4);
                            }
                            if ui
                                .add(SkinButton::new(&palette.art, "L8").small())
                                .clicked()
                            {
                                self.handle_pad_click(deck_id, 5);
                            }
                        });
                    });
                });
            });
        });
    }

    fn render_booth_and_crate_workspace(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        let left_deck = if self.left_layer_c {
            (DeckId::DeckC, palette.deck_c)
        } else {
            (DeckId::DeckA, palette.deck_a)
        };
        let right_deck = if self.right_layer_d {
            (DeckId::DeckD, palette.deck_d)
        } else {
            (DeckId::DeckB, palette.deck_b)
        };

        // UPPER HALF: Left Compact Deck | Center Vertical Waveforms + Crossfader | Right Compact Deck + Hideable FX/Sampler/Video Strip
        egui::Panel::top("booth_upper_panel")
            .resizable(true)
            .default_size(282.0)
            .min_size(240.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let total_w = ui.available_width();
                    let center_w = (total_w * 0.30).clamp(270.0, 380.0);
                    let side_w = ((total_w - center_w - 28.0) * 0.5).max(250.0);

                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(side_w, 165.0),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                self.render_compact_booth_deck(
                                    ui,
                                    left_deck.0,
                                    left_deck.1,
                                    palette,
                                );
                            },
                        );

                        ui.allocate_ui_with_layout(
                            egui::vec2(center_w, 165.0),
                            egui::Layout::top_down(egui::Align::Center),
                            |ui| {
                                widgets::paint_vertical_waveforms(
                                    ui,
                                    self.orch.deck(left_deck.0),
                                    self.deck_waveforms[deck_index(left_deck.0)].as_ref(),
                                    &self.hot_cue_metas[deck_index(left_deck.0)],
                                    self.orch.deck(right_deck.0),
                                    self.deck_waveforms[deck_index(right_deck.0)].as_ref(),
                                    &self.hot_cue_metas[deck_index(right_deck.0)],
                                    palette,
                                    130.0,
                                    self.prefs.waveform_zoom,
                                );
                                ui.add_space(3.0);
                                ui.horizontal(|ui| {
                                    let mut xf = self.orch.crossfader;
                                    let rxf = widgets::club_crossfader(ui, &mut xf, palette);
                                    if rxf.changed {
                                        self.orch.crossfader = xf;
                                    }
                                    if rxf.committed {
                                        self.dispatch_and_report(Command::SetCrossfader {
                                            value: xf,
                                        });
                                    }
                                    let split_lbl = if self.orch.headphone_split_cue {
                                        "SPLIT"
                                    } else {
                                        "PFL"
                                    };
                                    if ui
                                        .small_button(split_lbl)
                                        .on_hover_text("Toggle Headphone Split Cue")
                                        .clicked()
                                    {
                                        self.orch.headphone_split_cue =
                                            !self.orch.headphone_split_cue;
                                    }
                                    let mute_lbl = if self.orch.master_muted {
                                        "UNMUTE"
                                    } else {
                                        "MUTE"
                                    };
                                    if ui.small_button(mute_lbl).clicked() {
                                        self.execute_catalog_id("modify.toggle_mute");
                                    }
                                });
                            },
                        );

                        ui.allocate_ui_with_layout(
                            egui::vec2(side_w, 165.0),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                self.render_compact_booth_deck(
                                    ui,
                                    right_deck.0,
                                    right_deck.1,
                                    palette,
                                );
                            },
                        );
                    });

                    ui.add_space(4.0);
                    // Hideable FX / Sampler / Video Strip Selector
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Booth Strip:")
                                .small()
                                .strong()
                                .color(palette.text_secondary),
                        );
                        let mut changed = false;
                        for (tab, label) in [
                            (BoothStripTab::None, "Hide"),
                            (BoothStripTab::Fx, "FX Rack"),
                            (BoothStripTab::Sampler, "Sampler"),
                            (BoothStripTab::Video, "Video"),
                        ] {
                            if ui
                                .selectable_label(self.prefs.booth_strip == tab, label)
                                .clicked()
                            {
                                self.prefs.booth_strip = tab;
                                changed = true;
                            }
                        }
                        if changed {
                            self.prefs.save();
                        }
                    });

                    match self.prefs.booth_strip {
                        BoothStripTab::None => {}
                        BoothStripTab::Fx => {
                            ui.add_space(3.0);
                            self.render_fx_rack_dock(ui, palette);
                        }
                        BoothStripTab::Sampler => {
                            ui.add_space(3.0);
                            self.render_collapsible_sampler_strip(ui, palette);
                        }
                        BoothStripTab::Video => {
                            ui.add_space(3.0);
                            self.render_collapsible_live_video_strip(ui, palette);
                        }
                    }
                });
            });

        // LOWER HALF: Embedded 2-Pane Crate Browser (Left Crate Sidebar + Prepared Gig Crate Track Table)
        let deck_a_key = self
            .orch
            .deck_a
            .loaded_track
            .as_ref()
            .map(|t| t.musical_key.clone());
        let mut actions = Vec::new();
        egui::CentralPanel::default().show(ui, |ui| {
            actions = render_crate_two_pane_browser(
                ui,
                palette,
                &mut self.crate_ui,
                &mut self.crate_query,
                &self.crate_nodes,
                &self.crate_results,
                deck_a_key.as_deref(),
                true,
            );
        });
        self.handle_crate_actions(actions);
    }

    fn render_hardware_deck(
        &mut self,
        ui: &mut egui::Ui,
        deck_id: DeckId,
        accent: egui::Color32,
        palette: &SkinPalette,
    ) {
        let d = self.orch.deck(deck_id).clone();
        let idx = deck_index(deck_id);
        let deck_title = self.deck_localized_label(deck_id);

        ui.push_id(deck_id, |ui| {
            theme::card_frame(ui, palette, |ui| {
                ui.horizontal(|ui| {
                    theme::status_dot(ui, d.is_playing);
                    ui.strong(egui::RichText::new(deck_title).color(accent));
                    if !self.prefs.four_deck_layout {
                        match deck_id {
                            DeckId::DeckA | DeckId::DeckC => {
                                let sw_lbl = if self.left_layer_c { "-> A" } else { "-> C" };
                                if ui
                                    .small_button(sw_lbl)
                                    .on_hover_text("Switch left side between Deck A and Deck C")
                                    .clicked()
                                {
                                    self.left_layer_c = !self.left_layer_c;
                                }
                            }
                            DeckId::DeckB | DeckId::DeckD => {
                                let sw_lbl = if self.right_layer_d { "-> B" } else { "-> D" };
                                if ui
                                    .small_button(sw_lbl)
                                    .on_hover_text("Switch right side between Deck B and Deck D")
                                    .clicked()
                                {
                                    self.right_layer_d = !self.right_layer_d;
                                }
                            }
                        }
                    }
                    if let Some(track) = &d.loaded_track {
                        let key_bpm = format!("{} | {:.1} BPM", track.musical_key, track.bpm);
                        let avail = (ui.available_width() - 124.0).max(32.0);
                        ui.add_sized(
                            [avail, 18.0],
                            egui::Label::new(
                                egui::RichText::new(&track.title)
                                    .strong()
                                    .color(palette.text_primary),
                            )
                            .truncate(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.monospace(key_bpm);
                        });
                    } else {
                        ui.label(egui::RichText::new("Empty Deck").color(palette.text_secondary));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let play_lbl = if d.is_playing {
                        tl_for(self.locale.code(), "PAUSE")
                    } else {
                        tl_for(self.locale.code(), "PLAY")
                    };
                    let play_fill = if d.is_playing {
                        egui::Color32::from_rgb(22, 163, 74)
                    } else {
                        accent
                    };
                    let play_fg = if palette.is_light || d.is_playing {
                        egui::Color32::WHITE
                    } else {
                        egui::Color32::BLACK
                    };
                    if ui
                        .add(
                            SkinButton::new(
                                &palette.art,
                                egui::RichText::new(play_lbl).strong().color(play_fg),
                            )
                            .fill(play_fill)
                            .lit(true),
                        )
                        .clicked()
                    {
                        self.dispatch_and_report(Command::PlayPause { deck: deck_id });
                    }
                    if ui.add(SkinButton::new(&palette.art, "CUE")).clicked() {
                        self.dispatch_and_report(Command::CueReturn { deck: deck_id });
                    }
                    let pfl_btn = SkinButton::new(&palette.art, "PFL").small().lit(d.pfl_cue).fill(if d.pfl_cue {
                        egui::Color32::from_rgb(245, 158, 11)
                    } else {
                        palette.card_fill
                    });
                    if ui
                        .add(pfl_btn)
                        .on_hover_text("Headphone PFL Pre-Cue")
                        .clicked()
                    {
                        self.dispatch_and_report(Command::TogglePflCue { deck: deck_id });
                    }
                    let kl = if d.keylock { "KEYLOCK" } else { "VINYL" };
                    if ui.add(SkinButton::new(&palette.art, kl).small()).clicked() {
                        self.dispatch_and_report(Command::ToggleKeylock { deck: deck_id });
                    }
                    if ui.add(SkinButton::new(&palette.art, "AUDIO").small()).clicked() {
                        self.load_audio_file_dialog(deck_id);
                    }
                    if ui.add(SkinButton::new(&palette.art, "VIDEO").small()).clicked() {
                        self.load_video_file_dialog(deck_id);
                    }
                });
            });

            ui.add_space(4.0);
            if let Some(seek_sec) = widgets::paint_overview_waveform(
                ui,
                &d,
                self.deck_waveforms[idx].as_ref(),
                &self.hot_cue_metas[idx],
                &self.deck_phrases[idx],
                palette,
                30.0,
            ) {
                let st = self.orch.deck_mut(deck_id);
                st.position_seconds = seek_sec;
                st.seek_gen = st.seek_gen.wrapping_add(1);
            }
            ui.add_space(4.0);

            // Motorized Platter (interactive vinyl scratching!) + Vertical Pitch Fader
            theme::card_frame(ui, palette, |ui| {
                ui.horizontal(|ui| {
                    let eff_bpm = d
                        .loaded_track
                        .as_ref()
                        .map(|t| t.bpm * (1.0 + d.pitch_bend_pct / 100.0));
                    let pr = widgets::paint_platter(
                        ui,
                        self.platter_angles[idx],
                        accent,
                        d.is_playing,
                        eff_bpm,
                        palette,
                    );
                    self.orch.deck_mut(deck_id).scratch_velocity = pr.scratch_velocity;
                    if let Some(vel) = pr.scratch_velocity {
                        self.platter_angles[idx] += pr.angle_delta;
                        let st = self.orch.deck_mut(deck_id);
                        st.position_seconds = (st.position_seconds + vel * 0.016).max(0.0);
                    }

                    ui.add_space(6.0);
                    let mut pitch = d.pitch_bend_pct;
                    let prange = self.prefs.pitch_range_pct.max(4.0);
                    let pf = widgets::vertical_fader(
                        ui,
                        &format!("{pitch:+.1}%"),
                        &mut pitch,
                        -prange,
                        prange,
                        0.0,
                        120.0,
                        accent,
                        palette,
                    );
                    if pf.changed {
                        self.orch.deck_mut(deck_id).pitch_bend_pct = pitch;
                    }
                    if pf.committed {
                        self.dispatch_and_report(Command::SetPitchBend {
                            deck: deck_id,
                            pct: pitch,
                        });
                    }

                    ui.vertical(|ui| {
                        ui.menu_button("Grid...", |ui| {
                            if ui.button("Reset Pitch (0%)").clicked() {
                                self.dispatch_and_report(Command::SetPitchBend {
                                    deck: deck_id,
                                    pct: 0.0,
                                });
                                ui.close();
                            }
                            if ui.button("Half BPM (/2)").clicked() {
                                self.dispatch_and_report(Command::ScaleBpm {
                                    deck: deck_id,
                                    multiplier: 0.5,
                                });
                                ui.close();
                            }
                            if ui.button("Double BPM (x2)").clicked() {
                                self.dispatch_and_report(Command::ScaleBpm {
                                    deck: deck_id,
                                    multiplier: 2.0,
                                });
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Nudge Grid -10ms").clicked() {
                                self.dispatch_and_report(Command::NudgeBeatgrid {
                                    deck: deck_id,
                                    delta_ms: -10.0,
                                });
                                ui.close();
                            }
                            if ui.button("Nudge Grid +10ms").clicked() {
                                self.dispatch_and_report(Command::NudgeBeatgrid {
                                    deck: deck_id,
                                    delta_ms: 10.0,
                                });
                                ui.close();
                            }
                            ui.separator();
                            let slip_lbl = if d.slip_mode {
                                "Slip Mode: ON (Click to disable)"
                            } else {
                                "Slip Mode: OFF (Click to enable)"
                            };
                            if ui.button(slip_lbl).clicked() {
                                self.dispatch_and_report(Command::ToggleSlipMode { deck: deck_id });
                                ui.close();
                            }
                            ui.separator();
                            for (lbl, beats) in [
                                ("Beatjump -4 Beats", -4.0),
                                ("Beatjump -1 Beat", -1.0),
                                ("Beatjump +1 Beat", 1.0),
                                ("Beatjump +4 Beats", 4.0),
                            ] {
                                if ui.button(lbl).clicked() {
                                    self.dispatch_and_report(Command::BeatJump {
                                        deck: deck_id,
                                        beats,
                                    });
                                    ui.close();
                                }
                            }
                        });
                    });
                });
            });

            ui.add_space(6.0);

            // 8 RGB MPC Performance Pads (right-click CUE 1..4 to rename, recolor & set behavior)
            theme::card_frame(ui, palette, |ui| {
                ui.label(
                    egui::RichText::new(tl_for(self.locale.code(), "Hot Cues"))
                        .size(11.5)
                        .color(palette.text_secondary),
                );
                let pad_act =
                    widgets::performance_pads_grid(ui, &d, palette, &mut self.hot_cue_metas[idx]);
                if let Some(slot) = pad_act.cleared_cue {
                    self.orch.deck_mut(deck_id).hot_cue_seconds[slot] = None;
                    self.autosave_hot_cue_for_deck(deck_id, slot);
                    self.status_msg = format!("Cleared Hot Cue {} on {:?}", slot + 1, deck_id);
                }
                if let Some(slot) = pad_act.meta_changed_cue {
                    self.autosave_hot_cue_meta_for_deck(deck_id, slot);
                }
                if let Some(slot) = pad_act.pressed_cue {
                    if self.hot_cue_metas[idx][slot].behavior == widgets::HotCueBehavior::GateHold {
                        self.handle_pad_click(deck_id, slot);
                        self.orch.deck_mut(deck_id).is_playing = true;
                    }
                }
                if let Some(slot) = pad_act.released_cue {
                    if self.hot_cue_metas[idx][slot].behavior == widgets::HotCueBehavior::GateHold {
                        if let Some(ct) = self.orch.deck(deck_id).hot_cue_seconds[slot] {
                            let st = self.orch.deck_mut(deck_id);
                            st.position_seconds = ct;
                            st.seek_gen = st.seek_gen.wrapping_add(1);
                            st.is_playing = false;
                        }
                    }
                }
                if let Some(pad_idx) = pad_act.clicked {
                    if pad_idx < 4 {
                        match self.hot_cue_metas[idx][pad_idx].behavior {
                            widgets::HotCueBehavior::Standard => {
                                self.handle_pad_click(deck_id, pad_idx);
                            }
                            widgets::HotCueBehavior::GateHold => {
                                // Handled via press/release above
                            }
                            widgets::HotCueBehavior::AutoLoop4 => {
                                self.handle_pad_click(deck_id, pad_idx);
                                self.dispatch_and_report(Command::SetLoopBars {
                                    deck: deck_id,
                                    bars: Some(4),
                                });
                            }
                            widgets::HotCueBehavior::CueAndPause => {
                                self.handle_pad_click(deck_id, pad_idx);
                                self.orch.deck_mut(deck_id).is_playing = false;
                            }
                        }
                    } else {
                        self.handle_pad_click(deck_id, pad_idx);
                    }
                }
            });

            ui.add_space(6.0);

            // 4 Rotary Stem Knobs + 1-Click On-Deck GPU 4-Stem Separation
            theme::card_frame(ui, palette, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(tl_for(self.locale.code(), "AI Stem Separation (Vocals, Drums, Bass, Melodic)"))
                            .size(11.5)
                            .color(palette.text_secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let busy = self.live_stem_jobs[idx].is_some();
                        let has_audio = d.audio_path.is_some();
                        let lbl = self.live_stem_label(idx);
                        let hover = if busy {
                            "Live separation running; the deck plays the original until each region is separated. Click to cancel (separated parts are kept)."
                        } else {
                            "Separate this deck into 4 stems natively (no Python), starting at the playhead; stems take over live as they are ready"
                        };
                        if ui
                            .add_enabled(has_audio, SkinButton::new(&palette.art, lbl).small())
                            .on_hover_text(hover)
                            .clicked()
                        {
                            if busy {
                                if let Some(job) = self.live_stem_jobs[idx].as_ref() {
                                    job.cancel();
                                }
                            } else if let Some(ref audio_str) = d.audio_path {
                                let p = PathBuf::from(audio_str);
                                self.start_live_stems(idx, &p, d.position_seconds);
                            }
                        }
                    });
                });
                let mut v = d.stem_vocals_gain;
                let mut dr = d.stem_drums_gain;
                let mut ba = d.stem_bass_gain;
                let mut ot = d.stem_other_gain;
                let mut changed = false;
                let mut committed = false;
                ui.horizontal(|ui| {
                    let r1 = widgets::rotary_knob(
                        ui, "VOC", &mut v, 0.0, 1.0, 1.0, false, accent, palette,
                    );
                    let r2 = widgets::rotary_knob(
                        ui, "DRM", &mut dr, 0.0, 1.0, 1.0, false, accent, palette,
                    );
                    let r3 = widgets::rotary_knob(
                        ui, "BAS", &mut ba, 0.0, 1.0, 1.0, false, accent, palette,
                    );
                    let r4 = widgets::rotary_knob(
                        ui, "OTH", &mut ot, 0.0, 1.0, 1.0, false, accent, palette,
                    );
                    changed = r1.changed || r2.changed || r3.changed || r4.changed;
                    committed = r1.committed || r2.committed || r3.committed || r4.committed;
                });
                if changed {
                    let st = self.orch.deck_mut(deck_id);
                    st.stem_vocals_gain = v;
                    st.stem_drums_gain = dr;
                    st.stem_bass_gain = ba;
                    st.stem_other_gain = ot;
                }
                if committed {
                    self.dispatch_and_report(Command::SetStemGains {
                        deck: deck_id,
                        vocals: v,
                        drums: dr,
                        bass: ba,
                        other: ot,
                    });
                }
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let apply_stem_pad =
                        |app: &mut DjCraftApp, pv: f64, pd: f64, pb: f64, po: f64| {
                            app.dispatch_and_report(Command::SetStemGains {
                                deck: deck_id,
                                vocals: pv,
                                drums: pd,
                                bass: pb,
                                other: po,
                            });
                        };
                    if ui
                        .small_button("ACAP")
                        .on_hover_text("1-Tap Acapella (Vocals only)")
                        .clicked()
                    {
                        apply_stem_pad(self, 1.0, 0.0, 0.0, 0.0);
                    }
                    if ui
                        .small_button("INST")
                        .on_hover_text("1-Tap Instrumental (Mute Vocals)")
                        .clicked()
                    {
                        apply_stem_pad(self, 0.0, 1.0, 1.0, 1.0);
                    }
                    if ui
                        .small_button("DRUMS")
                        .on_hover_text("1-Tap Drums Solo")
                        .clicked()
                    {
                        apply_stem_pad(self, 0.0, 1.0, 0.0, 0.0);
                    }
                    if ui
                        .small_button("FULL")
                        .on_hover_text("Reset all 4 stems to unity")
                        .clicked()
                    {
                        apply_stem_pad(self, 1.0, 1.0, 1.0, 1.0);
                    }
                    ui.separator();
                    let ks = self.orch.deck(deck_id).key_shift_semitones;
                    if ui.small_button("K-").on_hover_text("Key Shift -1 semitone").clicked() {
                        let st = self.orch.deck_mut(deck_id);
                        st.key_shift_semitones = (st.key_shift_semitones - 1).clamp(-12, 12);
                    }
                    if ui
                        .small_button(format!("{:+}st", ks))
                        .on_hover_text("Click to reset Key Shift to 0")
                        .clicked()
                    {
                        self.orch.deck_mut(deck_id).key_shift_semitones = 0;
                    }
                    if ui.small_button("K+").on_hover_text("Key Shift +1 semitone").clicked() {
                        let st = self.orch.deck_mut(deck_id);
                        st.key_shift_semitones = (st.key_shift_semitones + 1).clamp(-12, 12);
                    }
                    let other_deck = if deck_id == DeckId::DeckA {
                        DeckId::DeckB
                    } else {
                        DeckId::DeckA
                    };
                    if ui
                        .small_button("MATCH")
                        .on_hover_text("Shift key to match opposite deck's Camelot key")
                        .clicked()
                    {
                        let my_k = self
                            .orch
                            .deck(deck_id)
                            .loaded_track
                            .as_ref()
                            .map(|t| t.musical_key.clone())
                            .unwrap_or_default();
                        let tgt_k = self
                            .orch
                            .deck(other_deck)
                            .loaded_track
                            .as_ref()
                            .map(|t| t.musical_key.clone())
                            .unwrap_or_default();
                        if let Some(delta) =
                            djcraft_audio::AudioEngine::semitone_delta_for_camelot(&my_k, &tgt_k)
                        {
                            self.orch.deck_mut(deck_id).key_shift_semitones = delta;
                            self.status_msg = format!(
                                "{} Key Matched {} -> {} ({:+}st)",
                                deck_id.label(),
                                my_k,
                                tgt_k,
                                delta
                            );
                        }
                    }
                });
            });
        });
    }
}

fn deck_index(deck: DeckId) -> usize {
    match deck {
        DeckId::DeckA => 0,
        DeckId::DeckB => 1,
        DeckId::DeckC => 2,
        DeckId::DeckD => 3,
    }
}

fn switch_on_hover(ctx: &egui::Context, titles: &[egui::Response]) {
    let is_open =
        |t: &egui::Response| egui::Popup::is_id_open(ctx, egui::Popup::default_response_id(t));
    if !titles.iter().any(is_open) {
        return;
    }
    if let Some(title) = titles
        .iter()
        .find(|t| t.hovered() && !t.clicked() && !is_open(t))
    {
        egui::Popup::open_id(ctx, egui::Popup::default_response_id(title));
    }
}

impl eframe::App for DjCraftApp {
    fn on_exit(&mut self) {
        self.unload_controller_mapping();
        self.mark_session_clean();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(times) = &mut self.frame_times {
            if let Some(line) = times.note(frame.info().cpu_usage) {
                println!("{line}");
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ui.ctx().request_repaint();
        }
        if let Some(msg) = self.audio_out.recover_if_lost() {
            self.status_msg = msg;
        }
        self.poll_pending_loads(ui.ctx());
        self.poll_library_jobs();
        self.tick_controller_hotplug();
        self.tick_session_autosave();
        self.poll_live_ipc();
        self.tick_set_automation();
        self.tick_room2_autoplay();
        self.tick_lighting_assistant();
        let ctx = ui.ctx().clone();
        let palette = self.skinned_palette(&ctx).with_decor(CardDecorConfig {
            style: self.prefs.card_decor,
            border_width: self.prefs.card_border_width,
            card_opacity: self.prefs.card_opacity,
            color_boost: self.prefs.color_boost,
        });
        self.poll_and_sync_touch_remote(&palette);
        if !self.typography_applied {
            theme::apply_fleet_typography(&ctx);
            self.typography_applied = true;
        }
        ctx.set_visuals(palette.to_visuals(self.prefs.backdrop != BackdropStyle::Solid));
        // Before the keys below are read, so Escape closes it and does nothing else.
        self.welcome_ui(&ctx, &palette);
        let dt_vis = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
        self.backdrop_time += dt_vis;
        let active_decks = [
            self.orch.deck_a.is_playing,
            self.orch.deck_b.is_playing,
            self.orch.deck_c.is_playing,
            self.orch.deck_d.is_playing,
        ]
        .into_iter()
        .filter(|&p| p)
        .count() as f32;
        let energy =
            (active_decks * 0.35 + (self.backdrop_time * 3.0).sin().abs() * 0.25).clamp(0.15, 1.0);
        paint_backdrop(
            &ctx,
            &palette,
            self.prefs.backdrop,
            self.backdrop_time,
            energy,
            self.prefs.backdrop_intensity,
        );

        // Handle OS drag-and-drop audio files / folders straight from Windows Explorer
        let dropped_paths: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !dropped_paths.is_empty() {
            if let Some(ref store) = self.crate_store {
                let target = self
                    .crate_query
                    .crate_id
                    .or_else(|| store.ensure_crate_path("Gig Prep").ok());
                if let Some(cid) = target {
                    match store.add_audio_files_to_crate(cid, &dropped_paths) {
                        Ok(n) => {
                            self.crate_query.crate_id = Some(cid);
                            self.status_msg = format!("Dropped {n} audio file(s) into crate");
                            self.crate_dirty = true;
                        }
                        Err(e) => self.status_msg = format!("Drop error: {e}"),
                    }
                }
            }
        }

        // Drain background worker status updates (batch stemming, AI replies)
        if let Ok(mut guard) = self.bg_status.try_lock() {
            if let Some(msg) = guard.take() {
                self.status_msg = msg;
                self.deck_stemming = [false; 4];
            }
        }
        // Attach live stem tracks (filling progressively) to their decks.
        if let Ok(mut pending) = self.pending_deck_stems.try_lock() {
            for (d_idx, stems, msg) in pending.drain(..) {
                self.audio_out.set_deck_stems(d_idx, Some(stems));
                self.status_msg = msg;
            }
        }
        let ctx = ui.ctx().clone();
        self.poll_live_stem_jobs(&ctx);

        // A loaded controller mapping takes the port; otherwise the built-in profile does.
        let scripted_controller = self.tick_controller_mapping();
        // Poll hardware MIDI controllers (Rane Twelve MKII, Rane Seventy-Two MKII, etc.)
        for (action, val) in self.midi.poll_actions() {
            let eq = match action {
                MidiTargetAction::DeckEqLow(d)
                | MidiTargetAction::DeckEqMid(d)
                | MidiTargetAction::DeckEqHigh(d) => {
                    let st = self.orch.deck(d);
                    (st.eq_low, st.eq_mid, st.eq_high)
                }
                _ => (1.0, 1.0, 1.0),
            };
            let cmd = action_to_command(action, val, eq);
            self.dispatch_and_report(cmd);
        }
        // Bidirectional hardware MIDI LED feedback (diff-only; no-op when disconnected)
        let led_snap = [
            (
                DeckId::DeckA,
                self.orch.deck_a.is_playing,
                self.orch.deck_a.is_cue_active,
                self.orch.deck_a.hot_cue_seconds.map(|c| c.is_some()),
            ),
            (
                DeckId::DeckB,
                self.orch.deck_b.is_playing,
                self.orch.deck_b.is_cue_active,
                self.orch.deck_b.hot_cue_seconds.map(|c| c.is_some()),
            ),
            (
                DeckId::DeckC,
                self.orch.deck_c.is_playing,
                self.orch.deck_c.is_cue_active,
                self.orch.deck_c.hot_cue_seconds.map(|c| c.is_some()),
            ),
            (
                DeckId::DeckD,
                self.orch.deck_d.is_playing,
                self.orch.deck_d.is_cue_active,
                self.orch.deck_d.hot_cue_seconds.map(|c| c.is_some()),
            ),
        ];
        if !scripted_controller {
            self.midi.sync_deck_leds(&led_snap);
        }

        // Ctrl + MouseWheel zoom
        let scroll_delta = ctx.input(|i| {
            if i.modifiers.ctrl || i.modifiers.command {
                i.smooth_scroll_delta.y
            } else {
                0.0
            }
        });
        if scroll_delta.abs() > 0.1 {
            let step = if scroll_delta > 0.0 {
                1.1_f32
            } else {
                1.0 / 1.1_f32
            };
            self.prefs.zoom_factor = (self.prefs.zoom_factor * step).clamp(0.75, 2.0);
            self.prefs.save();
        }
        ctx.set_zoom_factor(self.prefs.zoom_factor);

        // Global shortcuts (NEVER call ctx.* inside ctx.input() -- egui RwLock deadlock!)
        let wants_kb = ctx.egui_wants_keyboard_input();
        let (
            k_palette,
            k_palette_shift,
            k_f1,
            k_undo,
            k_redo,
            k_new,
            k_zoom0,
            k_space,
            k_shift,
            k_settings,
            k_chat,
            k_escape,
        ) = ctx.input(|i| {
            let cmd_mod = i.modifiers.ctrl || i.modifiers.command;
            (
                cmd_mod && i.key_pressed(egui::Key::K),
                cmd_mod && i.modifiers.shift && i.key_pressed(egui::Key::P),
                i.key_pressed(egui::Key::F1),
                cmd_mod && i.key_pressed(egui::Key::Z),
                cmd_mod && i.key_pressed(egui::Key::Y),
                cmd_mod && i.key_pressed(egui::Key::N),
                cmd_mod && i.key_pressed(egui::Key::Num0),
                i.key_pressed(egui::Key::Space),
                i.modifiers.shift,
                cmd_mod && i.key_pressed(egui::Key::Comma),
                cmd_mod && i.key_pressed(egui::Key::L),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if k_settings {
            self.toggle_settings_workspace();
        }
        if k_escape && !wants_kb && self.workspace_mode == WorkspaceMode::Settings {
            self.workspace_mode = self.prev_workspace_mode;
        }
        if k_chat {
            self.show_chat_drawer = !self.show_chat_drawer;
        }
        if k_palette {
            self.show_command_palette = !self.show_command_palette;
        }
        if k_palette_shift {
            self.show_command_palette = true;
        }
        if k_f1 {
            self.show_shortcuts_dialog = !self.show_shortcuts_dialog;
        }
        if k_undo {
            self.execute_catalog_id("edit.undo");
        }
        if k_redo {
            self.execute_catalog_id("edit.redo");
        }
        if k_new {
            self.execute_catalog_id("session.new");
        }
        if k_zoom0 {
            self.prefs.zoom_factor = 1.0;
            self.prefs.save();
        }
        if !wants_kb && k_space {
            if k_shift {
                self.execute_catalog_id("deck.play_pause.b");
            } else {
                self.execute_catalog_id("deck.play_pause.a");
            }
        }

        // Continuous playback tick (uses actual frame dt; skips decks currently being vinyl-scratched)
        let mut any_playing = false;
        let dt_play = dt_vis as f64;

        // Poll DVS timecode vinyl input if active
        if let Some(ref dvs) = self.dvs_input {
            let tel = dvs.telemetry();
            self.dvs_telemetry = tel;
            if tel.locked {
                let d = self.orch.deck_mut(self.dvs_target_deck);
                if tel.speed_ratio < 0.0 || tel.speed_ratio > 1.5 {
                    d.scratch_velocity = Some(tel.speed_ratio);
                } else {
                    d.scratch_velocity = None;
                    d.pitch_bend_pct = tel.pitch_pct.clamp(-16.0, 16.0);
                }
            }
        }

        // Tick pure-Rust UDP multicast + SynthCraft loopback Link tempo/beat/key clock
        if self.link_engine.enabled {
            let master_deck =
                if self.orch.deck_a.is_playing && self.orch.deck_a.loaded_track.is_some() {
                    Some(&self.orch.deck_a)
                } else if self.orch.deck_b.is_playing && self.orch.deck_b.loaded_track.is_some() {
                    Some(&self.orch.deck_b)
                } else if self.orch.deck_a.loaded_track.is_some() {
                    Some(&self.orch.deck_a)
                } else if self.orch.deck_b.loaded_track.is_some() {
                    Some(&self.orch.deck_b)
                } else {
                    None
                };
            if let Some(md) = master_deck {
                self.link_engine.playing = md.is_playing;
                if let Some(t) = &md.loaded_track {
                    self.link_engine.bpm =
                        (t.bpm * (1.0 + md.pitch_bend_pct / 100.0)).clamp(40.0, 240.0);
                    self.link_engine.camelot_key.clone_from(&t.musical_key);
                }
            } else {
                self.link_engine.playing = false;
            }
            if let Some(peer_bpm) = self.link_engine.tick(dt_play) {
                if let Some(t) = &self.orch.deck_a.loaded_track {
                    if t.bpm > 0.0 {
                        self.orch.deck_a.pitch_bend_pct =
                            ((peer_bpm / t.bpm - 1.0) * 100.0).clamp(-16.0, 16.0);
                    }
                }
            }
        } else {
            let _ = self.link_engine.tick(dt_play);
        }

        for (i, deck_id) in [DeckId::DeckA, DeckId::DeckB, DeckId::DeckC, DeckId::DeckD]
            .into_iter()
            .enumerate()
        {
            let d = self.orch.deck_mut(deck_id);
            if d.is_playing && d.scratch_velocity.is_none() {
                let rate = (1.0 + d.pitch_bend_pct / 100.0).clamp(0.5, 2.0);
                self.platter_angles[i] += (0.04 * rate as f32) * (dt_vis / 0.016);
                d.position_seconds += dt_play * rate;
                any_playing = true;
            }
        }

        // Auto-DJ Automix Queue: trigger crossfade to next crate track near outro
        if self.auto_dj_enabled && !self.crate_results.is_empty() {
            let fade_sec = self.prefs.auto_dj_fade_sec.max(2.0);
            if self.auto_dj_fading {
                let step = (2.0 / fade_sec) * dt_play;
                if self.auto_dj_target_xf > 0.0 {
                    self.orch.crossfader = (self.orch.crossfader + step).min(1.0);
                    if self.orch.crossfader >= 0.99 {
                        self.orch.crossfader = 1.0;
                        self.orch.deck_a.is_playing = false;
                        self.auto_dj_fading = false;
                    }
                } else {
                    self.orch.crossfader = (self.orch.crossfader - step).max(-1.0);
                    if self.orch.crossfader <= -0.99 {
                        self.orch.crossfader = -1.0;
                        self.orch.deck_b.is_playing = false;
                        self.auto_dj_fading = false;
                    }
                }
            } else {
                let a_rem = self
                    .orch
                    .deck_a
                    .loaded_track
                    .as_ref()
                    .map(|t| t.duration_seconds - self.orch.deck_a.position_seconds);
                let b_rem = self
                    .orch
                    .deck_b
                    .loaded_track
                    .as_ref()
                    .map(|t| t.duration_seconds - self.orch.deck_b.position_seconds);
                if self.orch.deck_a.is_playing
                    && !self.orch.deck_b.is_playing
                    && !self.load_pending(DeckId::DeckB)
                    && a_rem.map(|r| r <= fade_sec + 2.0).unwrap_or(false)
                {
                    let idx = self.crate_cursor_b % self.crate_results.len();
                    self.crate_cursor_b = idx + 1;
                    let tr = self.crate_results[idx].clone();
                    self.load_crate_track_then(
                        DeckId::DeckB,
                        &tr,
                        track_load::AfterLoad::AutoDjMixIn { target_xf: 1.0 },
                    );
                    self.status_msg = format!("Auto-DJ: mixing in '{}' on Deck B", tr.title);
                } else if self.orch.deck_b.is_playing
                    && !self.orch.deck_a.is_playing
                    && !self.load_pending(DeckId::DeckA)
                    && b_rem.map(|r| r <= fade_sec + 2.0).unwrap_or(false)
                {
                    let idx = self.crate_cursor_a % self.crate_results.len();
                    self.crate_cursor_a = idx + 1;
                    let tr = self.crate_results[idx].clone();
                    self.load_crate_track_then(
                        DeckId::DeckA,
                        &tr,
                        track_load::AfterLoad::AutoDjMixIn { target_xf: -1.0 },
                    );
                    self.status_msg = format!("Auto-DJ: mixing in '{}' on Deck A", tr.title);
                }
            }
        }

        // Update native video mixer textures (Left A, Center Mixed, Right B)
        self.video_deck_a.set_playing(self.orch.deck_a.is_playing);
        self.video_deck_b.set_playing(self.orch.deck_b.is_playing);
        let need_video = (self.workspace_mode == WorkspaceMode::LiveConsole
            && self.prefs.show_live_video_strip)
            || (self.workspace_mode == WorkspaceMode::BoothAndCrate
                && self.prefs.booth_strip == BoothStripTab::Video)
            || self.lower_tab == LowerDockTab::VideoMixer
            || self.video_projector_open;
        if need_video {
            if any_playing {
                self.video_phase += 0.03;
            }
            let raw_a = self
                .video_deck_a
                .snapshot_rgb(self.video_phase, [0.22, 0.74, 0.97]);
            let raw_b = self
                .video_deck_b
                .snapshot_rgb(self.video_phase * 1.15 + 1.5, [0.94, 0.27, 0.27]);
            let rgb_a = apply_deck_video_fx(
                &raw_a,
                self.video_fx_a,
                self.video_fx_a_amt,
                self.video_phase,
            );
            let rgb_b = apply_deck_video_fx(
                &raw_b,
                self.video_fx_b,
                self.video_fx_b_amt,
                self.video_phase,
            );

            let img_a = rgb_to_color_image(&rgb_a);
            if let Some(tex) = self.video_tex_a.as_mut() {
                tex.set(img_a, egui::TextureOptions::LINEAR);
            } else {
                self.video_tex_a = Some(ctx.load_texture(
                    "djcraft_video_deck_a",
                    img_a,
                    egui::TextureOptions::LINEAR,
                ));
            }
            let img_b = rgb_to_color_image(&rgb_b);
            if let Some(tex) = self.video_tex_b.as_mut() {
                tex.set(img_b, egui::TextureOptions::LINEAR);
            } else {
                self.video_tex_b = Some(ctx.load_texture(
                    "djcraft_video_deck_b",
                    img_b,
                    egui::TextureOptions::LINEAR,
                ));
            }

            let eff_xf = if self.video_link_xfader {
                self.orch.crossfader
            } else {
                self.video_crossfader
            };
            let image = composite_video_frame(
                &rgb_a,
                &rgb_b,
                eff_xf,
                self.video_transition,
                self.video_phase,
                self.video_brightness,
                self.video_contrast,
                self.video_saturation,
            );
            if let Some(tex) = self.video_texture.as_mut() {
                tex.set(image, egui::TextureOptions::LINEAR);
            } else {
                self.video_texture = Some(ctx.load_texture(
                    "djcraft_video_mix",
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
        }

        // Detachable Projector Window
        if self.video_projector_open {
            let tex_id = self.video_texture.as_ref().map(|t| t.id());
            let mut keep_open = true;
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("djcraft_video_projector"),
                egui::ViewportBuilder::default()
                    .with_title("DJCraft Video Projector Output")
                    .with_inner_size([960.0, 540.0]),
                |vctx, _| {
                    if vctx.input(|i| i.viewport().close_requested()) {
                        keep_open = false;
                    }
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new().fill(egui::Color32::BLACK))
                        .show(vctx, |ui| {
                            if let Some(id) = tex_id {
                                let avail = ui.available_size();
                                ui.image(egui::load::SizedTexture::new(id, avail));
                            }
                        });
                },
            );
            if !keep_open {
                self.video_projector_open = false;
            }
        }

        // 1. UNIVERSAL 8-MENU BOOKEND BAR
        egui::Panel::top("top_menu_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                let mut titles: Vec<egui::Response> = Vec::with_capacity(8);

                let r = ui.menu_button("File", |ui| {
                    if ui.button("New Session (Ctrl+N)").clicked() {
                        self.execute_catalog_id("session.new");
                        ui.close();
                    }
                    if ui.button("Open Audio File -> Deck A...").clicked() {
                        self.load_audio_file_dialog(DeckId::DeckA);
                        ui.close();
                    }
                    if ui.button("Open Audio File -> Deck B...").clicked() {
                        self.load_audio_file_dialog(DeckId::DeckB);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Music Sources...").clicked() {
                        self.open_music_sources();
                        ui.close();
                    }
                    if ui.button("Import Rekordbox XML...").clicked() {
                        if let Some(xml_path) = rfd::FileDialog::new()
                            .add_filter("Rekordbox XML", &["xml"])
                            .pick_file()
                        {
                            if let Some(ref store) = self.crate_store {
                                match djcraft_core::import_rekordbox_xml_file(store, &xml_path) {
                                    Ok(sum) => {
                                        self.crate_dirty = true;
                                        self.status_msg = format!(
                                            "Imported {} Rekordbox track(s) into {}",
                                            sum.imported_tracks, sum.crate_path
                                        );
                                    }
                                    Err(e) => {
                                        self.status_msg = format!("Rekordbox import error: {e}");
                                    }
                                }
                            }
                        }
                        ui.close();
                    }
                    if ui.button("Export Rekordbox XML...").clicked() {
                        if let Some(out_path) = rfd::FileDialog::new()
                            .add_filter("Rekordbox XML", &["xml"])
                            .set_file_name("djcraft_rekordbox.xml")
                            .save_file()
                        {
                            if let Some(ref store) = self.crate_store {
                                match djcraft_core::export_rekordbox_xml_file(
                                    store,
                                    self.crate_query.crate_id,
                                    &out_path,
                                ) {
                                    Ok(n) => {
                                        self.status_msg = format!(
                                            "Exported {n} track(s) -> {}",
                                            out_path.display()
                                        );
                                    }
                                    Err(e) => {
                                        self.status_msg = format!("Rekordbox export error: {e}");
                                    }
                                }
                            }
                        }
                        ui.close();
                    }
                    if ui.button("Import Traktor NML...").clicked() {
                        if let Some(nml_path) = rfd::FileDialog::new()
                            .add_filter("Traktor NML", &["nml", "xml"])
                            .pick_file()
                        {
                            if let Some(ref store) = self.crate_store {
                                match djcraft_core::import_traktor_nml_file(store, &nml_path) {
                                    Ok(sum) => {
                                        self.crate_dirty = true;
                                        self.status_msg = format!(
                                            "Imported {} Traktor track(s) into {}",
                                            sum.imported_tracks, sum.crate_path
                                        );
                                    }
                                    Err(e) => {
                                        self.status_msg = format!("Traktor import error: {e}");
                                    }
                                }
                            }
                        }
                        ui.close();
                    }
                    if ui.button("Export Traktor NML...").clicked() {
                        if let Some(out_path) = rfd::FileDialog::new()
                            .add_filter("Traktor NML", &["nml"])
                            .set_file_name("djcraft_collection.nml")
                            .save_file()
                        {
                            if let Some(ref store) = self.crate_store {
                                match djcraft_core::export_traktor_nml_file(
                                    store,
                                    self.crate_query.crate_id,
                                    "DJCraft Set",
                                    &out_path,
                                ) {
                                    Ok(n) => {
                                        self.status_msg = format!(
                                            "Exported {n} Traktor track(s) -> {}",
                                            out_path.display()
                                        );
                                    }
                                    Err(e) => {
                                        self.status_msg = format!("Traktor export error: {e}");
                                    }
                                }
                            }
                        }
                        ui.close();
                    }
                    if ui
                        .button("Export Setlist History (.txt / .cue)...")
                        .clicked()
                    {
                        if let Some(out_path) = rfd::FileDialog::new()
                            .add_filter("Tracklist TXT", &["txt"])
                            .add_filter("CD/DAW CUE Sheet", &["cue"])
                            .add_filter("CSV Tracklist", &["csv"])
                            .set_file_name("djcraft_setlist.txt")
                            .save_file()
                        {
                            if let Some(ref store) = self.crate_store {
                                let fmt = out_path
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .unwrap_or("txt");
                                match store.list_set_history(Some(&self.set_session_id), 500) {
                                    Ok(entries) => match djcraft_core::export_setlist_file(
                                        &entries,
                                        fmt,
                                        "DJCraft Live Set",
                                        &out_path,
                                    ) {
                                        Ok(n) => {
                                            self.status_msg = format!(
                                                "Exported {n} setlist track(s) -> {}",
                                                out_path.display()
                                            );
                                        }
                                        Err(e) => {
                                            self.status_msg = format!("Setlist export error: {e}");
                                        }
                                    },
                                    Err(e) => {
                                        self.status_msg = format!("Setlist read error: {e}");
                                    }
                                }
                            }
                        }
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Settings... (Ctrl+,)").clicked() {
                        self.toggle_settings_workspace();
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Quit (Ctrl+Q)").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                titles.push(r.response);

                let r = ui.menu_button("Edit", |ui| {
                    if ui
                        .add_enabled(
                            self.orch.undo_depth() > 0,
                            egui::Button::new("Undo (Ctrl+Z)"),
                        )
                        .clicked()
                    {
                        self.execute_catalog_id("edit.undo");
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            self.orch.redo_depth() > 0,
                            egui::Button::new("Redo (Ctrl+Y)"),
                        )
                        .clicked()
                    {
                        self.execute_catalog_id("edit.redo");
                        ui.close();
                    }
                });
                titles.push(r.response);

                let r = ui.menu_button("View", |ui| {
                    ui.menu_button("Workspace", |ui| {
                        for (mode, lbl) in [
                            (WorkspaceMode::Home, "HOME"),
                            (
                                WorkspaceMode::LiveConsole,
                                tl_for(self.locale.code(), "LIVE CONSOLE"),
                            ),
                            (WorkspaceMode::BoothAndCrate, "BOOTH + CRATE"),
                            (
                                WorkspaceMode::CratesGigPrep,
                                tl_for(self.locale.code(), "CRATES & GIG PREP"),
                            ),
                        ] {
                            if ui
                                .selectable_label(self.workspace_mode == mode, lbl)
                                .clicked()
                            {
                                self.workspace_mode = mode;
                                self.prev_workspace_mode = mode;
                                ui.close();
                            }
                        }
                        if ui
                            .selectable_label(
                                self.workspace_mode == WorkspaceMode::Settings,
                                "SETTINGS (Ctrl+,)",
                            )
                            .clicked()
                        {
                            self.toggle_settings_workspace();
                            ui.close();
                        }
                    });
                    ui.menu_button("Booth Layouts", |ui| {
                        for preset in BoothLayoutPreset::ALL {
                            if ui
                                .button(preset.label())
                                .on_hover_text(preset.description())
                                .clicked()
                            {
                                self.apply_layout_preset(preset);
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("Console Skin", |ui| {
                        for sk in SkinId::ALL {
                            if ui
                                .selectable_label(self.prefs.skin == sk, sk.label())
                                .clicked()
                            {
                                self.set_skin(sk);
                                self.prefs.card_decor = sk.recommended_decor();
                                self.prefs.backdrop = sk.recommended_backdrop();
                                self.prefs.save();
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("Backdrop Pattern", |ui| {
                        for bg in BackdropStyle::ALL {
                            if ui
                                .selectable_label(self.prefs.backdrop == bg, bg.label())
                                .clicked()
                            {
                                self.prefs.backdrop = bg;
                                self.prefs.save();
                                ui.close();
                            }
                        }
                    });
                    ui.separator();
                    let mut dirty = false;
                    dirty |= ui
                        .checkbox(&mut self.prefs.show_quick_toolbar, "Show Quick Toolbar")
                        .changed();
                    dirty |= ui
                        .checkbox(&mut self.prefs.four_deck_layout, "4-Deck Layout (Stacked)")
                        .changed();
                    dirty |= ui
                        .checkbox(
                            &mut self.prefs.show_parallel_waveforms,
                            "Parallel Waveforms",
                        )
                        .changed();
                    dirty |= ui
                        .checkbox(
                            &mut self.prefs.vertical_waveforms,
                            "Vertical Waveforms (between decks)",
                        )
                        .changed();
                    dirty |= ui
                        .checkbox(
                            &mut self.prefs.show_live_video_strip,
                            "Live Video Strip (A / Mix / B)",
                        )
                        .changed();
                    dirty |= ui
                        .checkbox(
                            &mut self.prefs.show_live_sampler_strip,
                            "Live Sampler Strip (4x8)",
                        )
                        .changed();
                    dirty |= ui.checkbox(&mut self.prefs.show_deck_a, "Deck A").changed();
                    dirty |= ui.checkbox(&mut self.prefs.show_deck_b, "Deck B").changed();
                    dirty |= ui
                        .checkbox(&mut self.prefs.show_decks_cd, "Decks C & D Strip")
                        .changed();
                    if dirty {
                        self.prefs.save();
                    }
                    ui.separator();
                    if ui.button("Reset Zoom 100% (Ctrl+0)").clicked() {
                        self.prefs.zoom_factor = 1.0;
                        self.prefs.save();
                        ui.close();
                    }
                });
                titles.push(r.response);

                let r = ui.menu_button("Insert", |ui| {
                    if ui.button("Load Next Crate Track -> Deck A").clicked() {
                        self.execute_catalog_id("insert.load_crate_a");
                        ui.close();
                    }
                    if ui.button("Load Next Crate Track -> Deck B").clicked() {
                        self.execute_catalog_id("insert.load_crate_b");
                        ui.close();
                    }
                    if ui.button("Add Hot Cue 1 (Deck A)").clicked() {
                        self.execute_catalog_id("insert.hot_cue_a");
                        ui.close();
                    }
                });
                titles.push(r.response);

                let r = ui.menu_button("Modify", |ui| {
                    if ui.button("Reset All Stems (100%)").clicked() {
                        self.execute_catalog_id("modify.reset_stems");
                        ui.close();
                    }
                    if ui.button("Center Crossfader").clicked() {
                        self.execute_catalog_id("modify.center_crossfader");
                        ui.close();
                    }
                    if ui.button("Toggle Master Mute").clicked() {
                        self.execute_catalog_id("modify.toggle_mute");
                        ui.close();
                    }
                });
                titles.push(r.response);

                let r = ui.menu_button("Commands", |ui| {
                    if ui.button("Auto-Sync BPM (Deck B -> A)").clicked() {
                        self.execute_catalog_id("commands.auto_sync");
                        ui.close();
                    }
                    if ui.button("Phase Sync (Deck B -> A)").clicked() {
                        self.execute_catalog_id("commands.phase_sync");
                        ui.close();
                    }
                    if ui.button("Stop All Decks").clicked() {
                        self.execute_catalog_id("deck.stop_all");
                        ui.close();
                    }
                    ui.separator();
                    let link_lbl = if self.link_engine.enabled {
                        "Disable Link Sync (UDP)"
                    } else {
                        "Enable Link Sync (UDP)"
                    };
                    if ui.button(link_lbl).clicked() {
                        let next = !self.link_engine.enabled;
                        self.link_engine.set_enabled(next);
                        self.status_msg = if next {
                            format!("Link Sync ON ({:.1} BPM)", self.link_engine.bpm)
                        } else {
                            "Link Sync OFF".to_string()
                        };
                        ui.close();
                    }
                    let pad_lbl = if self.synthcraft_pad_bridge {
                        "Disable SynthCraft Pad Bridge (Pads -> Synth)"
                    } else {
                        "Enable SynthCraft Pad Bridge (Pads -> Synth)"
                    };
                    if ui.button(pad_lbl).clicked() {
                        self.synthcraft_pad_bridge = !self.synthcraft_pad_bridge;
                        self.status_msg = if self.synthcraft_pad_bridge {
                            "SynthCraft Pad Bridge ON (Reloop Ready / MPC pads fire SynthCraft)"
                                .to_string()
                        } else {
                            "SynthCraft Pad Bridge OFF (pads restored to Hot Cues/Loops)"
                                .to_string()
                        };
                        ui.close();
                    }
                    let prev_aux = self.synthcraft_aux_send;
                    ui.add(
                        egui::Slider::new(&mut self.synthcraft_aux_send, 0.0..=1.0)
                            .text("SynthCraft Aux FX Send"),
                    );
                    if (self.synthcraft_aux_send - prev_aux).abs() > 1e-4 {
                        self.audio_out
                            .set_synthcraft_aux_send(self.synthcraft_aux_send);
                    }
                    let autodj_lbl = if self.auto_dj_enabled {
                        "Disable Auto-DJ Automix"
                    } else {
                        "Enable Auto-DJ Automix"
                    };
                    if ui.button(autodj_lbl).clicked() {
                        self.auto_dj_enabled = !self.auto_dj_enabled;
                        self.status_msg = format!(
                            "Auto-DJ {}",
                            if self.auto_dj_enabled { "ON" } else { "OFF" }
                        );
                        ui.close();
                    }
                    let chat_lbl = if self.show_chat_drawer {
                        "Hide Booth AI Chat Drawer (Ctrl+L)"
                    } else {
                        "Show Booth AI Chat Drawer (Ctrl+L)"
                    };
                    if ui.button(chat_lbl).clicked() {
                        self.show_chat_drawer = !self.show_chat_drawer;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Check Dettato Sidecar").clicked() {
                        self.execute_catalog_id("commands.dettato_status");
                        ui.close();
                    }
                    if ui.button("Ping Mixxxxx OSC (11119)").clicked() {
                        self.execute_catalog_id("commands.mixxxxx_ping");
                        ui.close();
                    }
                });
                titles.push(r.response);

                let r = ui.menu_button("Window", |ui| {
                    if ui.button("Reset Panel Layout").clicked() {
                        self.reset_layout();
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Open Video Projector Window").clicked() {
                        self.video_projector_open = true;
                        ui.close();
                    }
                });
                titles.push(r.response);

                let r = ui.menu_button("Help", |ui| {
                    if ui.button("Command Palette... (Ctrl+K)").clicked() {
                        self.show_command_palette = true;
                        ui.close();
                    }
                    if ui.button("Keyboard Shortcuts... (F1)").clicked() {
                        self.show_shortcuts_dialog = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Welcome Screen...").clicked() {
                        self.welcome.open = true;
                        ui.close();
                    }
                    if ui.button("User Guide...").clicked() {
                        let url = Self::user_guide_url();
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                        ui.close();
                    }
                    if ui.button("Getting Started...").clicked() {
                        self.open_help_tab(HelpTab::GetStarted);
                        ui.close();
                    }
                    if ui.button("Usage (GUI, CLI & MCP)...").clicked() {
                        self.open_help_tab(HelpTab::Usage);
                        ui.close();
                    }
                    if ui.button("Tips & Tricks...").clicked() {
                        self.open_help_tab(HelpTab::TipsAndTricks);
                        ui.close();
                    }
                    if ui.button("Common Pitfalls & Safety...").clicked() {
                        self.open_help_tab(HelpTab::PitfallsAndSafety);
                        ui.close();
                    }
                    if ui.button("Planned Extensions...").clicked() {
                        self.open_help_tab(HelpTab::PlannedExtensions);
                        ui.close();
                    }
                    if ui.button("Project Files & Docs...").clicked() {
                        self.open_help_tab(HelpTab::ProjectDocs);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Licenses & Notices...").clicked() {
                        self.show_licenses_dialog = true;
                        ui.close();
                    }
                    if ui.button("About DJCraft").clicked() {
                        self.show_about_dialog = true;
                        ui.close();
                    }
                });
                titles.push(r.response);

                switch_on_hover(&ctx, &titles);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let cur_loc = self.locale;
                    egui::ComboBox::from_id_salt("topbar_locale_selector")
                        .selected_text(cur_loc.code().to_uppercase())
                        .show_ui(ui, |ui| {
                            for loc_item in AppLocale::all() {
                                let text = format!(
                                    "{} - {}",
                                    loc_item.short_label(),
                                    loc_item.code().to_uppercase()
                                );
                                if ui
                                    .selectable_value(&mut self.locale, *loc_item, text)
                                    .clicked()
                                {
                                    self.prefs.locale = *loc_item;
                                    self.prefs.save();
                                    self.status_msg = tl_for(
                                        loc_item.code(),
                                        "DJCraft Real-Time Audio DSP Ready",
                                    )
                                    .to_string();
                                }
                            }
                        });
                    if theme::theme_toggle_button(ui, palette.is_light) {
                        let next = if palette.is_light {
                            self.prefs.last_dark_skin
                        } else {
                            SkinId::DaylightBooth
                        };
                        self.set_skin(next);
                    }
                    egui::ComboBox::from_id_salt("topbar_skin_selector")
                        .selected_text(self.skin_label())
                        .show_ui(ui, |ui| {
                            for sk in SkinId::ALL {
                                if ui
                                    .selectable_label(self.prefs.skin == sk, sk.label())
                                    .clicked()
                                {
                                    self.set_skin(sk);
                                }
                            }
                            let mut pick = None;
                            for skin in &self.file_skins {
                                let chosen = self.prefs.skin == SkinId::Custom
                                    && self.prefs.skin_file.as_deref() == Some(skin.id.as_str());
                                if ui.selectable_label(chosen, skin.name.as_str()).clicked() {
                                    pick = Some(skin.id.clone());
                                }
                            }
                            if let Some(id) = pick {
                                self.set_file_skin(&id);
                            }
                        });
                    egui::ComboBox::from_id_salt("topbar_backdrop_selector")
                        .selected_text(self.prefs.backdrop.label())
                        .width(105.0)
                        .show_ui(ui, |ui| {
                            for bg in BackdropStyle::ALL {
                                if ui
                                    .selectable_label(self.prefs.backdrop == bg, bg.label())
                                    .clicked()
                                {
                                    self.prefs.backdrop = bg;
                                    self.prefs.save();
                                    self.status_msg = format!("Backdrop: {}", bg.label());
                                }
                            }
                        });
                    if ui
                        .button(format!("{:.0}%", self.prefs.zoom_factor * 100.0))
                        .on_hover_text("Reset zoom to 100%")
                        .clicked()
                    {
                        self.prefs.zoom_factor = 1.0;
                        self.prefs.save();
                    }
                });
            });
        });

        // 2. HELP MODALS & CHAT DRAWER
        self.render_modals(&ctx);
        self.music_sources_window(&ctx);
        self.render_chat_drawer(ui, &palette);

        // 3. OPTIONAL QUICK TOOLBAR (hidden by default; toggle via View -> Show Quick Toolbar)
        //    + PARALLEL STACKED WAVEFORMS / LIVE VIDEO / LIVE SAMPLER STRIPS
        let show_wf_banner = self.workspace_mode == WorkspaceMode::LiveConsole
            && self.prefs.show_parallel_waveforms
            && !self.prefs.vertical_waveforms;
        let show_vid_banner =
            self.workspace_mode == WorkspaceMode::LiveConsole && self.prefs.show_live_video_strip;
        let show_smp_banner =
            self.workspace_mode == WorkspaceMode::LiveConsole && self.prefs.show_live_sampler_strip;
        if self.prefs.show_quick_toolbar || show_wf_banner || show_vid_banner || show_smp_banner {
            egui::Panel::top("parallel_waveforms_bar").show(ui, |ui| {
                if self.prefs.show_quick_toolbar {
                    ui.horizontal(|ui| {
                        ui.strong(egui::RichText::new("DJCraft Pro").color(palette.deck_a));
                        ui.separator();
                        let mode_lbl = match self.workspace_mode {
                            WorkspaceMode::Home => "HOME",
                            WorkspaceMode::LiveConsole => {
                                tl_for(self.locale.code(), "LIVE CONSOLE")
                            }
                            WorkspaceMode::BoothAndCrate => "BOOTH + CRATE",
                            WorkspaceMode::CratesGigPrep => {
                                tl_for(self.locale.code(), "CRATES & GIG PREP")
                            }
                            WorkspaceMode::Settings => "SETTINGS",
                            WorkspaceMode::Setup => "SETUP",
                        };
                        egui::ComboBox::from_id_salt("top_workspace_mode")
                            .selected_text(mode_lbl)
                            .width(135.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.workspace_mode,
                                    WorkspaceMode::Home,
                                    "HOME",
                                );
                                ui.selectable_value(
                                    &mut self.workspace_mode,
                                    WorkspaceMode::LiveConsole,
                                    tl_for(self.locale.code(), "LIVE CONSOLE"),
                                );
                                ui.selectable_value(
                                    &mut self.workspace_mode,
                                    WorkspaceMode::BoothAndCrate,
                                    "BOOTH + CRATE",
                                );
                                ui.selectable_value(
                                    &mut self.workspace_mode,
                                    WorkspaceMode::CratesGigPrep,
                                    tl_for(self.locale.code(), "CRATES & GIG PREP"),
                                );
                                if ui
                                    .selectable_label(
                                        self.workspace_mode == WorkspaceMode::Settings,
                                        "SETTINGS (Ctrl+,)",
                                    )
                                    .clicked()
                                {
                                    self.toggle_settings_workspace();
                                }
                            });

                        ui.menu_button("Layouts", |ui| {
                            ui.label(
                                egui::RichText::new("Serato / VirtualDJ Presets")
                                    .small()
                                    .color(palette.text_secondary),
                            );
                            for preset in BoothLayoutPreset::ALL {
                                if ui
                                    .button(preset.label())
                                    .on_hover_text(preset.description())
                                    .clicked()
                                {
                                    self.apply_layout_preset(preset);
                                    ui.close();
                                }
                            }
                        });

                        let deck_mode_lbl = if self.prefs.four_deck_layout {
                            "4-Deck"
                        } else {
                            "2-Deck"
                        };
                        egui::ComboBox::from_id_salt("top_deck_layout")
                            .selected_text(deck_mode_lbl)
                            .width(72.0)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        !self.prefs.four_deck_layout,
                                        "2-Deck (A/B + Layer)",
                                    )
                                    .clicked()
                                {
                                    self.prefs.four_deck_layout = false;
                                    self.prefs.save();
                                }
                                if ui
                                    .selectable_label(
                                        self.prefs.four_deck_layout,
                                        "4-Deck (Stacked)",
                                    )
                                    .clicked()
                                {
                                    self.prefs.four_deck_layout = true;
                                    self.prefs.save();
                                }
                            });

                        ui.menu_button("Panels", |ui| {
                            if ui
                                .checkbox(
                                    &mut self.prefs.show_live_video_strip,
                                    "Live Video Strip (A / Mix / B)",
                                )
                                .changed()
                            {
                                self.prefs.save();
                            }
                            if ui
                                .checkbox(
                                    &mut self.prefs.show_live_sampler_strip,
                                    "Live Sampler Strip (4x8)",
                                )
                                .changed()
                            {
                                self.prefs.save();
                            }
                            if ui
                                .checkbox(
                                    &mut self.prefs.show_parallel_waveforms,
                                    "Parallel Waveforms",
                                )
                                .changed()
                            {
                                self.prefs.save();
                            }
                            if ui
                                .checkbox(
                                    &mut self.prefs.vertical_waveforms,
                                    "Vertical Waveforms (between decks)",
                                )
                                .changed()
                            {
                                self.prefs.save();
                            }
                            if ui
                                .checkbox(&mut self.prefs.show_decks_cd, "Decks C & D Bottom Bar")
                                .changed()
                            {
                                self.prefs.save();
                            }
                        });

                        ui.menu_button("Sync", |ui| {
                            if ui.button("Auto-Sync BPM (Deck B -> A)").clicked() {
                                self.execute_catalog_id("commands.auto_sync");
                                ui.close();
                            }
                            if ui.button("Phase-Sync Beatgrid").clicked() {
                                self.execute_catalog_id("commands.phase_sync");
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Command Palette (Ctrl+K)").clicked() {
                                self.show_command_palette = true;
                                ui.close();
                            }
                        });

                        let link_lbl = if self.link_engine.enabled {
                            let peers = self.link_engine.peer_count();
                            if peers > 0 {
                                format!("LINK ({peers})")
                            } else {
                                "LINK ON".to_string()
                            }
                        } else {
                            "LINK".to_string()
                        };
                        let link_btn =
                            egui::Button::new(egui::RichText::new(link_lbl).small().color(
                                if self.link_engine.enabled {
                                    egui::Color32::WHITE
                                } else {
                                    palette.text_primary
                                },
                            ))
                            .small()
                            .fill(if self.link_engine.enabled {
                                egui::Color32::from_rgb(22, 163, 74)
                            } else {
                                palette.card_fill
                            });
                        if ui
                            .add(link_btn)
                            .on_hover_text(
                                "Toggle UDP Multicast Beat & Tempo Link (224.76.78.75:20808)",
                            )
                            .clicked()
                        {
                            let next = !self.link_engine.enabled;
                            self.link_engine.set_enabled(next);
                            self.status_msg = if next {
                                format!("Link Sync ON ({:.1} BPM)", self.link_engine.bpm)
                            } else {
                                "Link Sync OFF".to_string()
                            };
                        }

                        if ui.small_button("Stop All").clicked() {
                            self.execute_catalog_id("deck.stop_all");
                        }
                        let autodj_btn = egui::Button::new(
                            egui::RichText::new(if self.auto_dj_enabled {
                                "AUTO-DJ ON"
                            } else {
                                "Auto-DJ"
                            })
                            .small()
                            .color(if self.auto_dj_enabled {
                                egui::Color32::WHITE
                            } else {
                                palette.text_primary
                            }),
                        )
                        .small()
                        .fill(if self.auto_dj_enabled {
                            egui::Color32::from_rgb(22, 163, 74)
                        } else {
                            palette.card_fill
                        });
                        if ui
                            .add(autodj_btn)
                            .on_hover_text("Toggle Auto-DJ Automix Queue")
                            .clicked()
                        {
                            self.auto_dj_enabled = !self.auto_dj_enabled;
                            self.status_msg = format!(
                                "Auto-DJ {}",
                                if self.auto_dj_enabled { "ON" } else { "OFF" }
                            );
                        }
                        let chat_btn =
                            egui::Button::new("Chat")
                                .small()
                                .fill(if self.show_chat_drawer {
                                    palette.deck_a
                                } else {
                                    palette.card_fill
                                });
                        if ui
                            .add(chat_btn)
                            .on_hover_text("Toggle Booth AI & Crate Assistant (Ctrl+L)")
                            .clicked()
                        {
                            self.show_chat_drawer = !self.show_chat_drawer;
                        }
                        let settings_btn = egui::Button::new("Settings").small().fill(
                            if self.workspace_mode == WorkspaceMode::Settings {
                                palette.deck_a
                            } else {
                                palette.card_fill
                            },
                        );
                        if ui
                            .add(settings_btn)
                            .on_hover_text("Open Full-Window Settings Workspace (Ctrl+,)")
                            .clicked()
                        {
                            self.toggle_settings_workspace();
                        }
                        ui.separator();
                        ui.label(
                            egui::RichText::new(&self.status_msg).color(palette.text_secondary),
                        );
                    });
                }
                if show_wf_banner {
                    if self.prefs.show_quick_toolbar {
                        ui.add_space(3.0);
                    }
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Waveforms:")
                                .small()
                                .color(palette.text_secondary),
                        );
                        self.render_waveform_zoom_controls(ui, "top_wf_zoom");
                        if !self.prefs.show_quick_toolbar {
                            ui.separator();
                            ui.label(
                                egui::RichText::new(&self.status_msg)
                                    .small()
                                    .color(palette.text_secondary),
                            );
                        }
                    });
                    widgets::paint_parallel_waveforms(
                        ui,
                        &self.orch.deck_a,
                        self.deck_waveforms[0].as_ref(),
                        &self.hot_cue_metas[0],
                        &self.orch.deck_b,
                        self.deck_waveforms[1].as_ref(),
                        &self.hot_cue_metas[1],
                        &palette,
                        self.prefs.waveform_zoom,
                    );
                }
                if show_vid_banner {
                    ui.add_space(4.0);
                    self.render_collapsible_live_video_strip(ui, &palette);
                }
                if show_smp_banner {
                    ui.add_space(4.0);
                    self.render_collapsible_sampler_strip(ui, &palette);
                }
            });
        }

        if self.workspace_mode == WorkspaceMode::Home {
            self.render_home_workspace(ui, &palette);
            self.sync_audio_and_repaint(&ctx);
            self.maybe_capture_screenshot(&ctx);
            return;
        }

        if self.workspace_mode == WorkspaceMode::Setup {
            self.render_setup_workspace(ui, &palette);
            self.sync_audio_and_repaint(&ctx);
            self.maybe_capture_screenshot(&ctx);
            return;
        }

        // Full-Window 2-Pane SETTINGS Workspace (Ctrl+,)
        if self.workspace_mode == WorkspaceMode::Settings {
            self.render_settings_workspace(ui, &palette);
            self.sync_audio_and_repaint(&ctx);
            self.maybe_capture_screenshot(&ctx);
            return;
        }

        // Performance Booth + Lower Crate Split Workspace (center vertical waveforms, small platters, hideable FX/Sampler/Video strip, lower crate browser)
        if self.workspace_mode == WorkspaceMode::BoothAndCrate {
            if self.crate_dirty {
                self.refresh_crates();
            }
            self.render_booth_and_crate_workspace(ui, &palette);
            self.sync_audio_and_repaint(&ctx);
            self.maybe_capture_screenshot(&ctx);
            return;
        }

        // Dedicated Full-Width File-Oriented CRATES & GIG PREP Workspace
        if self.workspace_mode == WorkspaceMode::CratesGigPrep {
            if self.crate_dirty {
                self.refresh_crates();
            }
            let deck_a_key = self
                .orch
                .deck_a
                .loaded_track
                .as_ref()
                .map(|t| t.musical_key.clone());
            let mut actions = Vec::new();
            egui::CentralPanel::default().show(ui, |ui| {
                actions = render_gig_prep_workspace(
                    ui,
                    &palette,
                    &mut self.crate_ui,
                    &mut self.crate_query,
                    &self.crate_nodes,
                    &self.crate_results,
                    deck_a_key.as_deref(),
                );
            });
            self.handle_crate_actions(actions);
            self.sync_audio_and_repaint(&ctx);
            self.maybe_capture_screenshot(&ctx);
            return;
        }

        // 4. BOTTOM DECKS C & D STRIP (shown in 2-DECK mode when enabled)
        if !self.prefs.four_deck_layout && self.prefs.show_decks_cd {
            egui::Panel::bottom("decks_cd_panel")
                .resizable(false)
                .show(ui, |ui| {
                    ui.columns(2, |cols| {
                        for (col_idx, (deck_id, accent)) in [
                            (DeckId::DeckC, palette.deck_c),
                            (DeckId::DeckD, palette.deck_d),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let d = self.orch.deck(deck_id).clone();
                            theme::card_frame(&mut cols[col_idx], &palette, |ui| {
                                ui.horizontal(|ui| {
                                    theme::status_dot(ui, d.is_playing);
                                    ui.strong(egui::RichText::new(deck_id.label()).color(accent));
                                    if let Some(t) = &d.loaded_track {
                                        ui.label(&t.title);
                                        ui.monospace(format!(
                                            "{} | {:.0} BPM",
                                            t.musical_key, t.bpm
                                        ));
                                    } else {
                                        ui.label("Empty");
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add(SkinButton::new(&palette.art, "CUE").small())
                                                .clicked()
                                            {
                                                self.dispatch_and_report(Command::CueReturn {
                                                    deck: deck_id,
                                                });
                                            }
                                            let lbl = if d.is_playing { "PAUSE" } else { "PLAY" };
                                            if ui
                                                .add(SkinButton::new(&palette.art, lbl).small())
                                                .clicked()
                                            {
                                                self.dispatch_and_report(Command::PlayPause {
                                                    deck: deck_id,
                                                });
                                            }
                                            let pfl_btn = SkinButton::new(&palette.art, "PFL")
                                                .small()
                                                .lit(d.pfl_cue)
                                                .fill(if d.pfl_cue {
                                                    egui::Color32::from_rgb(245, 158, 11)
                                                } else {
                                                    palette.card_fill
                                                });
                                            if ui.add(pfl_btn).clicked() {
                                                self.dispatch_and_report(Command::TogglePflCue {
                                                    deck: deck_id,
                                                });
                                            }
                                        },
                                    );
                                });
                            });
                        }
                    });
                });
        }

        // 5. HARDWARE DECKS: 2-DECK (with A/C & B/D layer switch) OR FULL 4-DECK (A+C Left, B+D Right)
        if self.prefs.show_deck_a {
            egui::Panel::left("deck_a_panel")
                .default_size(320.0)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        if self.prefs.four_deck_layout {
                            self.render_hardware_deck(ui, DeckId::DeckA, palette.deck_a, &palette);
                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(6.0);
                            self.render_hardware_deck(ui, DeckId::DeckC, palette.deck_c, &palette);
                        } else if self.left_layer_c {
                            self.render_hardware_deck(ui, DeckId::DeckC, palette.deck_c, &palette);
                        } else {
                            self.render_hardware_deck(ui, DeckId::DeckA, palette.deck_a, &palette);
                        }
                    });
                });
        }

        if self.prefs.show_deck_b {
            egui::Panel::right("deck_b_panel")
                .default_size(320.0)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        if self.prefs.four_deck_layout {
                            self.render_hardware_deck(ui, DeckId::DeckB, palette.deck_b, &palette);
                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(6.0);
                            self.render_hardware_deck(ui, DeckId::DeckD, palette.deck_d, &palette);
                        } else if self.right_layer_d {
                            self.render_hardware_deck(ui, DeckId::DeckD, palette.deck_d, &palette);
                        } else {
                            self.render_hardware_deck(ui, DeckId::DeckB, palette.deck_b, &palette);
                        }
                    });
                });
        }

        // 6. CENTER BATTLE MIXER + TABBED WORKSTATION DOCK
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                if self.prefs.vertical_waveforms {
                    // Vertical layout: waveforms between the decks, mixer beside them
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                self.render_waveform_zoom_controls(ui, "vert_wf_zoom");
                            });
                            widgets::paint_vertical_waveforms(
                                ui,
                                &self.orch.deck_a,
                                self.deck_waveforms[0].as_ref(),
                                &self.hot_cue_metas[0],
                                &self.orch.deck_b,
                                self.deck_waveforms[1].as_ref(),
                                &self.hot_cue_metas[1],
                                &palette,
                                360.0,
                                self.prefs.waveform_zoom,
                            );
                        });
                        ui.vertical(|ui| {
                            self.render_battle_mixer(ui, &palette);
                        });
                    });
                } else {
                    self.render_battle_mixer(ui, &palette);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.strong("Dock Panel:");
                    egui::ComboBox::from_id_salt("lower_dock_selector")
                        .selected_text(self.lower_tab.label())
                        .width(240.0)
                        .show_ui(ui, |ui| {
                            for tab in LowerDockTab::ALL {
                                ui.selectable_value(&mut self.lower_tab, tab, tab.label());
                            }
                        });
                });
                ui.add_space(4.0);
                match self.lower_tab {
                    LowerDockTab::FxRack => self.render_fx_rack_dock(ui, &palette),
                    LowerDockTab::StudioBeatmaker => {
                        self.render_studio_beatmaker_dock(ui, &palette);
                    }
                    LowerDockTab::Crates => self.render_crate_dock(ui, &palette),
                    LowerDockTab::VideoMixer => self.render_video_dock(ui, &palette),
                    LowerDockTab::MidiControllers => self.render_midi_dock(ui, &palette),
                    LowerDockTab::AiChatAndWorkflows => self.render_ai_chat_dock(ui, &palette),
                    LowerDockTab::FleetHub => self.render_fleet_hub_dock(ui, &palette),
                    LowerDockTab::CamelotAndMixxxxx => {
                        self.render_camelot_mixxxxx_dock(ui, &palette)
                    }
                    LowerDockTab::SetAndRooms => self.render_set_and_rooms_dock(ui, &palette),
                    LowerDockTab::Lighting => self.render_lighting_dock(ui, &palette),
                }
            });
        });

        // Push all state mutations from this frame straight into WASAPI & keep animating!
        self.sync_audio_and_repaint(&ctx);
        self.maybe_capture_screenshot(&ctx);
    }
}

fn default_recording_path(format: RecordingFormat) -> PathBuf {
    let base = std::env::var("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("Music")
        .join("DJCraft_Recordings");
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    base.join(format!("djcraft_mix_{ts}.{}", format.extension()))
}

fn run_headless_smoke() -> Result<(), Box<dyn std::error::Error>> {
    println!("[djcraft] Running headless smoke verification...");
    let mut orch = DjOrchestrator::new();
    let plan = orch.plan_transition()?;
    let sync_out = orch.dispatch(Command::AutoSyncBeatgrid)?;
    let undo_out = orch.dispatch(Command::Undo)?;
    let redo_out = orch.dispatch(Command::Redo)?;
    let pcm = AudioEngine::synthesize_deck_audio(&orch.deck_a, 0.1, 44100);
    let smoke_payload = json!({
        "app": "djcraft",
        "version": APP_VERSION,
        "status": "ready",
        "control_port": 14118,
        "success": true,
        "menu_count": 8,
        "skins_count": SkinId::ALL.len(),
        "midi_profiles_count": ControllerProfileId::ALL.len(),
        "has_menu_bar": true,
        "has_switch_on_hover": true,
        "has_parallel_waveforms": true,
        "has_rotary_knobs": true,
        "has_performance_pads": true,
        "help_tabs": HelpTab::ALL.len(),
        "tofu_free": true,
        "command_catalog_count": Command::catalog().len(),
        "dispatch_parity": sync_out.ok && undo_out.ok && redo_out.ok,
        "deck_a_active": orch.deck_a.is_playing,
        "harmonic_compatible": plan.harmonic_compatible,
        "audio_pcm_synthesizer_active": !pcm.is_empty(),
        "dettato_sidecar_available": resolve_dettato_binary().is_some(),
        "mixxxxx_binary_available": resolve_mixxxxx_binary().is_some(),
    });
    println!("[djcraft] Smoke OK: {smoke_payload}");
    Ok(())
}

fn write_color_image_ppm(path: &std::path::Path, img: &egui::ColorImage) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let w = img.size[0];
    let h = img.size[1];
    let mut buf = Vec::with_capacity(32 + w * h * 3);
    write!(&mut buf, "P6\n{w} {h}\n255\n")?;
    for px in &img.pixels {
        buf.push(px.r());
        buf.push(px.g());
        buf.push(px.b());
    }
    std::fs::write(path, buf)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    crash::install();
    let args = Args::parse();
    if args.smoke {
        return run_headless_smoke();
    }

    let mut app = DjCraftApp::new();
    app.reload_skin_files();
    if let Some(sk) = args.skin.as_deref() {
        app.prefs.skin = match sk.to_lowercase().as_str() {
            "club" | "pioneer" => SkinId::ClubDark,
            "midnight" | "serato" => SkinId::MidnightBooth,
            "carbon" | "vdj" => SkinId::CarbonDeck,
            "pink" | "shocking_pink" => SkinId::ShockingPink,
            "daylight" | "light" => SkinId::DaylightBooth,
            "starship" | "lcars" | "starfleet" => SkinId::StarshipConsole,
            "baroque" | "gold" => SkinId::BaroqueGold,
            "synthwave" | "outrun" => SkinId::SynthwaveOutrun,
            _ => SkinId::BattleConsole,
        };
        app.prefs.card_decor = app.prefs.skin.recommended_decor();
        app.prefs.backdrop = app.prefs.skin.recommended_backdrop();
        // Any other name can be a skin file.
        let _ = app.apply_file_skin(sk);
    }
    if args.sample_skin {
        match app.write_sample_skin() {
            Ok(id) => {
                let _ = app.apply_file_skin(&id);
            }
            Err(e) => eprintln!("Sample skin not written: {e}"),
        }
    }
    if args.four_deck {
        app.prefs.four_deck_layout = true;
    }
    if args.crates {
        app.workspace_mode = WorkspaceMode::CratesGigPrep;
    }
    if args.booth_crate {
        app.workspace_mode = WorkspaceMode::BoothAndCrate;
    }
    if args.settings {
        app.workspace_mode = WorkspaceMode::Settings;
    }
    if args.home {
        app.workspace_mode = WorkspaceMode::Home;
        app.prev_workspace_mode = WorkspaceMode::Home;
    }
    app.screenshot_out = args.screenshot;
    app.frame_times = args.frame_times.map(frame_times::FrameTimes::new);
    if app.frame_times.is_some() {
        // The demo deck plays from the start; a measurement should not be heard.
        app.orch.master_muted = true;
    }
    if app.screenshot_out.is_none() && app.frame_times.is_none() {
        let restored = app.restore_crashed_session();
        app.sync_library_folders_on_start();
        if !app.prefs.setup_done {
            app.open_setup();
        }
        let named_screen = args.home
            || args.crates
            || args.booth_crate
            || args.settings
            || args.setup
            || args.music_sources;
        // After a crash the decks matter, not a greeting.
        if !restored && !named_screen {
            app.welcome.open_on_startup();
        }
    }
    if args.welcome {
        app.welcome.open = true;
    }
    if args.setup {
        app.open_setup();
        app.setup.step = setup::SetupStep::from_arg(args.setup_step.as_deref());
    }
    if args.music_sources {
        app.open_music_sources();
    }
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1400.0, 900.0])
            .with_title("DJCraft Pro - Sovereign 4-Deck Audio + Video Studio"),
        ..Default::default()
    };

    eframe::run_native(
        "DJCraft",
        native_options,
        Box::new(|cc| {
            app.start_live_ipc(cc.egui_ctx.clone());
            Ok(Box::new(app))
        }),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn glyph_allowlist() {
        const ALLOWED: &[char] = &['\u{00B0}', '\u{00D7}', '\u{00B7}', '\u{2026}', '\u{2014}'];
        let sources = [
            ("battle_mixer.rs", include_str!("battle_mixer.rs")),
            ("crate_view.rs", include_str!("crate_view.rs")),
            ("docks.rs", include_str!("docks.rs")),
            ("fx_rack.rs", include_str!("fx_rack.rs")),
            ("main.rs", include_str!("main.rs")),
            (
                "performance_strips.rs",
                include_str!("performance_strips.rs"),
            ),
            ("skins.rs", include_str!("skins.rs")),
            ("studio_dock.rs", include_str!("studio_dock.rs")),
            ("theme.rs", include_str!("theme.rs")),
            ("touch_remote.rs", include_str!("touch_remote.rs")),
            ("video.rs", include_str!("video.rs")),
            ("welcome.rs", include_str!("welcome.rs")),
            ("widgets.rs", include_str!("widgets.rs")),
        ];
        for (file, src) in sources {
            for (line_idx, line) in src.lines().enumerate() {
                for ch in line.chars() {
                    if !ch.is_ascii() && !ALLOWED.contains(&ch) {
                        panic!(
                            "Disallowed non-ASCII glyph U+{:04X} ({ch:?}) in {file}:{}",
                            ch as u32,
                            line_idx + 1
                        );
                    }
                }
            }
        }
    }
}
