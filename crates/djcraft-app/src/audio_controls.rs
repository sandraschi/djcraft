#![forbid(unsafe_code)]
//! Output device controls shared by Settings -> Audio and first-run setup.

use djcraft_audio::output::{AudioOutput, BUFFER_FRAME_CHOICES};
use eframe::egui;

use crate::DjCraftApp;

impl DjCraftApp {
    /// Main output device and buffer size pickers. Returns true when a preference changed.
    pub(crate) fn master_output_controls(&mut self, ui: &mut egui::Ui) -> bool {
        let mut wanted = self.audio_out.output_options().clone();
        let current = wanted.clone();
        let sample_rate = self.audio_out.sample_rate.max(1) as f64;
        let buffer_label = |frames: Option<u32>| match frames {
            Some(n) => format!("{n} frames ({:.1} ms)", n as f64 * 1000.0 / sample_rate),
            None => "Device default".to_string(),
        };
        ui.horizontal(|ui| {
            ui.label("Main Output Device:");
            egui::ComboBox::from_id_salt("master_dev")
                .selected_text(wanted.device.as_deref().unwrap_or("System default"))
                .width(260.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut wanted.device, None, "System default");
                    for dev in self.audio_output_devices.clone() {
                        ui.selectable_value(&mut wanted.device, Some(dev.clone()), dev);
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label("Buffer Size:");
            egui::ComboBox::from_id_salt("master_buffer")
                .selected_text(buffer_label(wanted.buffer_frames))
                .width(180.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut wanted.buffer_frames, None, buffer_label(None));
                    for frames in BUFFER_FRAME_CHOICES {
                        ui.selectable_value(
                            &mut wanted.buffer_frames,
                            Some(frames),
                            buffer_label(Some(frames)),
                        );
                    }
                })
                .response
                .on_hover_text(
                    "Smaller: less delay between a control and the sound, more risk of \
                     dropouts. 256 or 512 frames suit most laptops. Raise it if the dropout \
                     counter climbs.",
                );
        });
        let mut changed = false;
        if wanted != current {
            self.prefs.master_device = wanted.device.clone();
            self.prefs.audio_buffer_frames = wanted.buffer_frames;
            changed = true;
            self.status_msg = match self.audio_out.reopen_master(wanted) {
                Ok(msg) => msg,
                Err(err) => format!("Audio output error: {err} - retrying"),
            };
        }
        if let Some(note) = self.audio_out.note.as_deref() {
            ui.label(format!("Note: {note}"));
        }
        changed
    }

    /// Headphone (pre-listen) device picker. Returns true when a preference changed.
    pub(crate) fn headphone_device_control(&mut self, ui: &mut egui::Ui) -> bool {
        let mut choice: Option<Option<String>> = None;
        ui.horizontal(|ui| {
            ui.label("Headphone PFL Device:");
            let label = self
                .selected_headphone_device
                .as_deref()
                .unwrap_or("Off / Split Cue");
            egui::ComboBox::from_id_salt("hp_dev")
                .selected_text(label)
                .width(260.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(
                            self.selected_headphone_device.is_none(),
                            "Off / Split Cue",
                        )
                        .clicked()
                    {
                        choice = Some(None);
                    }
                    for dev in &self.audio_output_devices {
                        let selected =
                            self.selected_headphone_device.as_deref() == Some(dev.as_str());
                        if ui.selectable_label(selected, dev).clicked() {
                            choice = Some(Some(dev.clone()));
                        }
                    }
                });
            if ui.small_button("Rescan").clicked() {
                self.audio_output_devices = AudioOutput::list_output_devices();
            }
        });
        let Some(choice) = choice else {
            return false;
        };
        self.apply_headphone_device(choice)
    }

    /// Opens (or closes) the headphone output and remembers the choice. Returns true on success.
    pub(crate) fn apply_headphone_device(&mut self, device: Option<String>) -> bool {
        match self.audio_out.set_headphone_device(device.as_deref()) {
            Ok(msg) => {
                self.selected_headphone_device = device;
                self.prefs.headphone_device = self.selected_headphone_device.clone();
                self.prefs.save();
                self.status_msg = msg;
                true
            }
            Err(e) => {
                self.status_msg = format!("Headphone error: {e}");
                false
            }
        }
    }
}
