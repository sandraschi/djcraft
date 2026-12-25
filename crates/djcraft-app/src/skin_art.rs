#![forbid(unsafe_code)]
//! Images for skins: a skin folder holds `skin.json` and `atlas.png`, and `art` in the JSON
//! names the regions of the atlas a control is painted with. Controls without art keep their
//! painted shapes. Plan: `docs/BITMAP_SKINS_PLAN.md`; format: `docs/SKIN_FILES.md`.

use std::path::Path;
use std::sync::Arc;

use egui::{pos2, vec2, ColorImage, Rect};
use serde::{Deserialize, Serialize};

use crate::skin_draw::{ButtonArt, KnobArt, PadArt, Piece, PlatterArt, SkinArt, Sliced, SlideArt};

/// File name of the image in a skin folder.
pub(crate) const ATLAS_FILE: &str = "atlas.png";
const MAX_ATLAS_BYTES: u64 = 16 * 1024 * 1024;
/// Larger atlases are refused: 4096 x 4096 is 64 MB of video memory.
const MAX_ATLAS_SIDE: usize = 4096;

/// `[x, y, width, height]` in atlas pixels.
type Region = [u32; 4];
/// Border widths `[left, top, right, bottom]` in atlas pixels.
type Slice = [u32; 4];

fn default_scale() -> f32 {
    2.0
}

/// The `art` part of a skin file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ArtDoc {
    /// Atlas pixels per point at 100% zoom, for everything that is drawn at its own size.
    #[serde(default = "default_scale")]
    pub(crate) scale: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) knob: Option<KnobDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fader: Option<SlideDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) crossfader: Option<SlideDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pad: Option<PadDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) platter: Option<PlatterDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) card: Option<CardDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) button: Option<ButtonDoc>,
}

impl Default for ArtDoc {
    fn default() -> Self {
        Self {
            scale: default_scale(),
            knob: None,
            fader: None,
            crossfader: None,
            pad: None,
            platter: None,
            card: None,
            button: None,
        }
    }
}

/// A rotary knob: `body` stays still, `pointer` (drawn pointing up) turns with the value.
/// Both are fitted to the knob cap, so square regions of the same size look right.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct KnobDoc {
    pub(crate) body: Region,
    pub(crate) pointer: Region,
}

/// A channel fader or the crossfader: `track` stretches along the travel between the
/// borders of `track_slice`, `cap` is drawn at its own size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct SlideDoc {
    pub(crate) track: Region,
    #[serde(default)]
    pub(crate) track_slice: Slice,
    pub(crate) cap: Region,
}

/// A performance pad, in greys: each state is multiplied by the colour of the pad.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct PadDoc {
    pub(crate) off: Region,
    pub(crate) on: Region,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) hover: Option<Region>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pressed: Option<Region>,
    #[serde(default)]
    pub(crate) slice: Slice,
}

/// A jog platter: `disc` turns (its mark points right), `overlay` lies still on top.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct PlatterDoc {
    pub(crate) disc: Region,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) overlay: Option<Region>,
}

/// The background of cards, in place of fill, border and shadow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct CardDoc {
    pub(crate) fill: Region,
    #[serde(default)]
    pub(crate) slice: Slice,
    /// Repeat the plate at its own size instead of stretching it.
    #[serde(default)]
    pub(crate) tile: bool,
}

/// A console button: `off`, `hover` and `pressed` are drawn as they are, `on` is in greys
/// and is multiplied by the colour of the lit button.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ButtonDoc {
    pub(crate) off: Region,
    pub(crate) on: Region,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) hover: Option<Region>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pressed: Option<Region>,
    #[serde(default)]
    pub(crate) slice: Slice,
}

/// Art of a skin, read and checked, ready to become a texture.
#[derive(Debug, Clone)]
pub(crate) struct LoadedArt {
    pub(crate) atlas: Arc<ColorImage>,
    /// The regions, with no texture set yet.
    pub(crate) art: SkinArt,
}

/// Turns the regions of a skin file into what the painters use.
struct Reader {
    size: [usize; 2],
    scale: f32,
}

impl Reader {
    /// The region in texture coordinates (0..1), or why it is not usable.
    fn uv(&self, name: &str, region: Region) -> Result<Rect, String> {
        let [x, y, w, h] = region.map(|v| v as usize);
        if w == 0 || h == 0 {
            return Err(format!("art {name}: the region is empty"));
        }
        if x + w > self.size[0] || y + h > self.size[1] {
            return Err(format!(
                "art {name}: [{x}, {y}, {w}, {h}] reaches outside the {} x {} image",
                self.size[0], self.size[1]
            ));
        }
        let (sx, sy) = (self.size[0] as f32, self.size[1] as f32);
        Ok(Rect::from_min_max(
            pos2(x as f32 / sx, y as f32 / sy),
            pos2((x + w) as f32 / sx, (y + h) as f32 / sy),
        ))
    }

    fn points(&self, region: Region) -> egui::Vec2 {
        vec2(region[2] as f32, region[3] as f32) / self.scale
    }

    fn piece(&self, name: &str, region: Region) -> Result<Piece, String> {
        Ok(Piece {
            uv: self.uv(name, region)?,
            size: self.points(region),
        })
    }

    fn sliced(&self, name: &str, region: Region, slice: Slice) -> Result<Sliced, String> {
        let uv = self.uv(name, region)?;
        let [left, top, right, bottom] = slice;
        if left + right >= region[2] || top + bottom >= region[3] {
            return Err(format!(
                "art {name}: the slice borders {slice:?} leave no middle in a {} x {} region",
                region[2], region[3]
            ));
        }
        Ok(Sliced {
            uv,
            size: self.points(region),
            border: slice.map(|v| v as f32 / self.scale),
        })
    }

    fn slide(&self, name: &str, doc: &SlideDoc) -> Result<SlideArt, String> {
        Ok(SlideArt {
            track: self.sliced(&format!("{name}.track"), doc.track, doc.track_slice)?,
            cap: self.piece(&format!("{name}.cap"), doc.cap)?,
        })
    }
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
    if !(1.0..=4.0).contains(&doc.scale) {
        return Err(format!("art scale {} is not between 1 and 4", doc.scale));
    }
    let read = Reader {
        size,
        scale: doc.scale,
    };
    let mut art = SkinArt::default();
    if let Some(knob) = &doc.knob {
        art.knob = Some(KnobArt {
            body: read.uv("knob.body", knob.body)?,
            pointer: read.uv("knob.pointer", knob.pointer)?,
        });
    }
    if let Some(fader) = &doc.fader {
        art.fader = Some(read.slide("fader", fader)?);
    }
    if let Some(crossfader) = &doc.crossfader {
        art.crossfader = Some(read.slide("crossfader", crossfader)?);
    }
    if let Some(pad) = &doc.pad {
        let state = |name: &str, region: Region| read.sliced(name, region, pad.slice);
        art.pad = Some(PadArt {
            off: state("pad.off", pad.off)?,
            on: state("pad.on", pad.on)?,
            hover: pad.hover.map(|r| state("pad.hover", r)).transpose()?,
            pressed: pad.pressed.map(|r| state("pad.pressed", r)).transpose()?,
        });
    }
    if let Some(platter) = &doc.platter {
        art.platter = Some(PlatterArt {
            disc: read.uv("platter.disc", platter.disc)?,
            overlay: platter
                .overlay
                .map(|r| read.uv("platter.overlay", r))
                .transpose()?,
        });
    }
    if let Some(card) = &doc.card {
        art.card = Some(read.sliced("card.fill", card.fill, card.slice)?);
        art.card_tile = card.tile;
    }
    if let Some(button) = &doc.button {
        let state = |name: &str, region: Region| read.sliced(name, region, button.slice);
        art.button = Some(ButtonArt {
            off: state("button.off", button.off)?,
            on: state("button.on", button.on)?,
            hover: button.hover.map(|r| state("button.hover", r)).transpose()?,
            pressed: button
                .pressed
                .map(|r| state("button.pressed", r))
                .transpose()?,
        });
    }
    Ok(LoadedArt {
        atlas: Arc::new(atlas),
        art,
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
    check_art(doc, decode_atlas(&bytes)?)
}

/// The picture in the PNG file `bytes`.
pub(crate) fn decode_atlas(bytes: &[u8]) -> Result<ColorImage, String> {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|e| format!("{ATLAS_FILE} is not a readable PNG: {e}"))?
        .to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
}

impl LoadedArt {
    /// What the controls paint with, once the atlas is the texture `texture`.
    pub(crate) fn with_texture(&self, texture: egui::TextureId) -> SkinArt {
        SkinArt {
            texture,
            ..self.art
        }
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
    use crate::skin_sample::{sample_art_doc, sample_atlas};
    use egui::Color32;

    fn atlas() -> ColorImage {
        sample_atlas(Color32::from_rgb(20, 26, 34), Color32::from_rgb(60, 70, 90))
    }

    #[test]
    fn regions_must_lie_inside_the_image() {
        let doc = sample_art_doc();
        let knob = check_art(&doc, atlas())
            .expect("sample")
            .art
            .knob
            .expect("knob");
        assert_eq!(
            knob.body,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(0.25, 128.0 / 448.0))
        );

        let mut outside = doc.clone();
        outside.knob.as_mut().expect("knob").pointer = [450, 0, 128, 128];
        let error = check_art(&outside, atlas()).expect_err("outside");
        assert!(
            error.contains("knob.pointer") && error.contains("outside the 512 x 448"),
            "{error}"
        );

        let mut empty = doc.clone();
        empty.knob.as_mut().expect("knob").body = [0, 0, 0, 10];
        assert!(check_art(&empty, atlas())
            .expect_err("empty")
            .contains("empty"));

        let none = check_art(&ArtDoc::default(), atlas()).expect("no art").art;
        assert!(none.knob.is_none() && none.card.is_none() && none.pad.is_none());
    }

    #[test]
    fn slices_and_scale_are_checked() {
        let doc = sample_art_doc();
        let mut wide = doc.clone();
        wide.pad.as_mut().expect("pad").slice = [32, 16, 32, 16];
        let error = check_art(&wide, atlas()).expect_err("no middle");
        assert!(
            error.contains("pad.off") && error.contains("no middle"),
            "{error}"
        );

        let mut scaled = doc.clone();
        scaled.scale = 0.5;
        assert!(check_art(&scaled, atlas())
            .expect_err("scale")
            .contains("scale"));

        // An entry that names a region of its own is reported by its own name.
        let mut cap = doc;
        cap.crossfader.as_mut().expect("crossfader").cap = [500, 0, 36, 56];
        assert!(check_art(&cap, atlas())
            .expect_err("cap")
            .contains("crossfader.cap"));
    }

    #[test]
    fn art_in_a_skin_file_reads_with_and_without_optional_parts() {
        let text = r#"{ "pad": { "off": [256, 0, 64, 56], "on": [320, 0, 64, 56] },
                        "platter": { "disc": [0, 128, 256, 256] } }"#;
        let doc: ArtDoc = serde_json::from_str(text).expect("parse");
        assert_eq!(doc.scale, 2.0);
        let art = check_art(&doc, atlas()).expect("art").art;
        let pad = art.pad.expect("pad");
        assert!(pad.hover.is_none() && pad.pressed.is_none());
        assert_eq!(pad.off.border, [0.0; 4]);
        assert!(art.platter.expect("platter").overlay.is_none());
        // The sample survives being written as JSON and read back.
        let sample = sample_art_doc();
        let json = serde_json::to_string(&sample).expect("write");
        assert_eq!(serde_json::from_str::<ArtDoc>(&json).expect("read"), sample);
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
        write_atlas(&dir, &atlas()).expect("write");
        let art = load_art(&dir, &doc).expect("read");
        assert_eq!(art.atlas.size, [512, 448]);
        // Fully opaque and fully clear pixels come back exactly.
        let sample = atlas();
        for at in [0, 64 * 512 + 64, 30 * 512 + 192] {
            assert_eq!(art.atlas.pixels[at], sample.pixels[at], "pixel {at}");
        }
        std::fs::write(dir.join(ATLAS_FILE), b"not a png").expect("write");
        assert!(load_art(&dir, &doc)
            .expect_err("bad")
            .contains("not a readable PNG"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
