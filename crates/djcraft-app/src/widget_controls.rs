#![forbid(unsafe_code)]
//! The hardware controls of the console: rotary knob, channel fader, crossfader, performance
//! pads and jog platter. Each reserves its rectangle, reads the interaction and paints.

use djcraft_audio::DeckState;
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use crate::skin_draw::{paint_piece, paint_rotated, paint_sliced};
use crate::skins::SkinPalette;
use crate::widgets::{HotCueBehavior, HotCueMeta, PadGridAction, CUE_COLOR_SWATCHES};

/// Result of interacting with a custom-painted hardware knob or fader.
#[derive(Debug, Clone, Copy)]
pub struct ControlResponse {
    pub changed: bool,
    pub committed: bool,
}

/// Tactile rotary DJ potentiometer with 270-degree LED arc, vertical drag, and double-click reset.
#[allow(clippy::too_many_arguments)]
pub fn rotary_knob(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    default_val: f64,
    bipolar: bool,
    accent: Color32,
    palette: &SkinPalette,
) -> ControlResponse {
    let mut changed = false;
    let mut committed = false;

    ui.vertical(|ui| {
        let size = Vec2::new(48.0, 48.0);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Slider,
                ui.is_enabled(),
                format!("{label}: {:.2}", *value),
            )
        });

        if resp.double_clicked() {
            *value = default_val;
            changed = true;
            committed = true;
        } else if resp.dragged() {
            let delta = -resp.drag_delta().y as f64 * (max - min) / 140.0;
            *value = (*value + delta).clamp(min, max);
            changed = true;
        } else if resp.has_focus() {
            let step = (max - min) / 40.0;
            let (inc, dec, rst) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowUp) || i.key_pressed(egui::Key::ArrowRight),
                    i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowLeft),
                    i.key_pressed(egui::Key::Home) || i.key_pressed(egui::Key::Num0),
                )
            });
            if inc {
                *value = (*value + step).clamp(min, max);
                changed = true;
                committed = true;
            } else if dec {
                *value = (*value - step).clamp(min, max);
                changed = true;
                committed = true;
            } else if rst {
                *value = default_val;
                changed = true;
                committed = true;
            }
        }
        if resp.drag_stopped() {
            committed = true;
        }

        let painter = ui.painter_at(rect);
        let center = rect.center();
        let radius = 17.0_f32;
        let norm = ((*value - min) / (max - min).max(1e-9)).clamp(0.0, 1.0) as f32;

        // 270-degree arc: 135 deg (bottom-left) clockwise to 405 deg (bottom-right)
        let start_deg = 135.0_f32;
        let sweep_deg = 270.0_f32;
        let arc_r = radius + 4.5;

        // Background LED track
        draw_arc(
            &painter,
            center,
            arc_r,
            start_deg,
            start_deg + sweep_deg,
            Stroke::new(3.0, palette.knob_track),
        );

        // Active LED arc (bipolar from 12 o'clock, or unipolar from start)
        let val_deg = start_deg + norm * sweep_deg;
        if bipolar {
            let mid_deg = start_deg + sweep_deg * 0.5;
            let (a0, a1) = if val_deg >= mid_deg {
                (mid_deg, val_deg)
            } else {
                (val_deg, mid_deg)
            };
            draw_arc(&painter, center, arc_r, a0, a1, Stroke::new(3.2, accent));
        } else {
            draw_arc(
                &painter,
                center,
                arc_r,
                start_deg,
                val_deg,
                Stroke::new(3.2, accent),
            );
        }

        if let Some(art) = palette.art.knob {
            // Cap and pointer from the skin image; the value arc above stays painted, so it
            // keeps the colour of its deck.
            let cap = egui::Rect::from_center_size(center, Vec2::splat(radius * 2.0));
            painter.image(palette.art.texture, cap, art.body, Color32::WHITE);
            let mut pointer = egui::Mesh::with_texture(palette.art.texture);
            pointer.add_rect_with_uv(cap, art.pointer, Color32::WHITE);
            // The pointer is drawn pointing up, which is -90 degrees on screen.
            pointer.rotate(
                egui::emath::Rot2::from_angle((val_deg + 90.0).to_radians()),
                center,
            );
            painter.add(egui::Shape::mesh(pointer));
            if resp.hovered() || resp.dragged() {
                painter.circle_stroke(center, radius + 0.5, Stroke::new(1.2, accent));
            }
        } else {
            // Knob cap body + highlight rim
            painter.circle_filled(center, radius, palette.knob_body);
            painter.circle_stroke(
                center,
                radius,
                Stroke::new(
                    1.5,
                    if resp.hovered() || resp.dragged() {
                        accent
                    } else {
                        palette.card_border
                    },
                ),
            );

            // Pointer notch
            let rad = val_deg.to_radians();
            let dir = Vec2::new(rad.cos(), rad.sin());
            painter.line_segment(
                [center + dir * 4.0, center + dir * (radius - 2.5)],
                Stroke::new(2.4, palette.text_primary),
            );
        }

        ui.label(
            egui::RichText::new(label)
                .size(11.0)
                .color(palette.text_secondary),
        );
    });

    ControlResponse { changed, committed }
}

fn draw_arc(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    start_deg: f32,
    end_deg: f32,
    stroke: Stroke,
) {
    let steps = 24usize;
    let span = end_deg - start_deg;
    if span.abs() < 0.5 {
        return;
    }
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let deg = start_deg + span * (i as f32 / steps as f32);
            let r = deg.to_radians();
            center + Vec2::new(r.cos(), r.sin()) * radius
        })
        .collect();
    painter.add(egui::Shape::line(pts, stroke));
}

/// Tactile vertical club fader (channel volume or tempo/pitch) with tick scale and metallic cap.
#[allow(clippy::too_many_arguments)]
pub fn vertical_fader(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    default_val: f64,
    height: f32,
    accent: Color32,
    palette: &SkinPalette,
) -> ControlResponse {
    let mut changed = false;
    let mut committed = false;

    ui.vertical(|ui| {
        let size = Vec2::new(38.0, height);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());

        let pad_y = 12.0_f32;
        let track_top = rect.top() + pad_y;
        let track_bot = rect.bottom() - pad_y;
        let track_h = (track_bot - track_top).max(1.0);

        if resp.double_clicked() {
            *value = default_val;
            changed = true;
            committed = true;
        } else if resp.dragged() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let norm = ((track_bot - pos.y) / track_h).clamp(0.0, 1.0) as f64;
                *value = min + norm * (max - min);
                changed = true;
            }
        }
        if resp.drag_stopped() {
            committed = true;
        }

        let painter = ui.painter_at(rect);
        let cx = rect.center().x;

        // Tick marks on left & right of fader rail
        for i in 0..=8 {
            let y = track_top + (i as f32 / 8.0) * track_h;
            let len = if i == 4 { 7.0 } else { 4.0 };
            let col = if i == 4 { accent } else { palette.card_border };
            painter.line_segment(
                [Pos2::new(cx - 14.0, y), Pos2::new(cx - 14.0 + len, y)],
                Stroke::new(1.0, col),
            );
            painter.line_segment(
                [Pos2::new(cx + 14.0 - len, y), Pos2::new(cx + 14.0, y)],
                Stroke::new(1.0, col),
            );
        }

        // Recessed fader slot
        if let Some(art) = palette.art.fader {
            // The track image reaches a little past both ends of the travel.
            let slot = Rect::from_center_size(
                Pos2::new(cx, rect.center().y),
                Vec2::new(art.track.size.x, track_h + 8.0),
            );
            paint_sliced(
                &painter,
                palette.art.texture,
                slot,
                &art.track,
                Color32::WHITE,
            );
        } else {
            let slot =
                Rect::from_center_size(Pos2::new(cx, rect.center().y), Vec2::new(6.0, track_h));
            painter.rect_filled(slot, CornerRadius::same(3), palette.fader_slot);
        }

        // Active fill bar below cap
        let norm = ((*value - min) / (max - min).max(1e-9)).clamp(0.0, 1.0) as f32;
        let cap_y = track_bot - norm * track_h;
        let fill = Rect::from_min_max(Pos2::new(cx - 2.0, cap_y), Pos2::new(cx + 2.0, track_bot));
        painter.rect_filled(fill, CornerRadius::same(2), accent);

        // Brushed metallic fader cap
        if let Some(art) = palette.art.fader {
            paint_piece(
                &painter,
                palette.art.texture,
                Pos2::new(cx, cap_y),
                &art.cap,
            );
        } else {
            let cap = Rect::from_center_size(Pos2::new(cx, cap_y), Vec2::new(26.0, 14.0));
            painter.rect(
                cap,
                CornerRadius::same(3),
                palette.fader_cap,
                Stroke::new(1.2, palette.canvas),
                StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    Pos2::new(cap.left() + 3.0, cap_y),
                    Pos2::new(cap.right() - 3.0, cap_y),
                ],
                Stroke::new(2.0, palette.canvas),
            );
        }

        ui.label(
            egui::RichText::new(label)
                .size(10.5)
                .color(palette.text_secondary),
        );
    });

    ControlResponse { changed, committed }
}

/// Battle-style horizontal MAG FOUR club crossfader (-1.0 Deck A .. +1.0 Deck B).
pub fn club_crossfader(
    ui: &mut egui::Ui,
    value: &mut f64,
    palette: &SkinPalette,
) -> ControlResponse {
    let mut changed = false;
    let mut committed = false;

    let desired = Vec2::new(ui.available_width().clamp(180.0, 340.0), 34.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click_and_drag());
    let pad_x = 18.0_f32;
    let left_x = rect.left() + pad_x;
    let right_x = rect.right() - pad_x;
    let span = (right_x - left_x).max(1.0);

    if resp.double_clicked() {
        *value = 0.0;
        changed = true;
        committed = true;
    } else if resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let norm = ((pos.x - left_x) / span).clamp(0.0, 1.0) as f64;
            *value = norm * 2.0 - 1.0;
            changed = true;
        }
    }
    if resp.drag_stopped() {
        committed = true;
    }

    let painter = ui.painter_at(rect);
    let cy = rect.center().y;

    // Recessed rail + center zero marker
    if let Some(art) = palette.art.crossfader {
        let rail = Rect::from_center_size(rect.center(), Vec2::new(span + 8.0, art.track.size.y));
        paint_sliced(
            &painter,
            palette.art.texture,
            rail,
            &art.track,
            Color32::WHITE,
        );
    } else {
        let rail = Rect::from_center_size(rect.center(), Vec2::new(span + 8.0, 8.0));
        painter.rect_filled(rail, CornerRadius::same(4), palette.fader_slot);
    }
    painter.line_segment(
        [
            Pos2::new(rect.center().x, rect.top() + 3.0),
            Pos2::new(rect.center().x, rect.bottom() - 3.0),
        ],
        Stroke::new(1.5, palette.card_border),
    );

    // Side labels A / B
    painter.text(
        Pos2::new(rect.left() + 6.0, cy),
        Align2::CENTER_CENTER,
        "A",
        FontId::monospace(11.0),
        palette.deck_a,
    );
    painter.text(
        Pos2::new(rect.right() - 6.0, cy),
        Align2::CENTER_CENTER,
        "B",
        FontId::monospace(11.0),
        palette.deck_b,
    );

    // Crossfader cap
    let norm = ((*value + 1.0) * 0.5).clamp(0.0, 1.0) as f32;
    let cap_x = left_x + norm * span;
    if let Some(art) = palette.art.crossfader {
        paint_piece(
            &painter,
            palette.art.texture,
            Pos2::new(cap_x, cy),
            &art.cap,
        );
    } else {
        let cap = Rect::from_center_size(Pos2::new(cap_x, cy), Vec2::new(18.0, 26.0));
        painter.rect(
            cap,
            CornerRadius::same(3),
            palette.fader_cap,
            Stroke::new(1.5, palette.canvas),
            StrokeKind::Inside,
        );
        painter.line_segment(
            [
                Pos2::new(cap_x, cap.top() + 3.0),
                Pos2::new(cap_x, cap.bottom() - 3.0),
            ],
            Stroke::new(2.0, palette.canvas),
        );
    }

    ControlResponse { changed, committed }
}

/// 8 RGB backlit MPC-style performance pads per deck.
/// Right-click CUE 1..4 to rename, recolor, set behavior (Gate/Auto-Loop/Pause), or clear.
pub fn performance_pads_grid(
    ui: &mut egui::Ui,
    deck: &DeckState,
    palette: &SkinPalette,
    cue_metas: &mut [HotCueMeta; 4],
) -> PadGridAction {
    let active = [
        deck.hot_cue_seconds[0].is_some(),
        deck.hot_cue_seconds[1].is_some(),
        deck.hot_cue_seconds[2].is_some(),
        deck.hot_cue_seconds[3].is_some(),
        deck.loop_bars == Some(4),
        deck.loop_bars == Some(8),
        deck.eq_low <= 0.01,
        deck.stem_vocals_gain <= 0.01,
    ];
    let static_labels = ["LOOP 4", "LOOP 8", "KILL B", "KILL V"];

    let mut action = PadGridAction::default();
    for row in 0..2 {
        ui.horizontal(|ui| {
            for col in 0..4 {
                let idx = row * 4 + col;
                let pad_col = if idx < 4 {
                    cue_metas[idx].resolved_color(idx, palette)
                } else {
                    palette.pad_colors[idx]
                };
                let label_text = if idx < 4 {
                    cue_metas[idx].display_label(idx)
                } else {
                    static_labels[idx - 4].to_string()
                };
                let is_on = active[idx];
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(62.0, 28.0), Sense::click());
                let painter = ui.painter_at(rect);
                if let Some(art) = palette.art.pad {
                    // One grey image per state, multiplied by the colour of the pad.
                    let state = if resp.is_pointer_button_down_on() {
                        art.pressed.unwrap_or(art.on)
                    } else if is_on {
                        art.on
                    } else if resp.hovered() {
                        art.hover.unwrap_or(art.off)
                    } else {
                        art.off
                    };
                    paint_sliced(&painter, palette.art.texture, rect, &state, pad_col);
                } else {
                    let fill = if is_on {
                        Color32::from_rgba_unmultiplied(pad_col.r(), pad_col.g(), pad_col.b(), 205)
                    } else {
                        Color32::from_rgba_unmultiplied(pad_col.r(), pad_col.g(), pad_col.b(), 44)
                    };
                    painter.rect(
                        rect,
                        CornerRadius::same(5),
                        fill,
                        Stroke::new(if is_on || resp.hovered() { 2.2 } else { 1.3 }, pad_col),
                        StrokeKind::Inside,
                    );
                }
                let txt_col = if is_on {
                    Color32::BLACK
                } else {
                    palette.text_primary
                };
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    &label_text,
                    FontId::monospace(10.0),
                    txt_col,
                );
                if idx < 4 {
                    let meta = &mut cue_metas[idx];
                    if resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed())
                    {
                        action.pressed_cue = Some(idx);
                    }
                    if resp.clicked() {
                        action.clicked = Some(idx);
                    }
                    if meta.behavior == HotCueBehavior::GateHold
                        && resp.hovered()
                        && ui.input(|i| i.pointer.primary_released())
                    {
                        action.released_cue = Some(idx);
                    }
                    resp.clone().on_hover_text(format!(
                        "{} -- Left-click: trigger/set | Right-click: rename, color & behavior",
                        meta.behavior.label()
                    ));
                    resp.context_menu(|ui| {
                        let mut meta_dirty = false;
                        ui.strong(format!("Hot Cue {} Settings", idx + 1));
                        ui.horizontal(|ui| {
                            ui.label("Name:");
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut meta.label)
                                        .desired_width(110.0)
                                        .hint_text("Intro, Drop..."),
                                )
                                .changed()
                            {
                                meta_dirty = true;
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            for preset in ["Intro", "Drop", "Break", "Vocal", "Outro"] {
                                if ui.small_button(preset).clicked() {
                                    meta.label = preset.to_string();
                                    meta_dirty = true;
                                }
                            }
                        });
                        ui.separator();
                        ui.label("Color:");
                        ui.horizontal_wrapped(|ui| {
                            for (cname, rgb) in CUE_COLOR_SWATCHES {
                                let c = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                                let b = egui::Button::new(" ")
                                    .min_size(Vec2::new(18.0, 18.0))
                                    .fill(c);
                                if ui.add(b).on_hover_text(cname).clicked() {
                                    meta.color = Some(rgb);
                                    meta_dirty = true;
                                }
                            }
                            if ui.small_button("Auto").clicked() {
                                meta.color = None;
                                meta_dirty = true;
                            }
                        });
                        ui.separator();
                        ui.label("Behavior:");
                        for beh in HotCueBehavior::ALL {
                            if ui
                                .selectable_value(&mut meta.behavior, beh, beh.label())
                                .changed()
                            {
                                meta_dirty = true;
                            }
                        }
                        if meta_dirty {
                            action.meta_changed_cue = Some(idx);
                        }
                        ui.separator();
                        if ui.button("Clear Hot Cue").clicked() {
                            action.cleared_cue = Some(idx);
                            ui.close();
                        }
                    });
                } else if resp.clicked() {
                    action.clicked = Some(idx);
                }
            }
        });
    }
    action
}

/// Live scratch interaction output from the motorized vinyl platter.
#[derive(Debug, Clone, Copy, Default)]
pub struct PlatterResponse {
    pub scratch_velocity: Option<f64>,
    pub angle_delta: f32,
}

/// Paint an interactive motorized vinyl jog platter with live scratching.
pub fn paint_platter(
    ui: &mut egui::Ui,
    angle: f32,
    accent: Color32,
    is_playing: bool,
    bpm: Option<f64>,
    palette: &SkinPalette,
) -> PlatterResponse {
    paint_platter_sized(ui, angle, accent, is_playing, bpm, 134.0, palette)
}

/// Paint an interactive motorized vinyl jog platter at a custom diameter (e.g. 76px compact or 134px full).
pub fn paint_platter_sized(
    ui: &mut egui::Ui,
    angle: f32,
    accent: Color32,
    is_playing: bool,
    bpm: Option<f64>,
    diameter: f32,
    palette: &SkinPalette,
) -> PlatterResponse {
    let art = &palette.art;
    let diameter = diameter.max(52.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click_and_drag());
    let mut out = PlatterResponse::default();
    let scratching = resp.dragged() || resp.is_pointer_button_down_on();
    if scratching {
        let d = resp.drag_delta();
        // Horizontal drag (plus slight vertical component) drives forward/reverse vinyl scratch
        let vel = ((d.x - d.y * 0.25) as f64 * 0.16).clamp(-4.0, 4.0);
        out.scratch_velocity = Some(vel);
        out.angle_delta = (vel as f32) * 0.14;
    }

    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = diameter * 0.462;
    let scale = diameter / 134.0;

    let disc_art = art.platter;
    if let Some(platter) = disc_art {
        // The disc turns with the record; the overlay (light on the grooves) stays put.
        let disc = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
        paint_rotated(&painter, art.texture, disc, platter.disc, angle);
        if let Some(overlay) = platter.overlay {
            painter.image(art.texture, disc, overlay, Color32::WHITE);
        }
    } else {
        painter.circle_filled(center, radius, Color32::from_rgb(14, 16, 22));
    }
    let ring_color = if scratching {
        Color32::from_rgb(255, 255, 255)
    } else if is_playing {
        accent
    } else if disc_art.is_some() {
        // A skin with its own record: the resting ring takes the colour of its borders.
        palette.card_border
    } else {
        Color32::from_rgb(72, 84, 108)
    };
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(if scratching { 3.2 } else { 2.4 }, ring_color),
    );

    let tick_count = match disc_art {
        Some(_) => 0,
        None if diameter < 96.0 => 16,
        None => 24,
    };
    for i in 0..tick_count {
        let a = angle * 0.5 + (i as f32) * std::f32::consts::TAU / (tick_count as f32);
        let p = center + Vec2::new(a.cos(), a.sin()) * (radius - 4.5 * scale.max(0.65));
        painter.circle_filled(p, (1.4 * scale).max(0.9), Color32::from_rgb(140, 152, 176));
    }

    let grooves: &[f32] = if disc_art.is_some() {
        &[]
    } else {
        &[47.0, 38.0, 30.0]
    };
    for &r_base in grooves {
        painter.circle_stroke(
            center,
            r_base * scale,
            Stroke::new(0.8, Color32::from_rgb(36, 42, 56)),
        );
    }

    let hub_r = 22.0 * scale;
    painter.circle_filled(center, hub_r, palette.meter_well());
    painter.circle_stroke(center, hub_r, Stroke::new(1.4, accent));
    let bpm_txt = if scratching {
        "SCRATCH".to_string()
    } else {
        bpm.map(|b| format!("{b:.1}"))
            .unwrap_or_else(|| "---".to_string())
    };
    painter.text(
        center,
        Align2::CENTER_CENTER,
        bpm_txt,
        FontId::monospace(if scratching {
            (9.5 * scale).max(7.5)
        } else {
            (11.5 * scale).max(9.0)
        }),
        palette.meter_text(),
    );

    if disc_art.is_none() {
        let dir = Vec2::new(angle.cos(), angle.sin());
        painter.line_segment(
            [
                center + dir * (hub_r + 1.5),
                center + dir * (radius - 6.0 * scale.max(0.65)),
            ],
            Stroke::new((3.2 * scale).max(2.0), accent),
        );
    }

    let _ = resp.on_hover_text("Drag platter left/right to vinyl-scratch (forward & reverse)");
    out
}
