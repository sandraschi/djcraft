#![forbid(unsafe_code)]
//! Skin files in the application: which one is chosen, its colours and texture, the sample
//! skin, and the Skin files block of the settings.

use crate::skin_files::*;
use crate::skins::{SkinId, SkinPalette};
use crate::DjCraftApp;

impl DjCraftApp {
    pub(crate) fn reload_skin_files(&mut self) {
        let (skins, problems) = skins_dir()
            .map(|dir| read_skin_files(&dir))
            .unwrap_or_default();
        self.file_skins = crate::skin_built_in::with_built_in(skins);
        self.file_skin_problems = problems;
        // The image of a skin may have changed on disk.
        self.skin_texture = None;
    }

    /// The colours of the chosen skin and, when it has images, its art as a texture.
    pub(crate) fn skinned_palette(&mut self, ctx: &egui::Context) -> SkinPalette {
        self.load_built_in_art();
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

    /// Fills in the images of a built-in art set the first time it is the chosen skin.
    fn load_built_in_art(&mut self) {
        if self.prefs.skin != SkinId::Custom {
            return;
        }
        let Some(id) = self.prefs.skin_file.as_deref() else {
            return;
        };
        let waiting = |skin: &&mut SkinFile| skin.id == id && skin.built_in && skin.art.is_none();
        if let Some(skin) = self.file_skins.iter_mut().find(waiting) {
            match crate::skin_built_in::built_in_art(id) {
                Ok(art) => skin.art = Some(art),
                Err(problem) => {
                    // Its colours still work; do not try again on every frame.
                    skin.built_in = false;
                    self.file_skin_problems.push(format!("{id}: {problem}"));
                }
            }
        }
    }

    /// Writes the sample skin with images into the skins folder and gives its id. Its
    /// images are drawn by code (`skin_sample::sample_atlas`), so no image file ships with DJCraft.
    pub(crate) fn write_sample_skin(&mut self) -> Result<String, String> {
        let sample = SkinId::CarbonDeck;
        let colours = sample.palette();
        let text = skin_text_with_art(
            "Steel Console (sample)",
            &colours,
            sample.recommended_decor(),
            sample.recommended_backdrop(),
            Some(crate::skin_sample::sample_art_doc()),
        );
        let atlas = crate::skin_sample::sample_atlas(colours.card_fill, colours.card_border);
        self.write_skin_folder("sample-steel-console", &text, |dir| {
            crate::skin_art::write_atlas(dir, &atlas)
        })
    }

    /// Writes the skin folder `id` with `skin.json` and the `atlas.png` that `write_atlas`
    /// puts into it, replacing what is there, and reads the skins again.
    fn write_skin_folder(
        &mut self,
        id: &str,
        text: &str,
        write_atlas: impl FnOnce(&std::path::Path) -> Result<(), String>,
    ) -> Result<String, String> {
        let dir = skins_dir()
            .ok_or("No folder for application data")?
            .join(id);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(FOLDER_SKIN_FILE), text).map_err(|e| e.to_string())?;
        write_atlas(&dir)?;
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
        let art = self
            .chosen_file_skin()
            .and_then(|skin| Some((skin.art_doc.clone()?, skin.art.clone()?.atlas)));
        let (doc, atlas) = art.unzip();
        let text = skin_text_with_art(
            &format!("My {}", self.skin_label()),
            &self.base_palette(),
            self.prefs.card_decor,
            self.prefs.backdrop,
            doc,
        );
        let id = free_id(&dir, "my-skin");
        // A skin with images is a folder, so that its image is there to edit as well.
        let written = match atlas {
            Some(atlas) => self
                .write_skin_folder(&id, &text, |dir| crate::skin_art::write_atlas(dir, &atlas))
                .map(|id| dir.join(id)),
            None => {
                let path = dir.join(format!("{id}.json"));
                std::fs::create_dir_all(&dir)
                    .and_then(|()| std::fs::write(&path, text))
                    .map(|()| path)
                    .map_err(|e| e.to_string())
            }
        };
        match written {
            Ok(path) => {
                self.status_msg = format!("Skin written: {}", path.display());
                self.reload_skin_files();
            }
            Err(e) => self.status_msg = format!("Skin not written: {e}"),
        }
    }

    /// The "Skin files" block of the settings.
    pub(crate) fn skin_files_ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        ui.heading("Skin files");
        let folder = skins_dir().map(|dir| dir.display().to_string());
        ui.label(
            egui::RichText::new(format!(
                "The Warm Vintage skins come with DJCraft. A skin file of your own sets the \
                 colours: put .json files into {} and press Reload. Format: docs/SKIN_FILES.md.",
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
        for problem in &self.file_skin_problems {
            ui.label(
                egui::RichText::new(format!("Not loaded: {problem}")).color(palette.text_primary),
            );
        }
        ui.horizontal(|ui| {
            if ui
                .button("Save the current skin as a file")
                .on_hover_text(
                    "Writes my-skin.json with the colours in use, or for a skin with images the \
                     folder my-skin with skin.json and atlas.png. Edit it, then Reload.",
                )
                .clicked()
            {
                self.save_skin_copy();
            }
            if ui
                .button("Add the sample skin with images")
                .on_hover_text(
                    "Writes the folder sample-steel-console with skin.json and atlas.png: knobs, \
                     faders, pads, platters and cards painted from an image. A start for a skin with images of your own.",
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
