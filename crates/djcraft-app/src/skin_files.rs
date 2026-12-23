#![forbid(unsafe_code)]
//! Skins from files: `%LOCALAPPDATA%\djcraft\skins\<name>.json` holds the colours of a skin
//! and, if wanted, a card decoration and a backdrop. A file changes colours only, never the
//! layout. Format and an example: `docs/SKIN_FILES.md`.

use std::path::{Path, PathBuf};

use egui::Color32;
use serde::{Deserialize, Serialize};

use crate::skin_art::{load_art, ArtDoc, LoadedArt};
use crate::skins::{BackdropStyle, CardDecorConfig, CardDecorStyle, SkinArt, SkinId, SkinPalette};
use crate::DjCraftApp;

/// Version of the file format, the value of `djcraft_skin`.
pub(crate) const SKIN_FORMAT: u32 = 1;
/// Format of a skin folder with images.
pub(crate) const SKIN_FORMAT_ART: u32 = 2;
/// Name of the skin file inside a skin folder.
pub(crate) const FOLDER_SKIN_FILE: &str = "skin.json";
const MAX_FILE_BYTES: u64 = 64 * 1024;
/// Text must stand out from the card it sits on (WCAG contrast ratio).
const MIN_TEXT_CONTRAST: f32 = 4.5;
const MIN_SECONDARY_CONTRAST: f32 = 3.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SkinDoc {
    djcraft_skin: u32,
    name: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    light: bool,
    colors: SkinColors,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    card_decoration: Option<CardDecorStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    backdrop: Option<BackdropStyle>,
    /// Images for controls; needs format 2 and a skin folder with `atlas.png`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    art: Option<ArtDoc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SkinColors {
    canvas: String,
    chassis: String,
    card_fill: String,
    card_border: String,
    text_primary: String,
    text_secondary: String,
    deck_a: String,
    deck_b: String,
    deck_c: String,
    deck_d: String,
    knob_body: String,
    knob_track: String,
    fader_slot: String,
    fader_cap: String,
    pads: Vec<String>,
}

/// A skin read from a file.
#[derive(Debug, Clone)]
pub(crate) struct SkinFile {
    /// File name without `.json`; what the settings remember.
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) author: String,
    pub(crate) palette: SkinPalette,
    pub(crate) decor: Option<CardDecorStyle>,
    pub(crate) backdrop: Option<BackdropStyle>,
    /// What the file says about images, before the image is read.
    art_doc: Option<ArtDoc>,
    /// The images, for a skin folder whose atlas loaded.
    pub(crate) art: Option<LoadedArt>,
}

fn hex(color: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())
}

fn parse_hex(field: &str, text: &str) -> Result<Color32, String> {
    let digits = text.trim().strip_prefix('#').unwrap_or("");
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{field}: '{text}' is not a colour like #1A2B3C"));
    }
    let part = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).unwrap_or(0);
    Ok(Color32::from_rgb(part(0), part(2), part(4)))
}

fn luminance(color: Color32) -> f32 {
    let channel = |v: u8| {
        let c = f32::from(v) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
}

/// WCAG contrast ratio, 1 (none) to 21 (black on white).
pub(crate) fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Reads the text of a skin file. `id` is the file name without extension.
pub(crate) fn parse_skin(id: &str, text: &str) -> Result<SkinFile, String> {
    let doc: SkinDoc = serde_json::from_str(text).map_err(|e| format!("not a skin file: {e}"))?;
    if !(SKIN_FORMAT..=SKIN_FORMAT_ART).contains(&doc.djcraft_skin) {
        return Err(format!(
            "skin format {} is not known to this version (expected {SKIN_FORMAT} or \
             {SKIN_FORMAT_ART})",
            doc.djcraft_skin
        ));
    }
    if doc.art.is_some() && doc.djcraft_skin < SKIN_FORMAT_ART {
        return Err(format!("art needs \"djcraft_skin\": {SKIN_FORMAT_ART}"));
    }
    let clean = |raw: &str| -> String {
        raw.chars()
            .filter(|c| !c.is_control())
            .take(60)
            .collect::<String>()
            .trim()
            .to_string()
    };
    let name = clean(&doc.name);
    if name.is_empty() {
        return Err("the skin has no name".to_string());
    }
    let c = &doc.colors;
    if c.pads.len() != 8 {
        return Err(format!("pads: 8 colours expected, {} found", c.pads.len()));
    }
    let mut pad_colors = [Color32::BLACK; 8];
    for (idx, pad) in c.pads.iter().enumerate() {
        pad_colors[idx] = parse_hex("pads", pad)?;
    }
    let palette = SkinPalette {
        is_light: doc.light,
        canvas: parse_hex("canvas", &c.canvas)?,
        chassis: parse_hex("chassis", &c.chassis)?,
        card_fill: parse_hex("card_fill", &c.card_fill)?,
        card_border: parse_hex("card_border", &c.card_border)?,
        text_primary: parse_hex("text_primary", &c.text_primary)?,
        text_secondary: parse_hex("text_secondary", &c.text_secondary)?,
        deck_a: parse_hex("deck_a", &c.deck_a)?,
        deck_b: parse_hex("deck_b", &c.deck_b)?,
        deck_c: parse_hex("deck_c", &c.deck_c)?,
        deck_d: parse_hex("deck_d", &c.deck_d)?,
        knob_body: parse_hex("knob_body", &c.knob_body)?,
        knob_track: parse_hex("knob_track", &c.knob_track)?,
        fader_slot: parse_hex("fader_slot", &c.fader_slot)?,
        fader_cap: parse_hex("fader_cap", &c.fader_cap)?,
        pad_colors,
        art: SkinArt::default(),
        decor: CardDecorConfig::default(),
    };
    // A skin nobody can read in a dark booth is refused, not loaded.
    for (field, color, least) in [
        ("text_primary", palette.text_primary, MIN_TEXT_CONTRAST),
        (
            "text_secondary",
            palette.text_secondary,
            MIN_SECONDARY_CONTRAST,
        ),
    ] {
        for (ground_name, ground) in [
            ("card_fill", palette.card_fill),
            ("chassis", palette.chassis),
        ] {
            let ratio = contrast(color, ground);
            if ratio < least {
                return Err(format!(
                    "{field} on {ground_name} has a contrast of {ratio:.1}; at least {least:.1} \
                     is needed to stay readable"
                ));
            }
        }
    }
    Ok(SkinFile {
        id: id.to_string(),
        name,
        author: clean(&doc.author),
        palette,
        decor: doc.card_decoration,
        backdrop: doc.backdrop,
        art_doc: doc.art,
        art: None,
    })
}

/// The text of a skin file for `palette`.
pub(crate) fn skin_text(
    name: &str,
    palette: &SkinPalette,
    decor: CardDecorStyle,
    backdrop: BackdropStyle,
) -> String {
    skin_text_with_art(name, palette, decor, backdrop, None)
}

/// The text of the `skin.json` of a skin folder whose image is described by `art`.
pub(crate) fn skin_text_with_art(
    name: &str,
    palette: &SkinPalette,
    decor: CardDecorStyle,
    backdrop: BackdropStyle,
    art: Option<ArtDoc>,
) -> String {
    let doc = SkinDoc {
        djcraft_skin: if art.is_some() {
            SKIN_FORMAT_ART
        } else {
            SKIN_FORMAT
        },
        name: name.to_string(),
        author: String::new(),
        light: palette.is_light,
        colors: SkinColors {
            canvas: hex(palette.canvas),
            chassis: hex(palette.chassis),
            card_fill: hex(palette.card_fill),
            card_border: hex(palette.card_border),
            text_primary: hex(palette.text_primary),
            text_secondary: hex(palette.text_secondary),
            deck_a: hex(palette.deck_a),
            deck_b: hex(palette.deck_b),
            deck_c: hex(palette.deck_c),
            deck_d: hex(palette.deck_d),
            knob_body: hex(palette.knob_body),
            knob_track: hex(palette.knob_track),
            fader_slot: hex(palette.fader_slot),
            fader_cap: hex(palette.fader_cap),
            pads: palette.pad_colors.iter().map(|c| hex(*c)).collect(),
        },
        card_decoration: Some(decor),
        backdrop: Some(backdrop),
        art,
    };
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

/// `skins` next to the settings file.
pub(crate) fn skins_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)?;
    Some(base.join("djcraft").join("skins"))
}

/// Every `.json` file of `dir`: the skins that load, by name, and one line per file that
/// does not.
pub(crate) fn read_skin_files(dir: &Path) -> (Vec<SkinFile>, Vec<String>) {
    let mut skins = Vec::new();
    let mut problems = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (skins, problems);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // A skin is one .json file, or a folder with skin.json and its image.
        let folder = path.is_dir();
        let file = if folder {
            path.join(FOLDER_SKIN_FILE)
        } else {
            path.clone()
        };
        if folder && !file.is_file() {
            continue;
        }
        if !folder && path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let stem = if folder {
            path.file_name()
        } else {
            path.file_stem()
        };
        let Some(id) = stem.and_then(|s| s.to_str()) else {
            continue;
        };
        let too_big = std::fs::metadata(&file).is_ok_and(|m| m.len() > MAX_FILE_BYTES);
        let read = if too_big {
            Err("larger than 64 KB".to_string())
        } else {
            std::fs::read_to_string(&file)
                .map_err(|e| e.to_string())
                .and_then(|text| parse_skin(id, &text))
                .and_then(|mut skin| {
                    match (&skin.art_doc, folder) {
                        (Some(doc), true) => skin.art = Some(load_art(&path, doc)?),
                        (Some(_), false) => {
                            return Err(format!(
                                "art needs a folder: {id}/{FOLDER_SKIN_FILE} beside {}",
                                crate::skin_art::ATLAS_FILE
                            ))
                        }
                        (None, _) => {}
                    }
                    Ok(skin)
                })
        };
        match read {
            Ok(skin) => skins.push(skin),
            Err(problem) if folder => {
                problems.push(format!("{id}/{FOLDER_SKIN_FILE}: {problem}"));
            }
            Err(problem) => problems.push(format!("{id}.json: {problem}")),
        }
    }
    skins.sort_by_key(|skin| skin.name.to_lowercase());
    problems.sort();
    (skins, problems)
}

/// A file name in `dir` that is free: `my-skin.json`, `my-skin-2.json`, ...
fn free_file(dir: &Path, stem: &str) -> PathBuf {
    (1..)
        .map(|n| {
            if n == 1 {
                dir.join(format!("{stem}.json"))
            } else {
                dir.join(format!("{stem}-{n}.json"))
            }
        })
        .find(|path| !path.exists())
        .unwrap_or_else(|| dir.join(format!("{stem}.json")))
}

impl DjCraftApp {
    pub(crate) fn reload_skin_files(&mut self) {
        let (skins, problems) = skins_dir()
            .map(|dir| read_skin_files(&dir))
            .unwrap_or_default();
        self.file_skins = skins;
        self.file_skin_problems = problems;
        // The image of a skin may have changed on disk.
        self.skin_texture = None;
    }

    /// The colours of the chosen skin and, when it has images, its art as a texture.
    pub(crate) fn skinned_palette(&mut self, ctx: &egui::Context) -> SkinPalette {
        let mut palette = self.base_palette();
        let wanted = self
            .chosen_file_skin()
            .and_then(|skin| Some((skin.id.clone(), skin.art.clone()?)));
        let Some((id, art)) = wanted else {
            self.skin_texture = None;
            return palette;
        };
        if self
            .skin_texture
            .as_ref()
            .is_none_or(|(have, _)| have != &id)
        {
            // Art is larger than it is drawn at 100%, so it is shrunk through mipmaps.
            let options = egui::TextureOptions {
                magnification: egui::TextureFilter::Linear,
                minification: egui::TextureFilter::Linear,
                mipmap_mode: Some(egui::TextureFilter::Linear),
                ..egui::TextureOptions::default()
            };
            let texture =
                ctx.load_texture(format!("skin-{id}"), art.atlas.as_ref().clone(), options);
            self.skin_texture = Some((id, texture));
        }
        if let Some((_, texture)) = &self.skin_texture {
            palette.art = art.with_texture(texture.id());
        }
        palette
    }

    /// Writes the sample skin with images into the skins folder and gives its id. Its knob
    /// image is drawn by code (`skin_art::sample_atlas`), so no image file ships with DJCraft.
    pub(crate) fn write_sample_skin(&mut self) -> Result<String, String> {
        let id = "sample-steel-knobs";
        let dir = skins_dir()
            .ok_or("No folder for application data")?
            .join(id);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let sample = SkinId::CarbonDeck;
        let text = skin_text_with_art(
            "Steel Knobs (sample)",
            &sample.palette(),
            sample.recommended_decor(),
            sample.recommended_backdrop(),
            Some(crate::skin_art::sample_art_doc()),
        );
        std::fs::write(dir.join(FOLDER_SKIN_FILE), text).map_err(|e| e.to_string())?;
        crate::skin_art::write_atlas(&dir, &crate::skin_art::sample_atlas())?;
        self.reload_skin_files();
        Ok(id.to_string())
    }

    fn chosen_file_skin(&self) -> Option<&SkinFile> {
        if self.prefs.skin != SkinId::Custom {
            return None;
        }
        let id = self.prefs.skin_file.as_deref()?;
        self.file_skins.iter().find(|skin| skin.id == id)
    }

    /// The colours of the chosen skin, before card decoration. A file skin whose file is
    /// gone falls back to the built-in default.
    pub(crate) fn base_palette(&self) -> SkinPalette {
        self.chosen_file_skin()
            .map_or_else(|| self.prefs.skin.palette(), |skin| skin.palette)
    }

    /// Name of the chosen skin for the picker.
    pub(crate) fn skin_label(&self) -> String {
        match (self.prefs.skin, self.chosen_file_skin()) {
            (SkinId::Custom, Some(skin)) => skin.name.clone(),
            (SkinId::Custom, None) => "Skin file missing".to_string(),
            (skin, _) => skin.label().to_string(),
        }
    }

    /// Switches to the file skin `id` and remembers it; false when no such skin is loaded.
    pub(crate) fn set_file_skin(&mut self, id: &str) -> bool {
        let Some(name) = self.apply_file_skin(id) else {
            return false;
        };
        self.prefs.save();
        self.status_msg = format!("Skin switched to {name}");
        true
    }

    /// Switches to the file skin `id` for this run; gives its name.
    pub(crate) fn apply_file_skin(&mut self, id: &str) -> Option<String> {
        let skin = self.file_skins.iter().find(|skin| skin.id == id)?;
        let (name, decor, backdrop) = (skin.name.clone(), skin.decor, skin.backdrop);
        self.prefs.skin = SkinId::Custom;
        self.prefs.skin_file = Some(id.to_string());
        if let Some(decor) = decor {
            self.prefs.card_decor = decor;
        }
        if let Some(backdrop) = backdrop {
            self.prefs.backdrop = backdrop;
        }
        Some(name)
    }

    /// Writes the colours in use to a new file in the skins folder, as a start for a skin of
    /// one's own.
    fn save_skin_copy(&mut self) {
        let Some(dir) = skins_dir() else {
            self.status_msg = "No folder for application data".to_string();
            return;
        };
        let text = skin_text(
            &format!("My {}", self.skin_label()),
            &self.base_palette(),
            self.prefs.card_decor,
            self.prefs.backdrop,
        );
        let written = std::fs::create_dir_all(&dir).and_then(|()| {
            let path = free_file(&dir, "my-skin");
            std::fs::write(&path, text).map(|()| path)
        });
        match written {
            Ok(path) => {
                self.status_msg = format!("Skin file written: {}", path.display());
                self.reload_skin_files();
            }
            Err(e) => self.status_msg = format!("Skin file not written: {e}"),
        }
    }

    /// The "Skin files" block of the settings.
    pub(crate) fn skin_files_ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        ui.heading("Skin files");
        let folder = skins_dir().map(|dir| dir.display().to_string());
        ui.label(
            egui::RichText::new(format!(
                "A skin file sets the colours of DJCraft. Put .json files into {} and press \
                 Reload. Format: docs/SKIN_FILES.md.",
                folder.as_deref().unwrap_or("the skins folder")
            ))
            .small()
            .color(palette.text_secondary),
        );
        ui.add_space(6.0);
        let mut pick = None;
        ui.horizontal_wrapped(|ui| {
            for skin in &self.file_skins {
                let p = skin.palette;
                let chosen = self.prefs.skin == SkinId::Custom
                    && self.prefs.skin_file.as_deref() == Some(skin.id.as_str());
                let button = egui::Button::new(
                    egui::RichText::new(&skin.name)
                        .strong()
                        .color(p.text_primary),
                )
                .min_size(egui::vec2(175.0, 34.0))
                .fill(p.card_fill)
                .stroke(egui::Stroke::new(
                    if chosen { 3.0 } else { 1.4 },
                    if chosen { p.deck_a } else { p.card_border },
                ));
                let mut response = ui.add(button);
                if !skin.author.is_empty() {
                    response = response.on_hover_text(format!("by {}", skin.author));
                }
                if response.clicked() {
                    pick = Some(skin.id.clone());
                }
            }
        });
        if self.file_skins.is_empty() {
            ui.label(egui::RichText::new("No skin files yet.").color(palette.text_primary));
        }
        for problem in &self.file_skin_problems {
            ui.label(
                egui::RichText::new(format!("Not loaded: {problem}")).color(palette.text_primary),
            );
        }
        ui.horizontal(|ui| {
            if ui
                .button("Save the current skin as a file")
                .on_hover_text("Writes my-skin.json with the colours in use. Edit it, then Reload.")
                .clicked()
            {
                self.save_skin_copy();
            }
            if ui
                .button("Add the sample skin with images")
                .on_hover_text(
                    "Writes the folder sample-steel-knobs with skin.json and atlas.png: knobs \
                     painted from an image. A start for a skin with images of your own.",
                )
                .clicked()
            {
                match self.write_sample_skin() {
                    Ok(id) => {
                        self.set_file_skin(&id);
                    }
                    Err(e) => self.status_msg = format!("Sample skin not written: {e}"),
                }
            }
            if ui.button("Reload").clicked() {
                self.reload_skin_files();
                self.status_msg = format!(
                    "{} skin file(s) loaded, {} not loaded",
                    self.file_skins.len(),
                    self.file_skin_problems.len()
                );
            }
        });
        if let Some(id) = pick {
            self.set_file_skin(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_skin_survives_a_round_trip_through_a_file() {
        for skin in SkinId::ALL {
            let palette = skin.palette();
            let text = skin_text(
                skin.label(),
                &palette,
                skin.recommended_decor(),
                skin.recommended_backdrop(),
            );
            assert!(text.is_ascii(), "{}", skin.label());
            let read = parse_skin("x", &text).unwrap_or_else(|e| panic!("{}: {e}", skin.label()));
            assert_eq!(read.name, skin.label());
            assert_eq!(read.palette.is_light, palette.is_light);
            assert_eq!(read.palette.card_fill, palette.card_fill);
            assert_eq!(read.palette.text_primary, palette.text_primary);
            assert_eq!(read.palette.pad_colors, palette.pad_colors);
            assert_eq!(read.decor, Some(skin.recommended_decor()));
            assert_eq!(read.backdrop, Some(skin.recommended_backdrop()));
        }
    }

    fn sample() -> serde_json::Value {
        let text = skin_text(
            "Sample",
            &SkinId::MidnightBooth.palette(),
            CardDecorStyle::Clean,
            BackdropStyle::Solid,
        );
        serde_json::from_str(&text).expect("json")
    }

    #[test]
    fn broken_and_unreadable_skins_are_refused_with_a_reason() {
        assert!(parse_skin("x", "{}")
            .expect_err("empty")
            .contains("not a skin file"));

        let mut doc = sample();
        doc["djcraft_skin"] = 3.into();
        assert!(parse_skin("x", &doc.to_string())
            .expect_err("version")
            .contains("format 3"));

        let mut doc = sample();
        doc["colors"]["deck_a"] = "red".into();
        let error = parse_skin("x", &doc.to_string()).expect_err("colour");
        assert!(error.contains("deck_a: 'red' is not a colour"), "{error}");

        let mut doc = sample();
        doc["colors"]["pads"] = serde_json::json!(["#000000"]);
        assert!(parse_skin("x", &doc.to_string())
            .expect_err("pads")
            .contains("8 colours"));

        let mut doc = sample();
        doc["colors"]["text_primary"] = doc["colors"]["card_fill"].clone();
        let error = parse_skin("x", &doc.to_string()).expect_err("contrast");
        assert!(
            error.contains("text_primary on card_fill has a contrast of 1.0"),
            "{error}"
        );

        let mut doc = sample();
        doc["name"] = "  \u{7}  ".into();
        assert!(parse_skin("x", &doc.to_string())
            .expect_err("name")
            .contains("no name"));

        // Decoration and backdrop are optional.
        let mut doc = sample();
        doc.as_object_mut().expect("object").remove("backdrop");
        doc.as_object_mut()
            .expect("object")
            .remove("card_decoration");
        let skin = parse_skin("mine", &doc.to_string()).expect("optional parts");
        assert_eq!(
            (skin.id.as_str(), skin.decor, skin.backdrop),
            ("mine", None, None)
        );
    }

    #[test]
    fn a_folder_gives_its_good_skins_by_name_and_names_the_bad_files() {
        let dir = std::env::temp_dir().join(format!("djcraft-skins-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(read_skin_files(&dir).0.is_empty());
        std::fs::create_dir_all(&dir).expect("dir");
        let mut zed = sample();
        zed["name"] = "zed".into();
        std::fs::write(dir.join("b.json"), zed.to_string()).expect("write");
        let mut alpha = sample();
        alpha["name"] = "Alpha".into();
        std::fs::write(dir.join("a-file.json"), alpha.to_string()).expect("write");
        std::fs::write(dir.join("bad.json"), "nope").expect("write");
        std::fs::write(dir.join("notes.txt"), "ignored").expect("write");
        let (skins, problems) = read_skin_files(&dir);
        let names: Vec<&str> = skins.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Alpha", "zed"]);
        assert_eq!(skins[0].id, "a-file");
        assert_eq!(problems.len(), 1);
        assert!(
            problems[0].starts_with("bad.json: not a skin file"),
            "{problems:?}"
        );
        assert_eq!(free_file(&dir, "b"), dir.join("b-2.json"));
        assert_eq!(free_file(&dir, "new"), dir.join("new.json"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn contrast_runs_from_one_to_twenty_one() {
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
        assert!((contrast(Color32::WHITE, Color32::WHITE) - 1.0).abs() < 0.01);
    }
}
