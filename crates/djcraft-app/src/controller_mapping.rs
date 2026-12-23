//! Mixxx controller mappings in the application: loading one, running it every frame and
//! showing what it reported.

use std::path::Path;

use djcraft_core::controller_script::{
    mixxx_controller_dirs, HostAction, ScriptSession, SessionReport,
};

use crate::DjCraftApp;

/// A loaded mapping and what the dock shows about it.
pub(crate) struct ControllerMapping {
    session: ScriptSession,
    pub(crate) report: SessionReport,
    started: std::time::Instant,
    last_report: std::time::Instant,
}

impl DjCraftApp {
    /// Loads a `.midi.xml` mapping; from then on it handles the connected controller instead of
    /// the built-in profile.
    pub(crate) fn load_controller_mapping(&mut self, path: &Path) {
        self.unload_controller_mapping();
        match ScriptSession::load(path, &mixxx_controller_dirs()) {
            Ok(session) => {
                let report = session.report();
                self.status_msg = if report.problems.is_empty() {
                    format!(
                        "Controller mapping loaded: {} ({} controls, {} LEDs)",
                        report.name, report.inputs, report.outputs
                    )
                } else {
                    format!(
                        "Controller mapping loaded with {} problem(s): {}",
                        report.problems.len(),
                        report.problems[0]
                    )
                };
                self.midi.set_raw_capture(true);
                let now = std::time::Instant::now();
                self.controller_mapping = Some(ControllerMapping {
                    session,
                    report,
                    started: now,
                    last_report: now,
                });
            }
            Err(error) => self.status_msg = format!("Controller mapping not loaded: {error}"),
        }
    }

    /// Stops the mapping, switches its LEDs off and returns to the built-in profile.
    pub(crate) fn unload_controller_mapping(&mut self) {
        if let Some(mut mapping) = self.controller_mapping.take() {
            mapping.session.shutdown(&mut self.orch);
            for message in mapping.session.take_midi_out() {
                self.midi.send_raw(&message);
            }
            self.midi.set_raw_capture(false);
        }
    }

    /// Runs the loaded mapping for this frame. False when none is loaded, so the caller uses
    /// the built-in profile.
    pub(crate) fn tick_controller_mapping(&mut self) -> bool {
        let Some(mut mapping) = self.controller_mapping.take() else {
            return false;
        };
        let mut actions = Vec::new();
        for message in self.midi.take_raw() {
            actions.extend(mapping.session.handle_midi(&mut self.orch, &message));
        }
        let now_ms = mapping.started.elapsed().as_secs_f64() * 1000.0;
        actions.extend(mapping.session.tick(&mut self.orch, now_ms));
        for message in mapping.session.take_midi_out() {
            self.midi.send_raw(&message);
        }
        if mapping.last_report.elapsed().as_secs() >= 1 {
            mapping.report = mapping.session.report();
            mapping.last_report = std::time::Instant::now();
        }
        self.controller_mapping = Some(mapping);
        for action in actions {
            self.controller_host_action(action);
        }
        true
    }

    fn controller_host_action(&mut self, action: HostAction) {
        match action {
            HostAction::Browse(rows) => {
                let count = self.crate_results.len();
                if count == 0 {
                    self.status_msg = "The library list is empty".to_string();
                    return;
                }
                let moved = self.controller_cursor as i64 + i64::from(rows);
                self.controller_cursor = moved.clamp(0, count as i64 - 1) as usize;
                let track = &self.crate_results[self.controller_cursor];
                self.status_msg = format!("Selected: {} - {}", track.artist, track.title);
            }
            HostAction::LoadSelected(deck) => {
                match self.crate_results.get(self.controller_cursor).cloned() {
                    Some(track) => self.load_crate_track_to_deck(deck, &track),
                    None => self.status_msg = "No track selected in the library".to_string(),
                }
            }
            HostAction::Eject(deck) => {
                self.status_msg = format!("Eject is not available ({})", deck.label());
            }
        }
    }

    /// The part of the MIDI dock for controller mappings.
    pub(crate) fn controller_mapping_ui(&mut self, ui: &mut egui::Ui) {
        let mut load = None;
        let mut unload = false;
        ui.horizontal_wrapped(|ui| {
            ui.strong("Controller mapping:");
            if ui
                .small_button("Load Mixxx mapping...")
                .on_hover_text(
                    "Runs a Mixxx controller mapping (.midi.xml with its script): jog wheels, \
                     shift layers and LEDs",
                )
                .clicked()
            {
                let mut dialog = rfd::FileDialog::new().add_filter("Mixxx MIDI mapping", &["xml"]);
                if let Some(dir) = mixxx_controller_dirs().into_iter().next() {
                    dialog = dialog.set_directory(dir);
                }
                load = dialog.pick_file();
            }
            if let Some(mapping) = &self.controller_mapping {
                let report = &mapping.report;
                if ui.small_button("Unload").clicked() {
                    unload = true;
                }
                ui.monospace(format!(
                    "{}: {} controls, {} LEDs, scripts {}",
                    report.name,
                    report.inputs,
                    report.outputs,
                    if report.scripts_running {
                        "running"
                    } else if report.script_inputs > 0 {
                        "NOT running"
                    } else {
                        "none"
                    }
                ));
            } else {
                ui.label("none (built-in profile active)");
            }
        });
        if let Some(mapping) = &self.controller_mapping {
            let report = &mapping.report;
            if self.midi.connected_out_port.is_none() {
                ui.label("No MIDI output port connected: LEDs stay dark.");
            }
            let errors = report.log.iter().filter(|l| l.starts_with("error")).count();
            if !report.problems.is_empty() || errors > 0 || !report.unknown_controls.is_empty() {
                egui::CollapsingHeader::new(format!(
                    "{} problem(s), {} script error(s), {} control(s) without a counterpart",
                    report.problems.len(),
                    errors,
                    report.unknown_controls.len()
                ))
                .id_salt("controller_mapping_report")
                .show(ui, |ui| {
                    for problem in &report.problems {
                        ui.label(problem);
                    }
                    for line in report
                        .log
                        .iter()
                        .filter(|l| l.starts_with("error"))
                        .take(10)
                    {
                        ui.monospace(line.lines().next().unwrap_or_default());
                    }
                    if !report.unknown_controls.is_empty() {
                        ui.label(format!(
                            "Not available in DJCraft: {}",
                            report.unknown_controls.join(", ")
                        ));
                    }
                });
            }
        }
        if unload {
            self.unload_controller_mapping();
            self.status_msg = "Controller mapping unloaded".to_string();
        }
        if let Some(path) = load {
            self.load_controller_mapping(&path);
        }
    }
}
