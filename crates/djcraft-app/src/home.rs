//! The home workspace: what is ready, what the library holds and what was played.
//!
//! Every figure comes from the library database or from the running application. Nothing here
//! is a placeholder: a figure that does not exist yet reads as zero or "none yet".

use std::time::{Duration, Instant};

use djcraft_core::library_stats::{TEMPO_COLUMNS, TEMPO_FIRST_BPM, TEMPO_STEP_BPM};
use djcraft_core::{LibraryStats, StatsTrack};
use egui::{Align2, Color32, FontId, RichText, Stroke};

use crate::skins::SkinPalette;
use crate::{theme, DjCraftApp, WorkspaceMode};

/// The library is counted again when the figures are older than this.
const REFRESH_EVERY: Duration = Duration::from_secs(20);

#[derive(Default)]
pub(crate) struct HomeState {
    stats: Option<LibraryStats>,
    counted_at: Option<Instant>,
    error: Option<String>,
    /// A recount running on a worker thread.
    pending: Option<std::sync::mpsc::Receiver<Result<LibraryStats, String>>>,
}

impl HomeState {
    /// Has the figures counted again at the next frame.
    pub(crate) fn invalidate(&mut self) {
        self.counted_at = None;
    }
}

/// 12909 -> "12,909".
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Total playing time in the largest fitting unit.
fn music_length(seconds: f64) -> (String, &'static str) {
    let hours = seconds / 3600.0;
    if hours >= 48.0 {
        (format!("{:.1}", hours / 24.0), "days of music")
    } else if hours >= 1.0 {
        (format!("{hours:.1}"), "hours of music")
    } else {
        (format!("{:.0}", seconds / 60.0), "minutes of music")
    }
}

fn percent(share: f64) -> String {
    format!("{:.0}%", share * 100.0)
}

/// "2026-12-23 20:15 UTC" from an RFC 3339 time, or the text as it is.
fn short_time(rfc3339: &str) -> String {
    match (rfc3339.get(0..10), rfc3339.get(11..16)) {
        (Some(date), Some(time)) => format!("{date} {time} UTC"),
        _ => rfc3339.to_string(),
    }
}

/// Black or white, whichever reads better on `fill`.
fn readable_on(fill: Color32) -> Color32 {
    let luma = 0.299 * fill.r() as f32 + 0.587 * fill.g() as f32 + 0.114 * fill.b() as f32;
    if luma > 140.0 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

fn section(ui: &mut egui::Ui, palette: &SkinPalette, title: &str, note: &str) {
    ui.label(
        RichText::new(title)
            .size(16.0)
            .strong()
            .color(palette.text_primary),
    );
    if !note.is_empty() {
        ui.label(RichText::new(note).small().color(palette.text_secondary));
    }
    ui.add_space(6.0);
}

fn kpi_tile(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    accent: Color32,
    value: &str,
    label: &str,
    note: &str,
) {
    theme::card_frame(ui, palette, |ui| {
        ui.set_min_width(ui.available_width());
        ui.set_min_height(86.0);
        let (bar, _) = ui.allocate_exact_size(egui::vec2(34.0, 4.0), egui::Sense::hover());
        ui.painter().rect_filled(bar, 2.0, accent);
        ui.label(
            RichText::new(value)
                .size(30.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.label(RichText::new(label).strong().color(palette.text_primary));
        ui.label(RichText::new(note).small().color(palette.text_secondary));
    });
}

/// Upright bars with a value above and a label below each. `series` holds one or two stacked
/// values per bar.
fn bar_chart(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    labels: &[String],
    series: &[(Vec<u64>, Color32)],
    height: f32,
) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let columns = labels.len().max(1);
    let totals: Vec<u64> = (0..columns)
        .map(|i| {
            series
                .iter()
                .map(|(v, _)| v.get(i).copied().unwrap_or(0))
                .sum()
        })
        .collect();
    let top = totals.iter().copied().max().unwrap_or(0).max(1) as f32;
    let label_space = 16.0;
    let value_space = 14.0;
    let plot_bottom = rect.bottom() - label_space;
    let plot_height = (height - label_space - value_space).max(10.0);
    let slot = width / columns as f32;
    let bar_width = (slot * 0.72).min(46.0);
    painter.line_segment(
        [
            egui::pos2(rect.left(), plot_bottom),
            egui::pos2(rect.right(), plot_bottom),
        ],
        Stroke::new(1.0, palette.card_border),
    );
    let small = FontId::proportional(10.5);
    for (index, label) in labels.iter().enumerate() {
        let center = rect.left() + slot * (index as f32 + 0.5);
        let mut bottom = plot_bottom;
        for (values, color) in series {
            let value = values.get(index).copied().unwrap_or(0);
            if value == 0 {
                continue;
            }
            // Even one track must be visible.
            let bar_height = (value as f32 / top * plot_height).max(2.0);
            let bar = egui::Rect::from_min_max(
                egui::pos2(center - bar_width / 2.0, bottom - bar_height),
                egui::pos2(center + bar_width / 2.0, bottom),
            );
            painter.rect_filled(bar, 2.0, *color);
            bottom -= bar_height;
        }
        if totals[index] > 0 && slot >= 24.0 {
            painter.text(
                egui::pos2(center, bottom - 2.0),
                Align2::CENTER_BOTTOM,
                grouped(totals[index]),
                small.clone(),
                palette.text_secondary,
            );
        }
        painter.text(
            egui::pos2(center, rect.bottom()),
            Align2::CENTER_BOTTOM,
            label,
            small.clone(),
            palette.text_primary,
        );
    }
}

fn legend(ui: &mut egui::Ui, palette: &SkinPalette, entries: &[(&str, Color32)]) {
    ui.horizontal(|ui| {
        for (name, color) in entries {
            let (dot, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
            ui.painter().rect_filled(dot, 2.0, *color);
            ui.label(RichText::new(*name).small().color(palette.text_secondary));
            ui.add_space(8.0);
        }
    });
}

fn track_list(ui: &mut egui::Ui, palette: &SkinPalette, tracks: &[StatsTrack], empty: &str) {
    if tracks.is_empty() {
        ui.label(RichText::new(empty).color(palette.text_secondary));
        return;
    }
    for track in tracks {
        ui.horizontal(|ui| {
            let right = if track.plays > 0 {
                format!("{} x", track.plays)
            } else if track.bpm > 0.0 {
                format!("{:.0} BPM", track.bpm)
            } else {
                String::new()
            };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(right)
                        .monospace()
                        .color(palette.text_secondary),
                );
                if !track.musical_key.is_empty() {
                    ui.label(
                        RichText::new(&track.musical_key)
                            .monospace()
                            .color(palette.text_secondary),
                    );
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let name = if track.artist.is_empty() {
                        track.title.clone()
                    } else {
                        format!("{} - {}", track.artist, track.title)
                    };
                    ui.add(
                        egui::Label::new(RichText::new(name).color(palette.text_primary))
                            .truncate(),
                    );
                });
            });
        });
    }
}

impl DjCraftApp {
    /// Counts the library when the page opens and again every [`REFRESH_EVERY`]. Only the first
    /// count runs here; later ones run on a worker thread with their own database connection,
    /// so a large library does not make the window stutter.
    pub(crate) fn refresh_home_stats(&mut self) {
        if let Some(pending) = &self.home.pending {
            match pending.try_recv() {
                Ok(Ok(stats)) => {
                    self.home.stats = Some(stats);
                    self.home.error = None;
                    self.home.pending = None;
                }
                Ok(Err(error)) => {
                    self.home.error = Some(error);
                    self.home.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.home.pending = None,
            }
        }
        let fresh = self
            .home
            .counted_at
            .is_some_and(|at| at.elapsed() < REFRESH_EVERY);
        if fresh {
            return;
        }
        self.home.counted_at = Some(Instant::now());
        if self.home.stats.is_some() {
            let (answer, pending) = std::sync::mpsc::channel();
            let spawned = std::thread::Builder::new()
                .name("djcraft-home-stats".to_string())
                .spawn(move || {
                    let counted = djcraft_core::CrateStore::open_default()
                        .and_then(|store| store.library_stats())
                        .map_err(|error| error.to_string());
                    let _ = answer.send(counted);
                });
            if spawned.is_ok() {
                self.home.pending = Some(pending);
            }
            return;
        }
        match self.crate_store.as_ref().map(|store| store.library_stats()) {
            Some(Ok(stats)) => {
                self.home.stats = Some(stats);
                self.home.error = None;
            }
            Some(Err(error)) => self.home.error = Some(error.to_string()),
            None => self.home.error = Some("The library database is not open.".to_string()),
        }
    }

    /// Tracks in the library at the last count, demo tracks left out; `None` when it could not
    /// be read.
    pub(crate) fn home_track_count(&self) -> Option<u64> {
        self.home.stats.as_ref().map(|stats| stats.tracks)
    }

    pub(crate) fn render_home_workspace(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        self.refresh_home_stats();
        let stats = self.home.stats.clone().unwrap_or_default();
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.home_hero(ui, palette, &stats);
                    ui.add_space(10.0);
                    if let Some(error) = &self.home.error {
                        ui.colored_label(Color32::from_rgb(220, 60, 60), error);
                        ui.add_space(6.0);
                    }
                    self.home_tiles(ui, palette, &stats);
                    ui.add_space(10.0);
                    self.home_charts(ui, palette, &stats);
                    ui.add_space(10.0);
                    self.home_lists(ui, palette, &stats);
                    ui.add_space(10.0);
                    self.home_system(ui, palette, &stats);
                    ui.add_space(12.0);
                });
        });
    }

    fn home_hero(&mut self, ui: &mut egui::Ui, palette: &SkinPalette, stats: &LibraryStats) {
        let ready = [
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
                    Some(device) => format!("Headphones: {device}"),
                    None => "Headphones: off".to_string(),
                },
            ),
            (
                self.midi.connected_port.is_some(),
                match &self.midi.connected_port {
                    Some(port) => format!("Controller: {port}"),
                    None => "Controller: none connected".to_string(),
                },
            ),
            (
                stats.tracks > 0,
                if stats.tracks > 0 {
                    format!("Library: {} tracks", grouped(stats.tracks))
                } else {
                    "Library: empty".to_string()
                },
            ),
        ];
        let missing = ready.iter().filter(|(ok, _)| !ok).count();

        let frame = egui::Frame::new()
            .fill(palette.card_fill)
            .stroke(Stroke::new(1.0, palette.card_border))
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(22, 18));
        let response = frame.show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("DJCraft")
                            .size(40.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                    let line = if missing == 0 {
                        "Everything is ready. Open the booth and play.".to_string()
                    } else if stats.tracks == 0 {
                        "No music yet. Add your music folders or import a library in Setup."
                            .to_string()
                    } else {
                        format!(
                            "{missing} of {} things are not set up. You can still play.",
                            ready.len()
                        )
                    };
                    ui.label(RichText::new(line).size(15.0).color(palette.text_primary));
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        for (ok, text) in &ready {
                            theme::status_dot(ui, *ok);
                            ui.label(RichText::new(text).color(palette.text_primary));
                            ui.add_space(12.0);
                        }
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let column = egui::Layout::top_down(egui::Align::Min);
                    ui.allocate_ui_with_layout(egui::vec2(190.0, 106.0), column, |ui| {
                        let wide = egui::vec2(190.0, 38.0);
                        let primary = egui::Button::new(
                            RichText::new("Open the booth")
                                .size(16.0)
                                .strong()
                                .color(readable_on(palette.deck_a)),
                        )
                        .fill(palette.deck_a)
                        .min_size(wide);
                        if ui.add(primary).clicked() {
                            self.workspace_mode = WorkspaceMode::LiveConsole;
                            self.prev_workspace_mode = WorkspaceMode::LiveConsole;
                        }
                        ui.add_space(4.0);
                        let second = egui::vec2(190.0, 28.0);
                        if ui
                            .add(egui::Button::new("Crates and gig prep").min_size(second))
                            .clicked()
                        {
                            self.workspace_mode = WorkspaceMode::CratesGigPrep;
                            self.prev_workspace_mode = WorkspaceMode::CratesGigPrep;
                        }
                        if ui
                            .add(egui::Button::new("Setup").min_size(second))
                            .on_hover_text("Sound, controller, music folders and library import")
                            .clicked()
                        {
                            self.open_setup();
                        }
                    });
                });
            });
        });
        // A band in the two deck colours along the top edge of the hero.
        let rect = response.response.rect;
        let band =
            egui::Rect::from_min_max(rect.left_top(), egui::pos2(rect.right(), rect.top() + 5.0));
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(band.left_top(), palette.deck_a);
        mesh.colored_vertex(band.right_top(), palette.deck_b);
        mesh.colored_vertex(band.right_bottom(), palette.deck_b);
        mesh.colored_vertex(band.left_bottom(), palette.deck_a);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(egui::Shape::mesh(mesh));
    }

    fn home_tiles(&mut self, ui: &mut egui::Ui, palette: &SkinPalette, stats: &LibraryStats) {
        let (length, length_unit) = music_length(stats.total_seconds);
        let tiles: [(Color32, String, &str, String); 6] = [
            (
                palette.deck_a,
                grouped(stats.tracks),
                "tracks",
                format!(
                    "{} added in the last 30 days",
                    grouped(stats.added_last_30_days)
                ),
            ),
            (
                palette.deck_b,
                length,
                length_unit,
                if stats.with_length < stats.tracks {
                    format!("length known for {} tracks", grouped(stats.with_length))
                } else {
                    format!("in {} crates", grouped(stats.crates))
                },
            ),
            (
                palette.deck_c,
                percent(stats.share(stats.with_tempo)),
                "have a tempo",
                format!("{} tracks", grouped(stats.with_tempo)),
            ),
            (
                palette.deck_d,
                percent(stats.share(stats.with_key)),
                "have a key",
                format!("{} tracks", grouped(stats.with_key)),
            ),
            (
                palette.deck_a,
                percent(stats.share(stats.with_cues)),
                "have hot cues",
                format!("{} tracks", grouped(stats.with_cues)),
            ),
            (
                palette.deck_b,
                grouped(stats.sets),
                "sets played",
                format!("{} tracks played", grouped(stats.plays)),
            ),
        ];
        let per_row = if ui.available_width() >= 1080.0 { 6 } else { 3 };
        for row in tiles.chunks(per_row) {
            ui.columns(per_row, |columns| {
                for (column, (accent, value, label, note)) in columns.iter_mut().zip(row) {
                    kpi_tile(column, palette, *accent, value, label, note);
                }
            });
            ui.add_space(6.0);
        }
        // Tempo and key come from analysis; say so while most of the library has none.
        if stats.tracks > 0 && stats.share(stats.with_tempo) < 0.5 {
            theme::card_frame(ui, palette, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    theme::status_dot(ui, false);
                    ui.label(
                        RichText::new(format!(
                        "{} of {} tracks have no tempo yet. Analysis adds tempo, key and length.",
                        grouped(stats.tracks - stats.with_tempo),
                        grouped(stats.tracks)
                    ))
                        .color(palette.text_primary),
                    );
                    if ui.button("Analyse in Crates and gig prep").clicked() {
                        self.workspace_mode = WorkspaceMode::CratesGigPrep;
                        self.prev_workspace_mode = WorkspaceMode::CratesGigPrep;
                    }
                });
            });
            ui.add_space(6.0);
        }
    }

    fn home_charts(&mut self, ui: &mut egui::Ui, palette: &SkinPalette, stats: &LibraryStats) {
        let tempo_labels: Vec<String> = (0..TEMPO_COLUMNS)
            .map(|i| {
                let from = TEMPO_FIRST_BPM + TEMPO_STEP_BPM * i as u32;
                if i == 0 {
                    format!("<{}", from + TEMPO_STEP_BPM)
                } else if i == TEMPO_COLUMNS - 1 {
                    format!("{from}+")
                } else {
                    from.to_string()
                }
            })
            .collect();
        let key_labels: Vec<String> = (1..=12).map(|n| n.to_string()).collect();
        let minor: Vec<u64> = stats.keys.iter().take(12).copied().collect();
        let major: Vec<u64> = stats.keys.iter().skip(12).take(12).copied().collect();
        let tempo = |ui: &mut egui::Ui| {
            theme::card_frame(ui, palette, |ui| {
                ui.set_min_width(ui.available_width());
                section(ui, palette, "Tempo", "Tracks per 10 BPM");
                if stats.with_tempo == 0 {
                    ui.label(
                        RichText::new("No track has a tempo yet. Analyse a crate to fill this.")
                            .color(palette.text_secondary),
                    );
                } else {
                    let series = [(stats.tempo.clone(), palette.deck_a)];
                    bar_chart(ui, palette, &tempo_labels, &series, 170.0);
                }
            });
        };
        let keys = |ui: &mut egui::Ui| {
            theme::card_frame(ui, palette, |ui| {
                ui.set_min_width(ui.available_width());
                let note = if stats.other_keys > 0 {
                    format!(
                        "Tracks per Camelot number; {} with a key in another notation",
                        grouped(stats.other_keys)
                    )
                } else {
                    "Tracks per Camelot number".to_string()
                };
                section(ui, palette, "Keys", &note);
                if minor.iter().chain(&major).all(|n| *n == 0) {
                    ui.label(
                        RichText::new("No track has a Camelot key yet.")
                            .color(palette.text_secondary),
                    );
                } else {
                    let series = [
                        (minor.clone(), palette.deck_a),
                        (major.clone(), palette.deck_b),
                    ];
                    bar_chart(ui, palette, &key_labels, &series, 154.0);
                    legend(
                        ui,
                        palette,
                        &[("A (minor)", palette.deck_a), ("B (major)", palette.deck_b)],
                    );
                }
            });
        };
        if ui.available_width() >= 900.0 {
            ui.columns(2, |columns| {
                tempo(&mut columns[0]);
                keys(&mut columns[1]);
            });
        } else {
            tempo(ui);
            ui.add_space(6.0);
            keys(ui);
        }
    }

    fn home_lists(&mut self, ui: &mut egui::Ui, palette: &SkinPalette, stats: &LibraryStats) {
        let added = |ui: &mut egui::Ui| {
            theme::card_frame(ui, palette, |ui| {
                ui.set_min_width(ui.available_width());
                section(ui, palette, "Added last", "");
                track_list(ui, palette, &stats.recently_added, "No tracks yet.");
            });
        };
        let played = |ui: &mut egui::Ui| {
            theme::card_frame(ui, palette, |ui| {
                ui.set_min_width(ui.available_width());
                section(ui, palette, "Most played", "In your DJCraft sets");
                track_list(
                    ui,
                    palette,
                    &stats.most_played,
                    "Nothing played yet. Tracks you load in a set are counted here.",
                );
            });
        };
        let genres = |ui: &mut egui::Ui| {
            theme::card_frame(ui, palette, |ui| {
                ui.set_min_width(ui.available_width());
                section(ui, palette, "Genres", "");
                if stats.genres.is_empty() {
                    ui.label(
                        RichText::new("No track has a genre yet.").color(palette.text_secondary),
                    );
                }
                let top = stats.genres.first().map_or(1, |g| g.1).max(1) as f32;
                for (genre, tracks) in &stats.genres {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [110.0, 16.0],
                            egui::Label::new(RichText::new(genre).color(palette.text_primary))
                                .truncate(),
                        );
                        let room = (ui.available_width() - 60.0).max(20.0);
                        let (bar, _) = ui.allocate_exact_size(
                            egui::vec2((room * *tracks as f32 / top).max(2.0), 10.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(bar, 2.0, palette.deck_b);
                        ui.label(
                            RichText::new(grouped(*tracks))
                                .monospace()
                                .color(palette.text_secondary),
                        );
                    });
                }
            });
        };
        if ui.available_width() >= 1000.0 {
            ui.columns(3, |columns| {
                added(&mut columns[0]);
                played(&mut columns[1]);
                genres(&mut columns[2]);
            });
        } else {
            added(ui);
            ui.add_space(6.0);
            played(ui);
            ui.add_space(6.0);
            genres(ui);
        }
    }

    fn home_system(&mut self, ui: &mut egui::Ui, palette: &SkinPalette, stats: &LibraryStats) {
        theme::card_frame(ui, palette, |ui| {
            ui.set_min_width(ui.available_width());
            section(ui, palette, "This session", "");
            let dropouts = self.audio_out.dropout_count();
            let mut rows: Vec<(bool, String)> = vec![(
                dropouts == 0,
                if dropouts == 0 {
                    "No audio dropouts since the start".to_string()
                } else {
                    format!("{} audio dropouts since the start", grouped(dropouts))
                },
            )];
            if self.audio_out.active {
                let latency = self
                    .audio_out
                    .buffer_latency_ms()
                    .map_or_else(String::new, |ms| format!(", buffer {ms:.1} ms"));
                rows.push((
                    !self.audio_out.stream_lost(),
                    format!("Output at {} Hz{latency}", self.audio_out.sample_rate),
                ));
            }
            if let Some(mapping) = &self.controller_mapping {
                rows.push((
                    mapping.report.problems.is_empty(),
                    format!("Controller mapping: {}", mapping.report.name),
                ));
            }
            match &stats.last_set {
                Some(set) => rows.push((
                    true,
                    format!(
                        "Last set: {} tracks, {} to {}",
                        grouped(set.tracks),
                        short_time(&set.started_utc),
                        short_time(&set.ended_utc)
                    ),
                )),
                None => rows.push((true, "Last set: none yet".to_string())),
            }
            ui.horizontal_wrapped(|ui| {
                for (ok, text) in &rows {
                    theme::status_dot(ui, *ok);
                    ui.label(RichText::new(text).color(palette.text_primary));
                    ui.add_space(14.0);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_grouped_in_thousands() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1000), "1,000");
        assert_eq!(grouped(12909), "12,909");
        assert_eq!(grouped(1234567), "1,234,567");
    }

    #[test]
    fn music_length_picks_a_fitting_unit() {
        assert_eq!(music_length(0.0), ("0".to_string(), "minutes of music"));
        assert_eq!(music_length(1800.0), ("30".to_string(), "minutes of music"));
        assert_eq!(music_length(5400.0), ("1.5".to_string(), "hours of music"));
        assert_eq!(
            music_length(3600.0 * 72.0),
            ("3.0".to_string(), "days of music")
        );
    }

    #[test]
    fn times_are_shortened_and_odd_text_is_kept() {
        assert_eq!(
            short_time("2026-12-23T20:15:42.123+00:00"),
            "2026-12-23 20:15 UTC"
        );
        assert_eq!(short_time("soon"), "soon");
        assert_eq!(percent(0.256), "26%");
    }
}
