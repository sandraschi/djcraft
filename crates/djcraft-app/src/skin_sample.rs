#![forbid(unsafe_code)]
//! The sample skin with images. Its atlas is drawn here by code, so no image file ships with
//! DJCraft: stand-in art that shows every kind of region a skin can name.

use egui::{Color32, ColorImage};

use crate::skin_art::{ArtDoc, ButtonDoc, CardDoc, KnobDoc, PadDoc, PlatterDoc, SlideDoc};

const WIDTH: usize = 512;
const HEIGHT: usize = 448;

// Regions of the atlas, `[x, y, width, height]`. Every shape keeps two clear pixels to the
// edge of its region so that neighbours do not bleed into it when the image is scaled.
const KNOB_BODY: [u32; 4] = [0, 0, 128, 128];
const KNOB_POINTER: [u32; 4] = [128, 0, 128, 128];
const PAD_OFF: [u32; 4] = [256, 0, 64, 56];
const PAD_ON: [u32; 4] = [320, 0, 64, 56];
const PAD_HOVER: [u32; 4] = [384, 0, 64, 56];
const PAD_PRESSED: [u32; 4] = [448, 0, 64, 56];
const CARD: [u32; 4] = [256, 64, 64, 64];
const FADER_CAP: [u32; 4] = [320, 64, 56, 32];
const XF_TRACK: [u32; 4] = [320, 100, 64, 24];
const XF_CAP: [u32; 4] = [384, 64, 36, 56];
const FADER_TRACK: [u32; 4] = [432, 64, 24, 64];
const DISC: [u32; 4] = [0, 128, 256, 256];
const OVERLAY: [u32; 4] = [256, 128, 256, 256];
const BUTTON_OFF: [u32; 4] = [0, 384, 64, 40];
const BUTTON_ON: [u32; 4] = [64, 384, 64, 40];
const BUTTON_HOVER: [u32; 4] = [128, 384, 64, 40];
const BUTTON_PRESSED: [u32; 4] = [192, 384, 64, 40];

/// Straight (not premultiplied) red, green, blue, alpha in 0..1.
type Rgba = [f32; 4];
const CLEAR: Rgba = [0.0; 4];

fn grey(value: f32) -> Rgba {
    [value, value, value, 1.0]
}

/// Slightly blue grey, as bare metal looks under club light.
fn steel(value: f32) -> Rgba {
    [value * 0.96, value, value * 1.05, 1.0]
}

/// Fills `region` of the image: `shade` gets the position in pixels from the top left of the
/// region and is sampled 4 x 4 times per pixel for smooth edges.
fn fill(rgba: &mut [u8], region: [u32; 4], shade: &dyn Fn(f32, f32) -> Rgba) {
    const GRID: usize = 4;
    let [left, top, width, height] = region.map(|v| v as usize);
    for py in 0..height {
        for px in 0..width {
            let mut sum = [0.0_f32; 4];
            for sy in 0..GRID {
                for sx in 0..GRID {
                    let x = px as f32 + (sx as f32 + 0.5) / GRID as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / GRID as f32;
                    let [r, g, b, a] = shade(x, y);
                    sum[0] += r * a;
                    sum[1] += g * a;
                    sum[2] += b * a;
                    sum[3] += a;
                }
            }
            let to_byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let pixel = if sum[3] <= 0.0 {
                [0, 0, 0, 0]
            } else {
                [
                    to_byte(sum[0] / sum[3]),
                    to_byte(sum[1] / sum[3]),
                    to_byte(sum[2] / sum[3]),
                    to_byte(sum[3] / (GRID * GRID) as f32),
                ]
            };
            let at = ((top + py) * WIDTH + left + px) * 4;
            rgba[at..at + 4].copy_from_slice(&pixel);
        }
    }
}

/// Distance to the edge of a rounded rectangle that fills `w` x `h` except for `inset`
/// pixels on every side: negative inside, positive outside.
fn round_box(x: f32, y: f32, w: f32, h: f32, inset: f32, radius: f32) -> f32 {
    let qx = (x - w / 2.0).abs() - (w / 2.0 - inset - radius);
    let qy = (y - h / 2.0).abs() - (h / 2.0 - inset - radius);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius
}

/// A machined metal cap: knurled grip ring, a groove, a brushed top lit from above.
/// `x`, `y` are in cap radii from the centre.
fn knob_body(x: f32, y: f32) -> Rgba {
    let r = (x * x + y * y).sqrt();
    if r > 0.985 {
        return CLEAR;
    }
    let angle = y.atan2(x);
    // Light from the top left.
    let lit = (0.5 - 0.5 * (0.45 * x + 0.89 * y)).clamp(0.0, 1.0);
    steel(if r > 0.84 {
        // Grip ring: 40 ridges, darker towards the outer edge.
        let ridge = 0.5 + 0.5 * (angle * 40.0).cos();
        let falloff = 1.0 - ((r - 0.84) / 0.145).clamp(0.0, 1.0) * 0.55;
        (0.10 + 0.20 * ridge * lit + 0.10 * lit) * falloff
    } else if r > 0.79 {
        0.035
    } else {
        // Brushed top: bright streaks along one axis, as turned metal shows.
        let streak = (2.0 * angle - 0.9).cos().abs().powf(6.0);
        let bevel = ((0.79 - r) / 0.06).clamp(0.0, 1.0);
        let base = 0.20 + 0.26 * lit + 0.30 * streak * (0.35 + 0.65 * lit);
        base * (0.55 + 0.45 * bevel)
    })
}

/// A white pointer line near the rim, pointing up, with a soft dark edge so it reads on the
/// bright streaks of the cap.
fn knob_pointer(x: f32, y: f32) -> Rgba {
    // Distance to the segment from (0, -0.30) to (0, -0.70).
    let nearest_y = y.clamp(-0.70, -0.30);
    let d = (x * x + (y - nearest_y).powi(2)).sqrt();
    if d < 0.055 {
        grey(1.0)
    } else if d < 0.10 {
        [0.0, 0.0, 0.0, 0.55 * (1.0 - (d - 0.055) / 0.045)]
    } else {
        CLEAR
    }
}

/// A rubber pad in greys (it is multiplied by the pad colour): a bright rim around a body
/// whose brightness is `top` at the top and `bottom` at the bottom.
fn pad(x: f32, y: f32, top: f32, bottom: f32) -> Rgba {
    let (w, h) = (PAD_OFF[2] as f32, PAD_OFF[3] as f32);
    let d = round_box(x, y, w, h, 2.0, 10.0);
    if d > 0.0 {
        CLEAR
    } else if d > -3.0 {
        grey(0.92)
    } else if d > -4.5 {
        // A dark seam between rim and body.
        grey(top.min(bottom) * 0.6)
    } else {
        grey(top + (bottom - top) * (y / h))
    }
}

/// A key of the console: a dark outline, a body whose brightness is `top` at the top and
/// `bottom` at the bottom, and a thin lighter edge along the top where the light catches.
/// The lit key is drawn in greys with `tint` off; the others in steel.
fn button(x: f32, y: f32, top: f32, bottom: f32, tint: bool) -> Rgba {
    let (w, h) = (BUTTON_OFF[2] as f32, BUTTON_OFF[3] as f32);
    let colour: fn(f32) -> Rgba = if tint { steel } else { grey };
    let d = round_box(x, y, w, h, 2.0, 7.0);
    let body = top + (bottom - top) * (y / h);
    if d > 0.0 {
        CLEAR
    } else if d > -2.0 {
        colour(top.min(bottom) * 0.35)
    } else if d > -3.5 && y < h * 0.4 {
        colour((body + 0.16).min(1.0))
    } else {
        colour(body)
    }
}

/// A fader cap seen from above: ridged metal with a dark centre line across the travel.
/// `along` runs in the direction of travel, `across` at right angles to it.
fn cap(along: f32, across: f32, length: f32, width: f32) -> Rgba {
    let d = round_box(across, along, width, length, 2.0, 5.0);
    if d > 0.0 {
        CLEAR
    } else if d > -1.5 {
        steel(0.22)
    } else if (along - length / 2.0).abs() < 1.6 {
        grey(0.06)
    } else {
        let slope = 0.82 - 0.36 * (along / length);
        let ridge = if along.rem_euclid(5.0) < 1.3 {
            0.72
        } else {
            1.0
        };
        steel(slope * ridge)
    }
}

/// A recessed groove: dark, with a lit edge on the side away from the light.
fn track(along: f32, across: f32, length: f32, width: f32) -> Rgba {
    let groove = 10.0;
    let d = round_box(
        across - (width - groove) / 2.0,
        along,
        groove,
        length,
        1.0,
        4.0,
    );
    if d > 0.0 {
        CLEAR
    } else if d > -1.3 && across > width / 2.0 {
        steel(0.24)
    } else {
        grey(0.025)
    }
}

/// A plate for cards in the colours of the skin, with a bevel and a screw in each corner.
fn card(x: f32, y: f32, fill_colour: Rgba, border: Rgba) -> Rgba {
    let side = CARD[2] as f32;
    let d = round_box(x, y, side, side, 2.0, 12.0);
    if d > 0.0 {
        return CLEAR;
    }
    if d > -2.0 {
        return border;
    }
    for (sx, sy) in [
        (13.0, 13.0),
        (side - 13.0, 13.0),
        (13.0, side - 13.0),
        (side - 13.0, side - 13.0),
    ] {
        let (dx, dy) = (x - sx, y - sy);
        if dx * dx + dy * dy < 3.6 * 3.6 {
            // Screw head with a slot.
            let slot = (dx * 0.7 + dy * 0.7).abs() < 0.9;
            return steel(if slot { 0.05 } else { 0.34 - 0.03 * dy });
        }
    }
    // Light catches the top bevel; the plate darkens a little towards the bottom.
    let lift = if d > -3.5 && y < side / 2.0 {
        0.07
    } else {
        0.0
    };
    let shade = 0.012 - 0.024 * (y / side) + lift;
    [
        fill_colour[0] + shade,
        fill_colour[1] + shade,
        fill_colour[2] + shade,
        1.0,
    ]
}

/// The turning part of the platter: strobe dots on the rim, grooves, a white marker.
/// `x`, `y` are in platter radii from the centre; the marker points right (angle 0).
fn disc(x: f32, y: f32) -> Rgba {
    let r = (x * x + y * y).sqrt();
    if r > 0.985 {
        return CLEAR;
    }
    if y.abs() < 0.022 && (0.40..0.90).contains(&x) {
        return grey(0.93);
    }
    if r > 0.93 {
        let dot = (y.atan2(x) * 48.0).cos() > 0.55 && (0.945..0.972).contains(&r);
        return steel(if dot { 0.72 } else { 0.15 });
    }
    if r > 0.36 {
        return grey(0.035 + 0.028 * (0.5 + 0.5 * (r * 230.0).sin()));
    }
    steel(if r > 0.335 { 0.30 } else { 0.09 })
}

/// The still part on top of the platter: two soft light reflections across the grooves.
fn overlay(x: f32, y: f32) -> Rgba {
    let r = (x * x + y * y).sqrt();
    if !(0.37..0.925).contains(&r) {
        return CLEAR;
    }
    let edge = ((r - 0.37) / 0.05).min((0.925 - r) / 0.05).clamp(0.0, 1.0);
    let glint = (y.atan2(x) - 0.9).cos().abs().powi(12);
    [1.0, 1.0, 1.0, 0.17 * glint * edge]
}

fn rgba_of(colour: Color32) -> Rgba {
    let [r, g, b, _] = colour.to_array();
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

/// The atlas of the sample skin. The card plate is drawn in `card_fill` and `card_border`,
/// so text on it keeps the contrast the colours of the skin were checked for.
pub(crate) fn sample_atlas(card_fill: Color32, card_border: Color32) -> ColorImage {
    let mut rgba = vec![0_u8; WIDTH * HEIGHT * 4];
    let unit = |shade: fn(f32, f32) -> Rgba, side: u32| {
        let half = side as f32 / 2.0;
        move |x: f32, y: f32| shade((x - half) / half, (y - half) / half)
    };
    fill(&mut rgba, KNOB_BODY, &unit(knob_body, KNOB_BODY[2]));
    fill(
        &mut rgba,
        KNOB_POINTER,
        &unit(knob_pointer, KNOB_POINTER[2]),
    );
    fill(&mut rgba, PAD_OFF, &|x, y| pad(x, y, 0.24, 0.15));
    fill(&mut rgba, PAD_HOVER, &|x, y| pad(x, y, 0.40, 0.28));
    fill(&mut rgba, PAD_ON, &|x, y| pad(x, y, 1.0, 0.78));
    fill(&mut rgba, PAD_PRESSED, &|x, y| pad(x, y, 0.72, 0.95));
    let (plate, edge) = (rgba_of(card_fill), rgba_of(card_border));
    fill(&mut rgba, CARD, &|x, y| card(x, y, plate, edge));
    fill(&mut rgba, FADER_CAP, &|x, y| {
        cap(y, x, FADER_CAP[3] as f32, FADER_CAP[2] as f32)
    });
    fill(&mut rgba, XF_CAP, &|x, y| {
        cap(x, y, XF_CAP[2] as f32, XF_CAP[3] as f32)
    });
    fill(&mut rgba, FADER_TRACK, &|x, y| {
        track(y, x, FADER_TRACK[3] as f32, FADER_TRACK[2] as f32)
    });
    fill(&mut rgba, XF_TRACK, &|x, y| {
        track(x, y, XF_TRACK[2] as f32, XF_TRACK[3] as f32)
    });
    fill(&mut rgba, DISC, &unit(disc, DISC[2]));
    fill(&mut rgba, OVERLAY, &unit(overlay, OVERLAY[2]));
    fill(&mut rgba, BUTTON_OFF, &|x, y| {
        button(x, y, 0.30, 0.18, true)
    });
    fill(&mut rgba, BUTTON_HOVER, &|x, y| {
        button(x, y, 0.40, 0.26, true)
    });
    fill(&mut rgba, BUTTON_PRESSED, &|x, y| {
        button(x, y, 0.14, 0.24, true)
    });
    fill(&mut rgba, BUTTON_ON, &|x, y| button(x, y, 1.0, 0.80, false));
    ColorImage::from_rgba_unmultiplied([WIDTH, HEIGHT], &rgba)
}

/// The `art` entry that goes with [`sample_atlas`].
pub(crate) fn sample_art_doc() -> ArtDoc {
    ArtDoc {
        scale: 2.0,
        knob: Some(KnobDoc {
            body: KNOB_BODY,
            pointer: KNOB_POINTER,
        }),
        fader: Some(SlideDoc {
            track: FADER_TRACK,
            track_slice: [0, 12, 0, 12],
            cap: FADER_CAP,
        }),
        crossfader: Some(SlideDoc {
            track: XF_TRACK,
            track_slice: [12, 0, 12, 0],
            cap: XF_CAP,
        }),
        pad: Some(PadDoc {
            off: PAD_OFF,
            on: PAD_ON,
            hover: Some(PAD_HOVER),
            pressed: Some(PAD_PRESSED),
            slice: [16, 16, 16, 16],
        }),
        platter: Some(PlatterDoc {
            disc: DISC,
            overlay: Some(OVERLAY),
        }),
        card: Some(CardDoc {
            fill: CARD,
            slice: [24, 24, 24, 24],
            tile: false,
        }),
        button: Some(ButtonDoc {
            off: BUTTON_OFF,
            on: BUTTON_ON,
            hover: Some(BUTTON_HOVER),
            pressed: Some(BUTTON_PRESSED),
            slice: [12, 12, 12, 12],
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin_art::check_art;

    fn atlas() -> ColorImage {
        sample_atlas(Color32::from_rgb(20, 26, 34), Color32::from_rgb(60, 70, 90))
    }

    #[test]
    fn the_sample_art_fits_its_atlas_and_names_every_control() {
        let art = check_art(&sample_art_doc(), atlas()).expect("sample").art;
        assert!(art.knob.is_some() && art.fader.is_some() && art.crossfader.is_some());
        assert!(art.pad.is_some() && art.platter.is_some() && art.card.is_some());
        let button = art.button.expect("button");
        assert_eq!(button.off.size, egui::vec2(32.0, 20.0));
        assert_eq!(button.on.border, [6.0; 4]);
        // Sizes are in points: half the pixels at scale 2.
        let fader = art.fader.expect("fader");
        assert_eq!(fader.cap.size, egui::vec2(28.0, 16.0));
        assert_eq!(fader.track.border, [0.0, 6.0, 0.0, 6.0]);
    }

    #[test]
    fn the_sample_shapes_are_where_the_regions_say() {
        let atlas = atlas();
        assert_eq!(atlas.size, [WIDTH, HEIGHT]);
        let at = |region: [u32; 4], x: u32, y: u32| {
            atlas.pixels[(region[1] + y) as usize * WIDTH + (region[0] + x) as usize]
        };
        // Knob: clear corners, solid centre, brighter towards the light at the top.
        assert_eq!(at(KNOB_BODY, 0, 0).a(), 0);
        assert_eq!(at(KNOB_BODY, 64, 64).a(), 255);
        assert!(at(KNOB_BODY, 64, 40).r() > at(KNOB_BODY, 64, 90).r());
        // Pointer: white near the top centre, nothing at the centre or the bottom.
        assert_eq!(at(KNOB_POINTER, 64, 30).to_array(), [255, 255, 255, 255]);
        assert_eq!(at(KNOB_POINTER, 64, 64).a(), 0);
        assert_eq!(at(KNOB_POINTER, 64, 100).a(), 0);
        // Pads: a lit pad is much brighter than a dark one; both keep a clear edge.
        assert!(at(PAD_ON, 32, 28).r() > 200 && at(PAD_OFF, 32, 28).r() < 70);
        assert_eq!(at(PAD_ON, 0, 28).a(), 0);
        // Card: the plate has the colour it was given, give or take the shading.
        let plate = at(CARD, 32, 32);
        assert!(
            plate.r().abs_diff(20) < 6 && plate.b().abs_diff(34) < 6,
            "{plate:?}"
        );
        // Disc: white marker to the right of the centre, clear outside the circle.
        assert!(at(DISC, 128 + 80, 128).r() > 220);
        assert_eq!(at(DISC, 2, 2).a(), 0);
        // Overlay: clear over the hub, see-through over the grooves.
        assert_eq!(at(OVERLAY, 128, 128).a(), 0);
        assert!((0..256).all(|x| at(OVERLAY, x, 60).a() < 60));
        assert!((0..256).any(|x| at(OVERLAY, x, 60).a() > 10));
        // Buttons: the lit one is bright grey, the unlit one dark, both clear at the corner.
        let (lit, unlit) = (at(BUTTON_ON, 32, 20), at(BUTTON_OFF, 32, 20));
        assert!(lit.r() > 200 && lit.r() == lit.b(), "{lit:?}");
        assert!(unlit.r() < 90, "{unlit:?}");
        assert_eq!(at(BUTTON_OFF, 0, 0).a(), 0);
    }
}
