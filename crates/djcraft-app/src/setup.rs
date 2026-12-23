#![forbid(unsafe_code)]
//! First-run setup (`WorkspaceMode::Setup`): sound, controller, music folders and import from
//! other DJ applications, each step skippable and repeatable from Settings.
//!
//! Also owns the two background helpers setup relies on afterwards: library folder scans and
//! imports on a worker thread, and controller hot-plug.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use djcraft_core::{
    detect_dj_libraries, import_detected_library, ControllerProfileId, CrateStore, DetectedLibrary,
    MidiControllerManager, SearchRoots,
};
use eframe::egui;

use crate::skins::SkinPalette;
use crate::{theme, DjCraftApp, WorkspaceMode};

#[path = "setup_plex.rs"]
mod plex;

/// How often the list of MIDI ports is read to notice a controller being plugged or unplugged.
const HOTPLUG_INTERVAL: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SetupStep {
    #[default]
    Welcome,
    Sound,
    Controller,
    Music,
    Done,
}

impl SetupStep {
    const ALL: [Self; 5] = [
        Self::Welcome,
        Self::Sound,
        Self::Controller,
        Self::Music,
        Self::Done,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Welcome => "Welcome",
            Self::Sound => "Sound",
            Self::Controller => "Controller",
            Self::Music => "Music",
            Self::Done => "Ready",
        }
    }

    pub(crate) fn from_arg(name: Option<&str>) -> Self {
        match name.map(str::to_lowercase).as_deref() {
            Some("sound") => Self::Sound,
            Some("controller") => Self::Controller,
            Some("music") => Self::Music,
            Some("ready") | Some("done") => Self::Done,
            _ => Self::Welcome,
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    fn offset(self, by: isize) -> Self {
        let idx = (self.index() as isize + by).clamp(0, Self::ALL.len() as isize - 1);
        Self::ALL[idx as usize]
    }
}

/// Result of one background library job.
pub(crate) struct LibraryJobDone {
    summary: String,
    failed: Vec<String>,
}

#[derive(Default)]
pub(crate) struct SetupState {
    pub(crate) step: SetupStep,
    /// `None` until the Music step is first shown.
    detected: Option<Vec<DetectedLibrary>>,
    /// Detection running on a worker thread.
    detecting: Option<Receiver<Vec<DetectedLibrary>>>,
    /// Library roots already imported in this run, so the button is not offered twice.
    imported_roots: Vec<PathBuf>,
    jobs: Vec<(String, Receiver<LibraryJobDone>)>,
    /// Finished jobs, newest last.
    results: Vec<String>,
    last_port_scan: Option<Instant>,
    plex: plex::PlexPanel,
}

/// The crate a music folder is scanned into.
pub(crate) fn folder_crate_path(folder: &Path) -> String {
    let name = folder
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.replace('/', "-"))
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| folder.to_string_lossy().replace(['/', '\\', ':'], " "));
    format!("Library/{}", name.trim())
}

/// Which port to connect on its own: the one used last time, else the first with a known
/// profile. A port nobody chose and no profile matches is left alone.
pub(crate) fn pick_controller_port(ports: &[String], remembered: Option<&str>) -> Option<usize> {
    if let Some(idx) = remembered.and_then(|name| ports.iter().position(|p| p == name)) {
        return Some(idx);
    }
    ports.iter().position(|p| {
        ControllerProfileId::auto_detect_from_port_name(p) != ControllerProfileId::CustomLearn
    })
}

/// Black or white, whichever reads better on `fill`.
fn readable_on(fill: egui::Color32) -> egui::Color32 {
    let luma = 0.299 * fill.r() as f32 + 0.587 * fill.g() as f32 + 0.114 * fill.b() as f32;
    if luma > 140.0 {
        egui::Color32::BLACK
    } else {
        egui::Color32::WHITE
    }
}

/// Bold text in the skin's primary colour (egui's own strong colour is too dark on dark cards).
fn strong(ui: &mut egui::Ui, palette: &SkinPalette, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .strong()
            .color(palette.text_primary),
    );
}

fn run_library_job(
    label: String,
    job: impl FnOnce(&CrateStore) -> LibraryJobDone + Send + 'static,
) -> (String, Receiver<LibraryJobDone>) {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let done = match CrateStore::open_default() {
            Ok(store) => job(&store),
            Err(e) => LibraryJobDone {
                summary: format!("Library not available: {e}"),
                failed: Vec::new(),
            },
        };
        let _ = tx.send(done);
    });
    (label, rx)
}

impl DjCraftApp {
    pub(crate) fn open_setup(&mut self) {
        if self.workspace_mode != WorkspaceMode::Setup {
            self.prev_workspace_mode = match self.workspace_mode {
                WorkspaceMode::Settings => WorkspaceMode::LiveConsole,
                other => other,
            };
        }
        self.setup.step = SetupStep::Welcome;
        self.workspace_mode = WorkspaceMode::Setup;
    }

    fn finish_setup(&mut self) {
        self.prefs.setup_done = true;
        self.prefs.save();
        // Home shows what the setup just did: devices, controller and the library.
        self.workspace_mode = WorkspaceMode::Home;
        self.prev_workspace_mode = WorkspaceMode::Home;
        self.home.invalidate();
        self.status_msg =
            "Setup finished. Run it again from Home or Settings -> Audio.".to_string();
    }

    /// Scans `folder` into its `Library/<name>` crate on a worker thread.
    pub(crate) fn start_folder_sync(&mut self, folder: PathBuf) {
        let label = format!("Scanning {}", folder.display());
        self.setup.jobs.push(run_library_job(label, move |store| {
            let crate_path = folder_crate_path(&folder);
            let result = store
                .ensure_crate_path(&crate_path)
                .and_then(|id| store.sync_audio_folder(id, &folder));
            match result {
                Ok(added) => LibraryJobDone {
                    summary: format!("{}: {added} new track(s)", folder.display()),
                    failed: Vec::new(),
                },
                Err(e) => LibraryJobDone {
                    summary: format!("{}: scan failed", folder.display()),
                    failed: vec![e.to_string()],
                },
            }
        }));
    }

    /// Imports a detected library on a worker thread; with `dry_run` only reports what an
    /// import would do.
    fn start_library_import(&mut self, library: DetectedLibrary, dry_run: bool) {
        let app = library.app.label();
        if !dry_run {
            self.setup.imported_roots.push(library.root.clone());
        }
        let label = format!(
            "{} {app} library",
            if dry_run { "Previewing" } else { "Importing" }
        );
        self.setup.jobs.push(run_library_job(label, move |store| {
            let report = import_detected_library(store, &library, dry_run);
            let mut failed = report.failed.clone();
            for outcome in &report.databases {
                failed.extend(outcome.warnings.iter().map(|w| format!("note: {w}")));
            }
            LibraryJobDone {
                summary: format!("{app}: {}", report.summary()),
                failed,
            }
        }));
    }

    /// Rescans the saved music folders for new files. Called once at start.
    pub(crate) fn sync_library_folders_on_start(&mut self) {
        for folder in self.prefs.library_folders.clone() {
            let folder = PathBuf::from(folder);
            if folder.is_dir() {
                self.start_folder_sync(folder);
            }
        }
    }

    /// Collects finished library jobs. Called every frame.
    pub(crate) fn poll_library_jobs(&mut self) {
        if self.setup.jobs.is_empty() {
            return;
        }
        let mut finished = Vec::new();
        self.setup.jobs.retain(|(label, rx)| match rx.try_recv() {
            Ok(done) => {
                finished.push(done);
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => {
                finished.push(LibraryJobDone {
                    summary: format!("{label}: stopped unexpectedly"),
                    failed: Vec::new(),
                });
                false
            }
        });
        for done in finished {
            self.status_msg = done.summary.clone();
            self.setup.results.push(done.summary);
            for line in done.failed.into_iter().take(5) {
                self.setup.results.push(format!("  failed: {line}"));
            }
            self.crate_dirty = true;
        }
    }

    pub(crate) fn connect_controller(&mut self, port_index: usize) {
        match self.midi.connect_port(port_index) {
            Ok(name) => {
                self.status_msg = format!(
                    "Controller connected: {name} ({})",
                    self.midi.active_profile.label()
                );
                if self.prefs.midi_port.as_deref() != Some(name.as_str()) {
                    self.prefs.midi_port = Some(name);
                    self.prefs.save();
                }
            }
            Err(e) => self.status_msg = format!("Controller error: {e}"),
        }
    }

    /// Notices controllers being plugged in or pulled out. Called every frame; reads the port
    /// list every few seconds.
    pub(crate) fn tick_controller_hotplug(&mut self) {
        // A screenshot run must not grab hardware or write preferences.
        if self.screenshot_out.is_some() {
            return;
        }
        let first = self.setup.last_port_scan.is_none();
        if self
            .setup
            .last_port_scan
            .is_some_and(|t| t.elapsed() < HOTPLUG_INTERVAL)
        {
            return;
        }
        self.setup.last_port_scan = Some(Instant::now());
        let ports = MidiControllerManager::list_input_ports();
        if let Some(connected) = self.midi.connected_port.clone() {
            if !ports.contains(&connected) {
                self.midi.disconnect();
                self.status_msg = format!("Controller unplugged: {connected}");
            }
        }
        let changed = first || ports != self.midi_ports;
        self.midi_ports = ports;
        if changed && self.midi.connected_port.is_none() && self.prefs.auto_connect_controller {
            if let Some(idx) =
                pick_controller_port(&self.midi_ports, self.prefs.midi_port.as_deref())
            {
                self.connect_controller(idx);
            }
        }
    }

    pub(crate) fn render_setup_workspace(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        egui::Panel::left("setup_steps")
            .resizable(false)
            .default_size(210.0)
            .show(ui, |ui| {
                theme::card_frame(ui, palette, |ui| {
                    ui.heading(egui::RichText::new("Set up DJCraft").color(palette.text_primary));
                    ui.label(
                        egui::RichText::new("Every step can be skipped and changed later.")
                            .small()
                            .color(palette.text_secondary),
                    );
                    ui.add_space(8.0);
                    for step in SetupStep::ALL {
                        let selected = self.setup.step == step;
                        let text = format!("{}  {}", step.index() + 1, step.label());
                        let button = egui::Button::new(egui::RichText::new(text).strong().color(
                            if selected {
                                readable_on(palette.deck_a)
                            } else {
                                palette.text_primary
                            },
                        ))
                        .min_size(egui::vec2(ui.available_width(), 30.0))
                        .fill(if selected {
                            palette.deck_a
                        } else {
                            palette.chassis
                        });
                        if ui.add(button).clicked() {
                            self.setup.step = step;
                        }
                    }
                });
            });

        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                theme::card_frame(ui, palette, |ui| {
                    ui.set_min_width(ui.available_width().min(760.0));
                    match self.setup.step {
                        SetupStep::Welcome => self.setup_welcome(ui, palette),
                        SetupStep::Sound => self.setup_sound(ui, palette),
                        SetupStep::Controller => self.setup_controller(ui, palette),
                        SetupStep::Music => self.setup_music(ui, palette),
                        SetupStep::Done => self.setup_done(ui, palette),
                    }
                    ui.add_space(14.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        let step = self.setup.step;
                        if step != SetupStep::Welcome && ui.button("Back").clicked() {
                            self.setup.step = step.offset(-1);
                        }
                        if step == SetupStep::Done {
                            if ui.button("Start mixing").clicked() {
                                self.finish_setup();
                            }
                        } else {
                            if ui.button("Next").clicked() {
                                self.setup.step = step.offset(1);
                            }
                            if ui
                                .button("Skip setup")
                                .on_hover_text("Close setup and do not show it at start again.")
                                .clicked()
                            {
                                self.finish_setup();
                            }
                        }
                    });
                });
            });
        });
    }

    fn setup_welcome(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        ui.heading("Welcome to DJCraft");
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(
                "Three things get you to the first mix: where the sound goes, which controller \
                 you play on, and where your music is.",
            )
            .color(palette.text_primary),
        );
        ui.add_space(8.0);
        for line in [
            "Sound - main output, buffer size and headphones for pre-listening.",
            "Controller - plug it in and it is found; pick a mapping if it is not recognised.",
            "Music - add your music folders and bring crates and playlists over from the DJ \
             software you already use.",
        ] {
            ui.label(egui::RichText::new(format!("-  {line}")).color(palette.text_primary));
        }
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("Nothing is moved, copied or changed in your music folders.")
                .color(palette.text_secondary),
        );
    }

    fn setup_sound(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        ui.heading("Sound");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            theme::status_dot(ui, self.audio_out.active);
            if self.audio_out.active {
                ui.label(format!(
                    "Playing on {} at {} Hz",
                    self.audio_out.device_name, self.audio_out.sample_rate
                ));
            } else {
                ui.label(format!(
                    "No sound output: {}",
                    self.audio_out.error.as_deref().unwrap_or("not started")
                ));
            }
        });
        ui.add_space(6.0);
        let mut changed = self.master_output_controls(ui);
        ui.add_space(6.0);
        changed |= self.headphone_device_control(ui);
        ui.label(
            egui::RichText::new(
                "Headphones need a second output: a controller or sound card with its own \
                 headphone jack shows up here as a separate device. With only one output, leave \
                 this off and use Split Cue in Settings -> Audio.",
            )
            .small()
            .color(palette.text_secondary),
        );
        if changed {
            self.prefs.save();
        }
    }

    fn setup_controller(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        ui.heading("Controller");
        ui.add_space(6.0);
        if let Some(port) = self.midi.connected_port.clone() {
            ui.horizontal(|ui| {
                theme::status_dot(ui, true);
                ui.label(format!("Connected: {port}"));
                if ui.small_button("Disconnect").clicked() {
                    self.midi.disconnect();
                    self.status_msg = "Controller disconnected".to_string();
                }
            });
            match self.midi.last_event {
                Some(ev) => ui.label(format!(
                    "Last control moved: {:?} channel {} number {} value {}",
                    ev.kind,
                    ev.channel + 1,
                    ev.number,
                    ev.value
                )),
                None => ui.label("Move a fader or press a button to check that it arrives."),
            };
        } else if self.midi_ports.is_empty() {
            ui.horizontal(|ui| {
                theme::status_dot(ui, false);
                ui.label("No controller found. Plug it in; it appears here within a few seconds.");
            });
            ui.label(
                egui::RichText::new("You can also mix with mouse and keyboard and skip this step.")
                    .small()
                    .color(palette.text_secondary),
            );
        } else {
            for (idx, port) in self.midi_ports.clone().iter().enumerate() {
                let profile = ControllerProfileId::auto_detect_from_port_name(port);
                ui.horizontal(|ui| {
                    theme::status_dot(ui, false);
                    ui.monospace(port);
                    ui.label(if profile == ControllerProfileId::CustomLearn {
                        "no built-in mapping".to_string()
                    } else {
                        format!("mapping: {}", profile.label())
                    });
                    if ui.button("Connect").clicked() {
                        self.connect_controller(idx);
                    }
                });
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Mapping:");
            egui::ComboBox::from_id_salt("setup_midi_profile")
                .selected_text(self.midi.active_profile.label())
                .width(280.0)
                .show_ui(ui, |ui| {
                    for profile in ControllerProfileId::ALL {
                        if ui
                            .selectable_label(self.midi.active_profile == profile, profile.label())
                            .clicked()
                        {
                            self.midi.set_profile(profile);
                        }
                    }
                });
        });
        if ui
            .checkbox(
                &mut self.prefs.auto_connect_controller,
                "Connect a known controller automatically when it is plugged in",
            )
            .changed()
        {
            self.prefs.save();
        }
        ui.label(
            egui::RichText::new(
                "A controller without a built-in mapping works with Custom MIDI Learn, or with \
                 an imported mapping file, in Settings -> MIDI.",
            )
            .small()
            .color(palette.text_secondary),
        );
    }

    fn setup_music(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        ui.heading("Music");
        ui.add_space(6.0);
        strong(ui, palette, "Music folders");
        ui.label(
            egui::RichText::new(
                "Each folder becomes a crate under Library and is checked for new files every \
                 time DJCraft starts.",
            )
            .small()
            .color(palette.text_secondary),
        );
        let mut remove = None;
        for (idx, folder) in self.prefs.library_folders.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.monospace(folder);
                if ui.small_button("Remove").clicked() {
                    remove = Some(idx);
                }
            });
        }
        if let Some(idx) = remove {
            self.prefs.library_folders.remove(idx);
            self.prefs.save();
        }
        if ui.button("Add music folder...").clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                let text = dir.to_string_lossy().to_string();
                if !self.prefs.library_folders.contains(&text) {
                    self.prefs.library_folders.push(text);
                    self.prefs.save();
                }
                self.start_folder_sync(dir);
            }
        }

        ui.add_space(12.0);
        strong(ui, palette, "Other DJ software on this computer");
        // Probing drive letters can take a moment, so detection runs off the UI thread.
        // (A screenshot run captures an early frame, so it looks straight away.)
        if self.setup.detected.is_none() && self.screenshot_out.is_some() {
            self.setup.detected = Some(detect_dj_libraries(&SearchRoots::from_env()));
        }
        if self.setup.detected.is_none() {
            match &self.setup.detecting {
                None => {
                    let (tx, rx) = channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(detect_dj_libraries(&SearchRoots::from_env()));
                    });
                    self.setup.detecting = Some(rx);
                }
                Some(rx) => match rx.try_recv() {
                    Ok(found) => {
                        self.setup.detected = Some(found);
                        self.setup.detecting = None;
                    }
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => {
                        self.setup.detected = Some(Vec::new());
                        self.setup.detecting = None;
                    }
                },
            }
        }
        if self.setup.detected.is_none() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Looking for other DJ software...");
            });
        }
        let still_looking = self.setup.detected.is_none();
        let detected = self.setup.detected.clone().unwrap_or_default();
        if detected.is_empty() && !still_looking {
            ui.label("No Serato, VirtualDJ, rekordbox, Traktor, Mixxx or Engine DJ library found.");
        }
        for library in detected {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                theme::status_dot(ui, library.importable());
                strong(ui, palette, library.app.label());
                if library.importable() {
                    ui.label(library.describe());
                    if self.setup.imported_roots.contains(&library.root) {
                        ui.label("import started");
                    } else {
                        if !library.databases.is_empty()
                            && ui
                                .button("Preview")
                                .on_hover_text(
                                    "Count what an import would bring, without changing anything.",
                                )
                                .clicked()
                        {
                            self.start_library_import(library.clone(), true);
                        }
                        if ui.button("Import").clicked() {
                            self.start_library_import(library.clone(), false);
                        }
                    }
                }
            });
            ui.label(
                egui::RichText::new(library.root.display().to_string())
                    .small()
                    .color(palette.text_secondary),
            );
            if let Some(note) = &library.note {
                ui.label(
                    egui::RichText::new(note)
                        .small()
                        .color(palette.text_primary),
                );
            }
        }
        if ui.small_button("Scan again").clicked() {
            self.setup.detected = None;
        }

        ui.add_space(12.0);
        self.setup_plex(ui, palette);

        if !self.setup.jobs.is_empty() || !self.setup.results.is_empty() {
            ui.add_space(12.0);
            strong(ui, palette, "Progress");
            for (label, _) in &self.setup.jobs {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(label);
                });
            }
            for line in &self.setup.results {
                ui.label(line);
            }
        }
    }

    fn setup_done(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        ui.heading("Ready");
        ui.add_space(6.0);
        let tracks = self
            .crate_store
            .as_ref()
            .and_then(|s| s.track_count().ok())
            .unwrap_or(0);
        let rows = [
            (
                self.audio_out.active,
                if self.audio_out.active {
                    format!("Sound: {}", self.audio_out.device_name)
                } else {
                    "Sound: no output device".to_string()
                },
            ),
            (
                self.selected_headphone_device.is_some(),
                match &self.selected_headphone_device {
                    Some(dev) => format!("Headphones: {dev}"),
                    None => "Headphones: off".to_string(),
                },
            ),
            (
                self.midi.connected_port.is_some(),
                match &self.midi.connected_port {
                    Some(port) => format!("Controller: {port}"),
                    None => "Controller: none (mouse and keyboard)".to_string(),
                },
            ),
            (tracks > 0, format!("Library: {tracks} track(s)")),
        ];
        for (ok, text) in rows {
            ui.horizontal(|ui| {
                theme::status_dot(ui, ok);
                ui.label(egui::RichText::new(text).color(palette.text_primary));
            });
        }
        if !self.setup.jobs.is_empty() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Still reading your library; it keeps going after you start.");
            });
        }
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(
                "Open Crates & Gig Prep to browse your library and load tracks onto the decks.",
            )
            .small()
            .color(palette.text_secondary),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembered_port_wins_over_the_first_known_controller() {
        let ports = vec![
            "loopMIDI Port".to_string(),
            "DDJ-FLX4".to_string(),
            "Xone:K2".to_string(),
        ];
        assert_eq!(pick_controller_port(&ports, Some("Xone:K2")), Some(2));
        assert_eq!(
            pick_controller_port(&ports, Some("Not Plugged In")),
            Some(1)
        );
        assert_eq!(pick_controller_port(&ports, None), Some(1));
    }

    #[test]
    fn an_unknown_port_nobody_chose_is_not_connected() {
        let ports = vec!["loopMIDI Port".to_string(), "Some Synth".to_string()];
        assert_eq!(pick_controller_port(&ports, None), None);
        assert_eq!(pick_controller_port(&ports, Some("Some Synth")), Some(1));
        assert_eq!(pick_controller_port(&[], Some("Some Synth")), None);
    }

    #[test]
    fn music_folders_become_crates_under_library() {
        assert_eq!(
            folder_crate_path(Path::new("D:/Music/House Classics")),
            "Library/House Classics"
        );
        assert_eq!(folder_crate_path(Path::new("D:/Music/")), "Library/Music");
        assert!(folder_crate_path(Path::new("/")).starts_with("Library/"));
    }

    #[test]
    fn steps_stop_at_both_ends() {
        assert_eq!(SetupStep::Welcome.offset(-1), SetupStep::Welcome);
        assert_eq!(SetupStep::Welcome.offset(1), SetupStep::Sound);
        assert_eq!(SetupStep::Done.offset(1), SetupStep::Done);
    }
}
