#![forbid(unsafe_code)]
//! "Warm Vintage": the first art set of DJCraft's own, drawn by code. Walnut plates with a
//! brass inlay, cream knobs and fader caps, dark bakelite keys and a record with a cream
//! label. Light comes from the top left on every piece.

use egui::ColorImage;

use crate::skin_art::{ArtDoc, ButtonDoc, CardDoc, KnobDoc, PadDoc, PlatterDoc, SlideDoc};
use crate::skin_paint::{colour32, grey, lit, mix, rgb, round_box, Canvas, Rgba, CLEAR};
use crate::skins::{SkinId, SkinPalette};

pub(crate) const ID: &str = "warm-vintage";
pub(crate) const NAME: &str = "Warm Vintage";

/// The same skin with its pieces modelled and rendered in Blender by
/// `tools/skin-art/warm_vintage_3d.py`. It has the regions and colours of the vector set.
pub(crate) const ID_3D: &str = "warm-vintage-3d";
pub(crate) const NAME_3D: &str = "Warm Vintage (3D)";
/// The rendered atlas, as the PNG file the script wrote.
pub(crate) const ATLAS_3D_PNG: &[u8] = include_bytes!("../assets/skins/warm-vintage-3d/atlas.png");

/// The same skin painted: `tools/skin-art/warm_vintage_painted.py` hands every rendered
/// piece to an image model (FLUX.2 klein 4B in ComfyUI) to repaint in gouache and keeps
/// the outlines, so regions and colours are again those of the vector set.
pub(crate) const ID_PAINTED: &str = "warm-vintage-painted";
pub(crate) const NAME_PAINTED: &str = "Warm Vintage (painted)";
/// The painted atlas, as the PNG file the script wrote.
pub(crate) const ATLAS_PAINTED_PNG: &[u8] =
    include_bytes!("../assets/skins/warm-vintage-painted/atlas.png");

const WIDTH: usize = 1024;
const HEIGHT: usize = 640;

// Regions of the atlas, `[x, y, width, height]`. Every shape keeps two clear pixels to the
// edge of its region so that neighbours do not bleed into it when the image is scaled.
const DISC: [u32; 4] = [0, 0, 384, 384];
const OVERLAY: [u32; 4] = [384, 0, 384, 384];
const KNOB_BODY: [u32; 4] = [768, 0, 160, 160];
const KNOB_POINTER: [u32; 4] = [768, 160, 160, 160];
const CARD: [u32; 4] = [0, 384, 256, 256];
const PAD_OFF: [u32; 4] = [256, 384, 80, 64];
const PAD_ON: [u32; 4] = [336, 384, 80, 64];
const PAD_HOVER: [u32; 4] = [416, 384, 80, 64];
const PAD_PRESSED: [u32; 4] = [496, 384, 80, 64];
const BUTTON_OFF: [u32; 4] = [256, 456, 72, 44];
const BUTTON_ON: [u32; 4] = [328, 456, 72, 44];
const BUTTON_HOVER: [u32; 4] = [400, 456, 72, 44];
const BUTTON_PRESSED: [u32; 4] = [472, 456, 72, 44];
const FADER_CAP: [u32; 4] = [576, 384, 64, 40];
const XF_CAP: [u32; 4] = [640, 384, 40, 64];
const FADER_TRACK: [u32; 4] = [688, 384, 24, 80];
const XF_TRACK: [u32; 4] = [576, 456, 80, 24];

// Materials.
const WALNUT: u32 = 0x3A2616;
const BRASS: u32 = 0xB08D4F;
const CREAM: u32 = 0xEFE3CB;
const BAKELITE: u32 = 0x2B1D12;
const INK: u32 = 0x1A110A;

/// The colours that go with the art. Card fill is the walnut of the plates and the unlit
/// keys are darker than it, so the cream text keeps its contrast on both.
pub(crate) fn palette() -> SkinPalette {
    SkinPalette {
        is_light: false,
        canvas: colour32(0x140D08),
        chassis: colour32(0x21160E),
        card_fill: colour32(WALNUT),
        card_border: colour32(BRASS),
        text_primary: colour32(0xF6EBD6),
        text_secondary: colour32(0xD2BE9B),
        deck_a: colour32(0xF2A93B),
        deck_b: colour32(0x6FC3B2),
        deck_c: colour32(0xB9C458),
        deck_d: colour32(0xE2714A),
        knob_body: colour32(BAKELITE),
        knob_track: colour32(INK),
        fader_slot: colour32(0x120B06),
        fader_cap: colour32(CREAM),
        pad_colors: [
            colour32(0xD9534F),
            colour32(0xE2863B),
            colour32(0xE8B53C),
            colour32(0x9BB04A),
            colour32(0x5FAF9B),
            colour32(0x5B8FB9),
            colour32(0x8E6FB0),
            colour32(0xC9648F),
        ],
        ..SkinId::CarbonDeck.palette()
    }
}

/// How much light a surface tilted by (`x`, `y`) from flat catches: 0 in shadow, 1 facing
/// the light at the top left.
fn light(x: f32, y: f32) -> f32 {
    (0.5 - 0.5 * (0.55 * x + 0.83 * y)).clamp(0.0, 1.0)
}

/// Polished brass: a base tone with a bright band where it faces the light.
fn brass(facing: f32) -> Rgba {
    mix(lit(rgb(BRASS), 0.55), rgb(0xF1D9A0), facing.powf(1.6))
}

/// Walnut with a quiet grain. The plate is stretched to the size of each card, so the
/// grain is long soft bands and never fine lines that would smear.
fn walnut(x: f32, y: f32) -> Rgba {
    let wave = (y * 0.11 + 1.6 * (x * 0.017 + y * 0.008).sin()).sin();
    let band = (y * 0.031 + 0.7).sin();
    lit(rgb(WALNUT), 1.0 + 0.055 * wave + 0.05 * band)
}

/// A card: walnut with a dark edge, a thin brass inlay and a soft shadow inside it.
fn card(x: f32, y: f32) -> Rgba {
    let side = CARD[2] as f32;
    let d = round_box(x, y, side, side, 2.0, 16.0);
    if d > 0.0 {
        return CLEAR;
    }
    if d > -2.5 {
        return rgb(INK);
    }
    let wood = walnut(x, y);
    // Lacquer: the plate is rounded over at its edge, lit at the top and shaded below.
    let near_edge = 1.0 - ((-d - 2.5) / 5.0).clamp(0.0, 1.0);
    let wood = lit(
        wood,
        1.0 + near_edge * if y < side / 2.0 { 0.10 } else { -0.10 },
    );
    if (-11.0..-8.0).contains(&d) {
        // The inlay follows the edge; it is brighter where the edge faces the light.
        let facing = light((x - side / 2.0) / side * 2.0, (y - side / 2.0) / side * 2.0);
        return brass(0.25 + 0.6 * facing);
    }
    if (-13.0..-11.0).contains(&d) {
        return lit(wood, 0.78);
    }
    wood
}

/// A radio knob: a fluted bakelite skirt, a brass collar and a domed cream top.
/// `x`, `y` are in knob radii from the centre.
fn knob_body(x: f32, y: f32) -> Rgba {
    let r = (x * x + y * y).sqrt();
    if r > 0.975 {
        return CLEAR;
    }
    let angle = y.atan2(x);
    let facing = light(x, y);
    if r > 0.74 {
        // Skirt: 28 flutes, each a small rounded ridge, darker towards the bottom right.
        let flute = (0.5 + 0.5 * (angle * 28.0).cos()).powf(0.7);
        let rim = 1.0 - ((r - 0.74) / 0.235).clamp(0.0, 1.0) * 0.5;
        return lit(rgb(0x4A3322), (0.35 + 0.55 * flute * (0.4 + facing)) * rim);
    }
    if r > 0.70 {
        return rgb(INK);
    }
    if r > 0.60 {
        // Collar: the band of light runs around it.
        let ring = 0.5 + 0.5 * (2.0 * (angle + 0.75)).cos();
        return brass(0.15 + 0.85 * ring * (0.4 + 0.6 * facing));
    }
    // Dome: brightest a little towards the light, falling off to the edge.
    let (hx, hy) = (x + 0.14, y + 0.20);
    let glow = (1.0 - (hx * hx + hy * hy).sqrt() / 0.75).clamp(0.0, 1.0);
    let edge = ((0.60 - r) / 0.05).clamp(0.0, 1.0);
    lit(rgb(CREAM), (0.70 + 0.34 * glow) * (0.72 + 0.28 * edge))
}

/// The mark on the cream top: a dark line from near the centre to the collar, pointing up.
fn knob_pointer(x: f32, y: f32) -> Rgba {
    let nearest_y = y.clamp(-0.52, -0.14);
    let d = (x * x + (y - nearest_y).powi(2)).sqrt();
    if d < 0.05 {
        rgb(INK)
    } else {
        CLEAR
    }
}

/// A pad in greys (it is multiplied by the pad colour): a lamp behind frosted glass. The
/// glass glows from the middle; `glow` is the brightness there, `edge` near the rim.
fn pad(x: f32, y: f32, glow: f32, edge: f32) -> Rgba {
    let (w, h) = (PAD_OFF[2] as f32, PAD_OFF[3] as f32);
    let d = round_box(x, y, w, h, 2.0, 12.0);
    if d > 0.0 {
        return CLEAR;
    }
    if d > -3.0 {
        // The rim catches the light at the top and lies in shadow at the bottom.
        return grey(0.95 - 0.35 * (y / h));
    }
    if d > -4.5 {
        return grey(glow.min(edge) * 0.5);
    }
    let (cx, cy) = ((x - w / 2.0) / (w / 2.0), (y - h / 2.0) / (h / 2.0));
    let middle = (1.0 - (cx * cx + cy * cy).sqrt()).clamp(0.0, 1.0);
    grey(edge + (glow - edge) * middle.powf(0.8))
}

/// A key of the console. Unlit keys are bakelite of the colour `tone` with a brass rim; the
/// lit key (no `tone`) is in greys. The body runs from brightness `top` to `bottom`.
fn button(x: f32, y: f32, tone: Option<Rgba>, top: f32, bottom: f32) -> Rgba {
    let (w, h) = (BUTTON_OFF[2] as f32, BUTTON_OFF[3] as f32);
    let d = round_box(x, y, w, h, 2.0, 8.0);
    if d > 0.0 {
        return CLEAR;
    }
    let body = top + (bottom - top) * (y / h);
    match tone {
        Some(_) if d > -2.5 => brass(0.75 - 0.6 * (y / h)),
        Some(_) if d > -3.5 => rgb(INK),
        Some(tone) => lit(tone, body),
        None if d > -2.5 => grey(0.62 - 0.2 * (y / h)),
        None if d > -3.5 => grey(top.min(bottom) * 0.45),
        None => grey(body),
    }
}

/// A fader cap seen from above: cream bakelite with a brass line across the travel and
/// finger grooves. `along` runs in the direction of travel, `across` at right angles.
fn cap(along: f32, across: f32, length: f32, width: f32) -> Rgba {
    let d = round_box(across, along, width, length, 2.0, 6.0);
    if d > 0.0 {
        return CLEAR;
    }
    if d > -1.5 {
        return lit(rgb(BAKELITE), 0.9);
    }
    let middle = (along - length / 2.0).abs();
    if middle < 1.8 {
        return brass(0.7);
    }
    // The cap is highest in the middle of its travel and slopes away to both ends.
    let slope = 1.0 - 0.22 * (middle / (length / 2.0));
    let groove = if middle > 4.0 && (middle - 4.0).rem_euclid(5.0) < 1.2 {
        0.80
    } else {
        1.0
    };
    lit(rgb(CREAM), slope * groove)
}

/// A slot in the plate: dark, with a brass edge on the side away from the light.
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
    } else if d > -1.4 && across > width / 2.0 {
        brass(0.45)
    } else {
        rgb(0x0B0704)
    }
}

/// The turning part of the platter: a brass rim with strobe marks, grooves, a cream label
/// and a cream stripe. `x`, `y` are in platter radii; the stripe points right (angle 0).
fn disc(x: f32, y: f32) -> Rgba {
    let r = (x * x + y * y).sqrt();
    if r > 0.985 {
        return CLEAR;
    }
    let angle = y.atan2(x);
    if r > 0.925 {
        let mark = (angle * 60.0).cos() > 0.3 && (0.94..0.972).contains(&r);
        return if mark {
            rgb(INK)
        } else {
            brass(0.2 + 0.7 * light(x, y))
        };
    }
    if y.abs() < 0.02 && (0.46..0.90).contains(&x) {
        return rgb(CREAM);
    }
    if r > 0.42 {
        // Grooves, with three quiet bands between the tracks of the record.
        let gap = [0.55, 0.69, 0.81].iter().any(|at| (r - at).abs() < 0.006);
        let groove = 0.5 + 0.5 * (r * 260.0).sin();
        return grey(if gap { 0.085 } else { 0.03 + 0.03 * groove });
    }
    if r > 0.395 {
        return brass(0.3 + 0.6 * light(x, y));
    }
    // Label: cream, with two printed rings. The hub is painted over its centre.
    let ring = (r - 0.33).abs() < 0.006 || (r - 0.305).abs() < 0.003;
    if ring {
        rgb(0x9C5A2E)
    } else {
        lit(rgb(CREAM), 0.93)
    }
}

/// The still part on top of the platter: warm light across the grooves from the top left
/// and its weaker echo opposite.
fn overlay(x: f32, y: f32) -> Rgba {
    let r = (x * x + y * y).sqrt();
    if !(0.43..0.92).contains(&r) {
        return CLEAR;
    }
    let edge = ((r - 0.43) / 0.05).min((0.92 - r) / 0.05).clamp(0.0, 1.0);
    let towards = (y.atan2(x) + 2.2).cos();
    let glint = towards.abs().powi(14) * if towards > 0.0 { 1.0 } else { 0.55 };
    [1.0, 0.93, 0.80, 0.20 * glint * edge]
}

/// The atlas of the skin.
pub(crate) fn atlas() -> ColorImage {
    let mut canvas = Canvas::new(WIDTH, HEIGHT);
    canvas.fill_round(DISC, disc);
    canvas.fill_round(OVERLAY, overlay);
    canvas.fill_round(KNOB_BODY, knob_body);
    canvas.fill_round(KNOB_POINTER, knob_pointer);
    canvas.fill(CARD, card);
    canvas.fill(PAD_OFF, |x, y| pad(x, y, 0.30, 0.14));
    canvas.fill(PAD_HOVER, |x, y| pad(x, y, 0.48, 0.22));
    canvas.fill(PAD_ON, |x, y| pad(x, y, 1.0, 0.70));
    canvas.fill(PAD_PRESSED, |x, y| pad(x, y, 0.80, 0.95));
    let bakelite = Some(rgb(0x4A3322));
    canvas.fill(BUTTON_OFF, |x, y| button(x, y, bakelite, 0.62, 0.40));
    canvas.fill(BUTTON_HOVER, |x, y| button(x, y, bakelite, 0.82, 0.56));
    canvas.fill(BUTTON_PRESSED, |x, y| button(x, y, bakelite, 0.32, 0.46));
    canvas.fill(BUTTON_ON, |x, y| button(x, y, None, 1.0, 0.82));
    canvas.fill(FADER_CAP, |x, y| {
        cap(y, x, FADER_CAP[3] as f32, FADER_CAP[2] as f32)
    });
    canvas.fill(XF_CAP, |x, y| cap(x, y, XF_CAP[2] as f32, XF_CAP[3] as f32));
    canvas.fill(FADER_TRACK, |x, y| {
        track(y, x, FADER_TRACK[3] as f32, FADER_TRACK[2] as f32)
    });
    canvas.fill(XF_TRACK, |x, y| {
        track(x, y, XF_TRACK[2] as f32, XF_TRACK[3] as f32)
    });
    canvas.into_image()
}

/// The `art` entry that goes with [`atlas`].
pub(crate) fn art_doc() -> ArtDoc {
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
            slice: [18, 18, 18, 18],
        }),
        platter: Some(PlatterDoc {
            disc: DISC,
            overlay: Some(OVERLAY),
        }),
        card: Some(CardDoc {
            fill: CARD,
            slice: [28, 28, 28, 28],
            tile: true,
        }),
        button: Some(ButtonDoc {
            off: BUTTON_OFF,
            on: BUTTON_ON,
            hover: Some(BUTTON_HOVER),
            pressed: Some(BUTTON_PRESSED),
            slice: [14, 14, 14, 14],
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin_art::check_art;
    use crate::skin_files::{contrast, parse_skin, skin_text_with_art};

    #[test]
    fn the_art_fits_its_atlas_and_names_every_control() {
        let art = check_art(&art_doc(), atlas()).expect("art").art;
        assert!(art.knob.is_some() && art.fader.is_some() && art.crossfader.is_some());
        assert!(art.pad.is_some() && art.platter.is_some() && art.card.is_some());
        assert!(art.button.is_some());
    }

    #[test]
    fn the_skin_file_passes_the_checks_of_the_loader() {
        let colours = palette();
        let text = skin_text_with_art(
            NAME,
            &colours,
            crate::skins::CardDecorStyle::Clean,
            crate::skins::BackdropStyle::Solid,
            Some(art_doc()),
        );
        let skin = parse_skin(ID, &text).expect("skin");
        assert_eq!(skin.name, NAME);
        assert_eq!(skin.palette.card_fill, colours.card_fill);
    }

    #[test]
    fn text_stays_readable_on_the_painted_plates_and_keys() {
        let image = atlas();
        let at = |region: [u32; 4], x: u32, y: u32| {
            image.pixels[(region[1] + y) as usize * WIDTH + (region[0] + x) as usize]
        };
        let colours = palette();
        // The loader checks text against `card_fill`; the art must not stray from it.
        for (x, y) in [(128, 128), (60, 200), (200, 60), (128, 30)] {
            let wood = at(CARD, x, y);
            assert!(
                contrast(colours.text_primary, wood) >= 4.5
                    && contrast(colours.text_secondary, wood) >= 3.0,
                "card at {x},{y}: {wood:?}"
            );
        }
        for region in [BUTTON_OFF, BUTTON_HOVER, BUTTON_PRESSED] {
            for y in [10, 22, 34] {
                let key = at(region, 36, y);
                assert!(
                    contrast(colours.text_primary, key) >= 4.5,
                    "key {region:?} at {y}: {key:?}"
                );
            }
        }
    }

    #[test]
    fn the_rendered_atlas_fits_the_same_regions_and_keeps_text_readable() {
        check_built_in_atlas(ATLAS_3D_PNG);
    }

    #[test]
    fn the_painted_atlas_fits_the_same_regions_and_keeps_text_readable() {
        check_built_in_atlas(ATLAS_PAINTED_PNG);
    }

    fn check_built_in_atlas(bytes: &[u8]) {
        let png = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
            .expect("png")
            .to_rgba8();
        let size = [png.width() as usize, png.height() as usize];
        assert_eq!(size, [WIDTH, HEIGHT]);
        let image = ColorImage::from_rgba_unmultiplied(size, png.as_raw());
        check_art(&art_doc(), image.clone()).expect("art");
        let at = |region: [u32; 4], x: u32, y: u32| {
            image.pixels[(region[1] + y) as usize * WIDTH + (region[0] + x) as usize]
        };
        // What DJCraft multiplies by a colour is stored in greys; lit is far brighter.
        for region in [PAD_OFF, PAD_ON, PAD_HOVER, PAD_PRESSED, BUTTON_ON] {
            let p = at(region, region[2] / 2, region[3] / 2);
            assert!(p.r() == p.g() && p.g() == p.b(), "{region:?}: {p:?}");
        }
        assert!(at(PAD_ON, 40, 32).r() > 190 && at(PAD_OFF, 40, 32).r() < 90);
        assert!(at(BUTTON_ON, 36, 22).r() > 190);
        // Every region keeps its corner clear; the knob has a cream top.
        for region in [KNOB_BODY, DISC, CARD, BUTTON_OFF, FADER_CAP, XF_CAP, PAD_ON] {
            assert_eq!(at(region, 0, 0).a(), 0, "{region:?}");
        }
        let top = at(KNOB_BODY, 80, 80);
        assert!(
            top.a() == 255 && top.r() > 180 && top.r() > top.b(),
            "{top:?}"
        );
        // Text on the wood and on the unlit keys.
        let colours = palette();
        for (x, y) in [(128, 128), (60, 200), (200, 60), (128, 30)] {
            let wood = at(CARD, x, y);
            assert!(
                contrast(colours.text_primary, wood) >= 4.5
                    && contrast(colours.text_secondary, wood) >= 3.0,
                "card at {x},{y}: {wood:?}"
            );
        }
        for region in [BUTTON_OFF, BUTTON_HOVER, BUTTON_PRESSED] {
            for y in [14, 22, 30] {
                let key = at(region, 36, y);
                assert!(
                    contrast(colours.text_primary, key) >= 4.5,
                    "key {region:?} at {y}: {key:?}"
                );
            }
        }
    }

    #[test]
    fn the_shapes_are_where_the_regions_say() {
        let image = atlas();
        assert_eq!(image.size, [WIDTH, HEIGHT]);
        let at = |region: [u32; 4], x: u32, y: u32| {
            image.pixels[(region[1] + y) as usize * WIDTH + (region[0] + x) as usize]
        };
        // Knob: clear corners, a cream top; the pointer is dark, above the centre only.
        assert_eq!(at(KNOB_BODY, 0, 0).a(), 0);
        let top = at(KNOB_BODY, 80, 80);
        assert!(
            top.a() == 255 && top.r() > 180 && top.r() > top.b(),
            "{top:?}"
        );
        assert!(at(KNOB_POINTER, 80, 50).r() < 60 && at(KNOB_POINTER, 80, 50).a() == 255);
        assert_eq!(at(KNOB_POINTER, 80, 80).a(), 0);
        assert_eq!(at(KNOB_POINTER, 80, 120).a(), 0);
        // Pads and the lit key are grey, so the colour they are multiplied by stays true.
        for region in [PAD_OFF, PAD_ON, PAD_HOVER, PAD_PRESSED, BUTTON_ON] {
            let p = at(region, region[2] / 2, region[3] / 2);
            assert!(p.r() == p.g() && p.g() == p.b(), "{region:?}: {p:?}");
        }
        assert!(at(PAD_ON, 40, 32).r() > 230 && at(PAD_OFF, 40, 32).r() < 90);
        assert_eq!(at(PAD_ON, 0, 0).a(), 0);
        // Disc: cream stripe to the right of the centre, cream label, clear outside.
        assert!(at(DISC, 192 + 130, 192).r() > 220);
        assert!(at(DISC, 192 + 40, 192 + 30).r() > 200);
        assert_eq!(at(DISC, 3, 3).a(), 0);
        // Overlay: clear over the label, see-through over the grooves.
        assert_eq!(at(OVERLAY, 192, 192).a(), 0);
        assert!((0..384).all(|x| at(OVERLAY, x, 90).a() < 70));
        assert!((0..384).any(|x| at(OVERLAY, x, 90).a() > 10));
        // Every region keeps its corner clear.
        for region in [CARD, BUTTON_OFF, FADER_CAP, XF_CAP, FADER_TRACK, XF_TRACK] {
            assert_eq!(at(region, 0, 0).a(), 0, "{region:?}");
        }
    }
}
