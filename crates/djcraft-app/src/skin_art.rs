#![forbid(unsafe_code)]
//! Images for skins: a skin folder holds `skin.json` and `atlas.png`, and `art` in the JSON
//! names the regions of the atlas a control is painted with. Controls without art keep their
//! painted shapes. Plan: `docs/BITMAP_SKINS_PLAN.md`; format: `docs/SKIN_FILES.md`.

use std::path::Path;
use std::sync::Arc;

use egui::{pos2, ColorImage, Rect};
use serde::{Deserialize, Serialize};

use crate::skins::{KnobArt, SkinArt};

/// File name of the image in a skin folder.
pub(crate) const ATLAS_FILE: &str = "atlas.png";
const MAX_ATLAS_BYTES: u64 = 16 * 1024 * 1024;
/// Larger atlases are refused: 4096 x 4096 is 64 MB of video memory.
const MAX_ATLAS_SIDE: usize = 4096;

/// `[x, y, width, height]` in atlas pixels.
type Region = [u32; 4];

/// The `art` part of a skin file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct ArtDoc {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) knob: Option<KnobDoc>,
}

/// A rotary knob: `body` stays still, `pointer` (drawn pointing up) turns with the value.
/// Both are fitted to the knob cap, so square regions of the same size look right.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct KnobDoc {
    pub(crate) body: Region,
    pub(crate) pointer: Region,
}

/// Art of a skin, read and checked, ready to become a texture.
#[derive(Debug, Clone)]
pub(crate) struct LoadedArt {
    pub(crate) atlas: Arc<ColorImage>,
    knob: Option<(Rect, Rect)>,
}

/// The region in texture coordinates (0..1), or why it is not usable.
fn uv(name: &str, region: Region, size: [usize; 2]) -> Result<Rect, String> {
    let [x, y, w, h] = region.map(|v| v as usize);
    if w == 0 || h == 0 {
        return Err(format!("art {name}: the region is empty"));
    }
    if x + w > size[0] || y + h > size[1] {
        return Err(format!(
            "art {name}: [{x}, {y}, {w}, {h}] reaches outside the {} x {} image",
            size[0], size[1]
        ));
    }
    let (sx, sy) = (size[0] as f32, size[1] as f32);
    Ok(Rect::from_min_max(
        pos2(x as f32 / sx, y as f32 / sy),
        pos2((x + w) as f32 / sx, (y + h) as f32 / sy),
    ))
}

/// Checks `doc` against the decoded image.
pub(crate) fn check_art(doc: &ArtDoc, atlas: ColorImage) -> Result<LoadedArt, String> {
    let size = atlas.size;
    if size[0] > MAX_ATLAS_SIDE || size[1] > MAX_ATLAS_SIDE {
        return Err(format!(
            "{ATLAS_FILE} is {} x {}; at most {MAX_ATLAS_SIDE} x {MAX_ATLAS_SIDE}",
            size[0], size[1]
        ));
    }
    let knob = match &doc.knob {
        Some(knob) => Some((
            uv("knob.body", knob.body, size)?,
            uv("knob.pointer", knob.pointer, size)?,
        )),
        None => None,
    };
    Ok(LoadedArt {
        atlas: Arc::new(atlas),
        knob,
    })
}

/// Reads `atlas.png` of the skin folder `dir` and checks `doc` against it.
pub(crate) fn load_art(dir: &Path, doc: &ArtDoc) -> Result<LoadedArt, String> {
    let path = dir.join(ATLAS_FILE);
    let meta = std::fs::metadata(&path).map_err(|e| format!("{ATLAS_FILE}: {e}"))?;
    if meta.len() > MAX_ATLAS_BYTES {
        return Err(format!("{ATLAS_FILE} is larger than 16 MB"));
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("{ATLAS_FILE}: {e}"))?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|e| format!("{ATLAS_FILE} is not a readable PNG: {e}"))?
        .to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    check_art(
        doc,
        ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
    )
}

impl LoadedArt {
    /// What the controls paint with, once the atlas is the texture `texture`.
    pub(crate) fn with_texture(&self, texture: egui::TextureId) -> SkinArt {
        SkinArt {
            knob: self.knob.map(|(body, pointer)| KnobArt {
                texture,
                body,
                pointer,
            }),
        }
    }
}

// --- The sample skin ---------------------------------------------------------------------

/// Side of one cell of the sample atlas. A knob cap is 34 points, so this stays sharp up to
/// about 375% (zoom times screen scale).
const CELL: usize = 128;

/// Coverage-weighted colour of one pixel from a 4 x 4 grid of samples. `shade` gets the
/// position relative to the cell centre in cap radii (-1..1) and gives straight RGBA.
fn sample_pixel(px: usize, py: usize, shade: &dyn Fn(f32, f32) -> [f32; 4]) -> [u8; 4] {
    const GRID: usize = 4;
    let half = CELL as f32 / 2.0;
    let mut sum = [0.0_f32; 4];
    for sy in 0..GRID {
        for sx in 0..GRID {
            let x = (px as f32 + (sx as f32 + 0.5) / GRID as f32 - half) / half;
            let y = (py as f32 + (sy as f32 + 0.5) / GRID as f32 - half) / half;
            let [r, g, b, a] = shade(x, y);
            sum[0] += r * a;
            sum[1] += g * a;
            sum[2] += b * a;
            sum[3] += a;
        }
    }
    if sum[3] <= 0.0 {
        return [0, 0, 0, 0];
    }
    let to_byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [
        to_byte(sum[0] / sum[3]),
        to_byte(sum[1] / sum[3]),
        to_byte(sum[2] / sum[3]),
        to_byte(sum[3] / (GRID * GRID) as f32),
    ]
}

/// A machined metal cap: knurled grip ring, a groove, a brushed top lit from above.
fn knob_body(x: f32, y: f32) -> [f32; 4] {
    let r = (x * x + y * y).sqrt();
    if r > 0.985 {
        return [0.0; 4];
    }
    let angle = y.atan2(x);
    // Light from the top left.
    let lit = (0.5 - 0.5 * (0.45 * x + 0.89 * y)).clamp(0.0, 1.0);
    let grey = if r > 0.84 {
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
    };
    [grey * 0.96, grey, grey * 1.05, 1.0]
}

/// A white pointer line near the rim, pointing up, with a soft dark edge so it reads on the
/// bright streaks of the cap.
fn knob_pointer(x: f32, y: f32) -> [f32; 4] {
    // Distance to the segment from (0, -0.30) to (0, -0.70).
    let nearest_y = y.clamp(-0.70, -0.30);
    let d = (x * x + (y - nearest_y).powi(2)).sqrt();
    if d < 0.055 {
        [1.0, 1.0, 1.0, 1.0]
    } else if d < 0.10 {
        [0.0, 0.0, 0.0, 0.55 * (1.0 - (d - 0.055) / 0.045)]
    } else {
        [0.0; 4]
    }
}

/// The atlas of the sample skin: knob body and pointer side by side.
pub(crate) fn sample_atlas() -> ColorImage {
    let size = [CELL * 2, CELL];
    let mut rgba = Vec::with_capacity(size[0] * size[1] * 4);
    for py in 0..CELL {
        for px in 0..CELL * 2 {
            let pixel = if px < CELL {
                sample_pixel(px, py, &knob_body)
            } else {
                sample_pixel(px - CELL, py, &knob_pointer)
            };
            rgba.extend_from_slice(&pixel);
        }
    }
    ColorImage::from_rgba_unmultiplied(size, &rgba)
}

/// The `art` entry that goes with [`sample_atlas`].
pub(crate) fn sample_art_doc() -> ArtDoc {
    let cell = CELL as u32;
    ArtDoc {
        knob: Some(KnobDoc {
            body: [0, 0, cell, cell],
            pointer: [cell, 0, cell, cell],
        }),
    }
}

/// Writes `image` as `atlas.png` into `dir`.
pub(crate) fn write_atlas(dir: &Path, image: &ColorImage) -> Result<(), String> {
    let rgba: Vec<u8> = image
        .pixels
        .iter()
        .flat_map(|c| c.to_srgba_unmultiplied())
        .collect();
    let buffer = image::RgbaImage::from_raw(image.size[0] as u32, image.size[1] as u32, rgba)
        .ok_or("image buffer has the wrong size")?;
    buffer
        .save_with_format(dir.join(ATLAS_FILE), image::ImageFormat::Png)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_must_lie_inside_the_image() {
        let doc = sample_art_doc();
        let art = check_art(&doc, sample_atlas()).expect("sample");
        let knob = art
            .with_texture(egui::TextureId::default())
            .knob
            .expect("knob");
        assert_eq!(
            knob.body,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(0.5, 1.0))
        );
        assert_eq!(
            knob.pointer,
            Rect::from_min_max(pos2(0.5, 0.0), pos2(1.0, 1.0))
        );

        let mut outside = doc.clone();
        outside.knob.as_mut().expect("knob").pointer = [200, 0, 128, 128];
        let error = check_art(&outside, sample_atlas()).expect_err("outside");
        assert!(
            error.contains("knob.pointer") && error.contains("outside the 256 x 128"),
            "{error}"
        );

        let mut empty = doc;
        empty.knob.as_mut().expect("knob").body = [0, 0, 0, 10];
        assert!(check_art(&empty, sample_atlas())
            .expect_err("empty")
            .contains("empty"));

        let none = check_art(&ArtDoc::default(), sample_atlas()).expect("no art");
        assert!(none.with_texture(egui::TextureId::default()).knob.is_none());
    }

    #[test]
    fn the_sample_knob_is_a_round_cap_with_a_pointer_at_the_top() {
        let atlas = sample_atlas();
        assert_eq!(atlas.size, [256, 128]);
        let at = |x: usize, y: usize| atlas.pixels[y * 256 + x];
        // Body: clear corners, solid centre, brighter towards the light at the top.
        assert_eq!(at(0, 0).a(), 0);
        assert_eq!(at(64, 64).a(), 255);
        assert!(at(64, 40).r() > at(64, 90).r());
        // Pointer: white near the top centre, nothing at the centre or the bottom.
        assert_eq!(at(128 + 64, 30).to_array(), [255, 255, 255, 255]);
        assert_eq!(at(128 + 64, 64).a(), 0);
        assert_eq!(at(128 + 64, 100).a(), 0);
    }

    #[test]
    fn an_atlas_written_to_a_folder_reads_back_the_same() {
        let dir = std::env::temp_dir().join(format!("djcraft-art-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let doc = sample_art_doc();
        assert!(load_art(&dir, &doc)
            .expect_err("no file")
            .starts_with(ATLAS_FILE));
        write_atlas(&dir, &sample_atlas()).expect("write");
        let art = load_art(&dir, &doc).expect("read");
        assert_eq!(art.atlas.size, [256, 128]);
        // Fully opaque and fully clear pixels come back exactly.
        let sample = sample_atlas();
        for at in [0, 64 * 256 + 64, 30 * 256 + 192] {
            assert_eq!(art.atlas.pixels[at], sample.pixels[at], "pixel {at}");
        }
        std::fs::write(dir.join(ATLAS_FILE), b"not a png").expect("write");
        assert!(load_art(&dir, &doc)
            .expect_err("bad")
            .contains("not a readable PNG"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
