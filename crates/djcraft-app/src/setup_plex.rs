//! The Plex part of the Music step of setup: connect to a Plex Media Server, pick its music
//! libraries and import them. Every request to the server runs on a worker thread.

use std::sync::mpsc::{channel, Receiver, TryRecvError};

use djcraft_core::{
    plex_music_sections, plex_server_version, read_plex_library, ImportOptions, PlexSection,
    PlexSettings, PLEX_TOKEN_ENV,
};
use eframe::egui;

use super::{run_library_job, strong, LibraryJobDone};
use crate::skins::SkinPalette;
use crate::{theme, DjCraftApp};

/// What a look at the server found.
struct PlexFound {
    version: String,
    sections: Result<Vec<PlexSection>, String>,
}

#[derive(Default)]
pub(crate) struct PlexPanel {
    /// `None` until the Music step is first shown.
    settings: Option<PlexSettings>,
    checking: Option<Receiver<Result<PlexFound, String>>>,
    found: Option<Result<PlexFound, String>>,
    import_started: bool,
}

enum PlexAction {
    Connect,
    Import { dry_run: bool },
}

/// The message without the error type in front.
fn plain(error: impl std::fmt::Display) -> String {
    let text = error.to_string();
    text.strip_prefix("Deck error: ")
        .unwrap_or(&text)
        .to_string()
}

fn look(settings: &PlexSettings) -> Result<PlexFound, String> {
    let version = plex_server_version(&settings.url).map_err(plain)?;
    Ok(PlexFound {
        version,
        sections: plex_music_sections(settings).map_err(plain),
    })
}

fn start_look(settings: &PlexSettings) -> Receiver<Result<PlexFound, String>> {
    let (tx, rx) = channel();
    let settings = settings.clone();
    std::thread::spawn(move || {
        let _ = tx.send(look(&settings));
    });
    rx
}

fn small(ui: &mut egui::Ui, palette: &SkinPalette, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .small()
            .color(palette.text_secondary),
    );
}

impl DjCraftApp {
    pub(super) fn setup_plex(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        let screenshot = self.screenshot_out.is_some();
        let panel = &mut self.setup.plex;
        if panel.settings.is_none() {
            let settings = PlexSettings::load();
            // A screenshot run captures an early frame, so it asks straight away.
            if screenshot {
                panel.found = Some(look(&settings));
            } else {
                panel.checking = Some(start_look(&settings));
            }
            panel.settings = Some(settings);
        }
        if let Some(rx) = &panel.checking {
            match rx.try_recv() {
                Ok(found) => {
                    panel.found = Some(found);
                    panel.checking = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => panel.checking = None,
            }
        }
        let PlexPanel {
            settings: Some(settings),
            checking,
            found,
            import_started,
        } = panel
        else {
            return;
        };
        let mut action = None;

        strong(ui, palette, "Plex");
        small(
            ui,
            palette,
            "Brings the tracks, tags, ratings and playlists of a Plex Media Server. Plex has no \
             tempo, key or cues; DJCraft's analysis adds those afterwards.",
        );
        let token_from_env =
            std::env::var(PLEX_TOKEN_ENV).is_ok_and(|token| token.trim() == settings.token.trim());
        egui::Grid::new("setup_plex_grid")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                ui.label("Address");
                ui.add(egui::TextEdit::singleline(&mut settings.url).desired_width(280.0));
                ui.end_row();
                ui.label("Token");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut settings.token)
                            .password(true)
                            .desired_width(280.0),
                    );
                    if ui.button("Connect").clicked() {
                        action = Some(PlexAction::Connect);
                    }
                });
                ui.end_row();
            });
        if token_from_env && settings.has_token() {
            small(
                ui,
                palette,
                "The token comes from the PLEX_TOKEN environment variable and is not saved.",
            );
        } else if !settings.has_token() {
            small(
                ui,
                palette,
                "The token is the X-Plex-Token value: in Plex Web open Get Info on any track, \
                 choose View XML and copy it from the address. It is saved on this computer only.",
            );
        }

        if checking.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Asking the Plex server...");
            });
        }
        match found {
            None => {}
            Some(Err(error)) => {
                ui.horizontal_wrapped(|ui| {
                    theme::status_dot(ui, false);
                    ui.label(egui::RichText::new(error.as_str()).color(palette.text_primary));
                });
            }
            Some(Ok(server)) => {
                ui.horizontal_wrapped(|ui| {
                    theme::status_dot(ui, server.sections.is_ok());
                    strong(
                        ui,
                        palette,
                        &format!("Plex Media Server {}", server.version),
                    );
                    if let Err(error) = &server.sections {
                        ui.label(egui::RichText::new(error.as_str()).color(palette.text_primary));
                    }
                });
                if let Ok(sections) = &server.sections {
                    if sections.is_empty() {
                        ui.label("This server has no music library.");
                    }
                    // A single music library needs no choosing.
                    if sections.len() == 1 && settings.libraries.is_empty() {
                        settings.libraries.push(sections[0].title.clone());
                    }
                    if sections.len() > 1 {
                        small(ui, palette, "Tick the music libraries to import:");
                    }
                    ui.horizontal_wrapped(|ui| {
                        for section in sections {
                            let mut ticked = settings.libraries.contains(&section.title);
                            if ui.checkbox(&mut ticked, section.title.as_str()).changed() {
                                settings.libraries.retain(|title| title != &section.title);
                                if ticked {
                                    settings.libraries.push(section.title.clone());
                                }
                            }
                        }
                    });
                    egui::CollapsingHeader::new("The music is on another computer")
                        .id_salt("setup_plex_mapping")
                        .default_open(!settings.path_from.is_empty() || settings.from_server)
                        .show(ui, |ui| {
                            ui.checkbox(
                                &mut settings.from_server,
                                "Play from the server (no shared folder needed)",
                            );
                            small(
                                ui,
                                palette,
                                &format!(
                                    "Each track is fetched from the server when it is loaded or \
                                     analysed and kept in a cache of up to {} GB on this \
                                     computer. The first load of a track takes a moment and \
                                     needs the server; after that it plays from the cache.",
                                    settings.cache_limit_gb()
                                ),
                            );
                            ui.add_space(4.0);
                            small(
                                ui,
                                palette,
                                "Plex reports file paths as the server sees them. Give the start \
                                 of those paths and the folder or share that holds the same files \
                                 on this computer.",
                            );
                            ui.horizontal(|ui| {
                                ui.label("On the server");
                                ui.add(
                                    egui::TextEdit::singleline(&mut settings.path_from)
                                        .hint_text("/volume1/music")
                                        .desired_width(200.0),
                                );
                                ui.label("here");
                                ui.add(
                                    egui::TextEdit::singleline(&mut settings.path_to)
                                        .hint_text("Z:\\Music")
                                        .desired_width(200.0),
                                );
                            });
                        });
                    // Only ticked libraries are imported; nothing ticked imports nothing.
                    let chosen = sections
                        .iter()
                        .any(|section| settings.libraries.contains(&section.title));
                    ui.horizontal(|ui| {
                        if *import_started {
                            ui.label("import started");
                        } else {
                            ui.add_enabled_ui(chosen, |ui| {
                                if ui
                                    .button("Preview")
                                    .on_hover_text(
                                        "Count what an import would bring, without changing \
                                         anything.",
                                    )
                                    .clicked()
                                {
                                    action = Some(PlexAction::Import { dry_run: true });
                                }
                                if ui.button("Import").clicked() {
                                    action = Some(PlexAction::Import { dry_run: false });
                                }
                            });
                        }
                    });
                }
            }
        }

        match action {
            None => {}
            Some(PlexAction::Connect) => {
                if let Err(error) = settings.save() {
                    self.status_msg = format!("Plex settings not saved: {error}");
                }
                *found = None;
                *import_started = false;
                *checking = Some(start_look(settings));
            }
            Some(PlexAction::Import { dry_run }) => {
                // Libraries the server no longer has would stop the import.
                if let Some(Ok(PlexFound {
                    sections: Ok(sections),
                    ..
                })) = found
                {
                    settings
                        .libraries
                        .retain(|title| sections.iter().any(|section| &section.title == title));
                }
                if let Err(error) = settings.save() {
                    self.status_msg = format!("Plex settings not saved: {error}");
                }
                if !dry_run {
                    *import_started = true;
                }
                let label = format!(
                    "{} Plex: {}",
                    if dry_run { "Previewing" } else { "Importing" },
                    settings.libraries.join(", ")
                );
                let settings = settings.clone();
                self.setup.jobs.push(run_library_job(label, move |store| {
                    let result = read_plex_library(&settings).and_then(|library| {
                        store.apply_import(&library, ImportOptions { dry_run })
                    });
                    match result {
                        Ok(outcome) => LibraryJobDone {
                            summary: outcome.summary(),
                            failed: outcome
                                .warnings
                                .iter()
                                .map(|warning| format!("note: {warning}"))
                                .collect(),
                        },
                        Err(error) => LibraryJobDone {
                            summary: "Plex: import failed".to_string(),
                            failed: vec![plain(error)],
                        },
                    }
                }));
            }
        }
    }
}
