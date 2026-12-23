#![forbid(unsafe_code)]
//! `File -> Music Sources...`: every place DJCraft can get music from, and the ones it
//! cannot use yet, with the reason. The list itself lives in `djcraft_core::music_sources`.

use djcraft_core::{
    cache_usage, clear_cache, music_sources, plex_cache_dir, PlexSettings, SourceKind,
    SourceStatus, MUSIC_SOURCES_SURVEYED,
};
use eframe::egui;

use crate::{theme, DjCraftApp};

/// What the window shows about Plex, read when it opens.
pub(crate) struct PlexSummary {
    address: String,
    has_token: bool,
    from_server: bool,
    cache_limit_gb: u32,
    cache_files: usize,
    cache_bytes: u64,
}

impl PlexSummary {
    fn read() -> Self {
        let settings = PlexSettings::load();
        let (cache_files, cache_bytes) = plex_cache_dir()
            .map(|dir| cache_usage(&dir))
            .unwrap_or_default();
        Self {
            address: settings.url.clone(),
            has_token: settings.has_token(),
            from_server: settings.from_server,
            cache_limit_gb: settings.cache_limit_gb(),
            cache_files,
            cache_bytes,
        }
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{:.0} MB", bytes as f64 / (1024.0 * 1024.0))
}

impl DjCraftApp {
    pub(crate) fn open_music_sources(&mut self) {
        self.show_music_sources = true;
        self.music_sources_plex = Some(PlexSummary::read());
    }

    pub(crate) fn music_sources_window(&mut self, ctx: &egui::Context) {
        if !self.show_music_sources {
            return;
        }
        let palette = self.prefs.skin.palette();
        let mut open = true;
        let mut clear = false;
        let mut to_setup = false;
        egui::Window::new("Music Sources")
            .open(&mut open)
            .collapsible(false)
            .default_width(720.0)
            .show(ctx, |ui| {
                let secondary = palette.text_secondary;
                for kind in [
                    SourceKind::Local,
                    SourceKind::SelfHosted,
                    SourceKind::Commercial,
                ] {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(kind.label())
                            .strong()
                            .size(16.0)
                            .color(palette.text_primary),
                    );
                    if kind == SourceKind::Commercial {
                        ui.label(
                            egui::RichText::new(format!(
                                "None of these can be used by DJCraft. Each lets DJ software play \
                                 its catalog only under a written partner agreement, and DJCraft \
                                 has none (surveyed {MUSIC_SOURCES_SURVEYED})."
                            ))
                            .color(palette.text_primary),
                        );
                    }
                    for source in music_sources().iter().filter(|s| s.kind == kind) {
                        ui.horizontal_wrapped(|ui| {
                            theme::status_dot(ui, source.status == SourceStatus::Implemented);
                            ui.label(
                                egui::RichText::new(source.name)
                                    .strong()
                                    .color(palette.text_primary),
                            );
                            ui.label(egui::RichText::new(source.status.label()).color(secondary));
                        });
                        ui.label(egui::RichText::new(source.note).small().color(secondary));
                        if source.name == "Plex Media Server" {
                            if let Some(plex) = &self.music_sources_plex {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{}, token {}, tracks {}. Cache: {} file(s), {} of {} GB.",
                                        plex.address,
                                        if plex.has_token { "set" } else { "missing" },
                                        if plex.from_server {
                                            "fetched from the server"
                                        } else {
                                            "by file path"
                                        },
                                        plex.cache_files,
                                        megabytes(plex.cache_bytes),
                                        plex.cache_limit_gb
                                    ))
                                    .small()
                                    .color(palette.text_primary),
                                );
                                ui.horizontal(|ui| {
                                    if ui.small_button("Open setup").clicked() {
                                        to_setup = true;
                                    }
                                    if plex.cache_files > 0
                                        && ui
                                            .small_button("Empty the cache")
                                            .on_hover_text(
                                                "Deletes the fetched copies. Tracks are fetched \
                                                 again when they are loaded.",
                                            )
                                            .clicked()
                                    {
                                        clear = true;
                                    }
                                });
                            }
                        }
                    }
                }
                ui.add_space(8.0);
                ui.separator();
                ui.label(
                    egui::RichText::new(
                        "What a partner agreement asks of a DJ application, and what would have \
                         to be built if DJCraft or you obtain one: docs/STREAMING_SERVICES.md.",
                    )
                    .small()
                    .color(secondary),
                );
            });
        if clear {
            let removed = plex_cache_dir().map_or(0, |dir| clear_cache(&dir));
            self.status_msg = format!("Plex cache emptied: {removed} file(s) deleted");
            self.music_sources_plex = Some(PlexSummary::read());
        }
        if to_setup {
            open = false;
            self.open_setup();
            self.setup.step = crate::setup::SetupStep::Music;
        }
        self.show_music_sources = open;
    }
}
