#![forbid(unsafe_code)]
//! The art sets that come with DJCraft. They are in the skin list without a file on disk.
//! Listing them costs only their colours; the image is drawn or decoded when one is chosen.

use egui::ColorImage;

use crate::skin_art::{check_art, decode_atlas, LoadedArt};
use crate::skin_files::{parse_skin, skin_text_with_art, SkinFile};
use crate::skin_vintage as vintage;
use crate::skins::{BackdropStyle, CardDecorStyle};

/// Id and name of every built-in art set, in the order of the list.
const SETS: [(&str, &str); 3] = [
    (vintage::ID, vintage::NAME),
    (vintage::ID_3D, vintage::NAME_3D),
    (vintage::ID_PAINTED, vintage::NAME_PAINTED),
];

/// The built-in art sets, without their images.
pub(crate) fn built_in_skins() -> Vec<SkinFile> {
    SETS.iter()
        .filter_map(|(id, name)| {
            let text = skin_text_with_art(
                name,
                &vintage::palette(),
                CardDecorStyle::Clean,
                BackdropStyle::Solid,
                Some(vintage::art_doc()),
            );
            let mut skin = parse_skin(id, &text).ok()?;
            skin.built_in = true;
            Some(skin)
        })
        .collect()
}

/// The images of the built-in art set `id`.
pub(crate) fn built_in_art(id: &str) -> Result<LoadedArt, String> {
    let atlas: ColorImage = match id {
        vintage::ID => vintage::atlas(),
        vintage::ID_3D => decode_atlas(vintage::ATLAS_3D_PNG)?,
        vintage::ID_PAINTED => decode_atlas(vintage::ATLAS_PAINTED_PNG)?,
        _ => return Err(format!("no built-in skin is called {id}")),
    };
    check_art(&vintage::art_doc(), atlas)
}

/// Adds the built-in sets to the skins read from disk. A skin on disk with the same id
/// wins, so a copy somebody edited is not hidden.
pub(crate) fn with_built_in(mut from_disk: Vec<SkinFile>) -> Vec<SkinFile> {
    let mut skins: Vec<SkinFile> = built_in_skins()
        .into_iter()
        .filter(|own| from_disk.iter().all(|skin| skin.id != own.id))
        .collect();
    skins.append(&mut from_disk);
    skins
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_set_is_listed_and_its_images_load() {
        let skins = built_in_skins();
        assert_eq!(skins.len(), SETS.len());
        for skin in &skins {
            assert!(skin.built_in && skin.art.is_none(), "{}", skin.id);
            let art = built_in_art(&skin.id).expect("art").art;
            assert!(
                art.knob.is_some() && art.card.is_some() && art.card_tile,
                "{}",
                skin.id
            );
        }
        assert!(built_in_art("nothing").is_err());
    }

    #[test]
    fn a_copy_saved_as_a_folder_loads_again_with_its_images() {
        let dir = std::env::temp_dir().join(format!("djcraft-skin-copy-{}", std::process::id()));
        for skin in built_in_skins() {
            let folder = dir.join(&skin.id);
            std::fs::create_dir_all(&folder).expect("folder");
            let text = skin_text_with_art(
                "Copy",
                &skin.palette,
                CardDecorStyle::Clean,
                BackdropStyle::Solid,
                skin.art_doc.clone(),
            );
            std::fs::write(folder.join(crate::skin_files::FOLDER_SKIN_FILE), text).expect("json");
            let atlas = built_in_art(&skin.id).expect("art").atlas;
            crate::skin_art::write_atlas(&folder, &atlas).expect("atlas");
        }
        let (skins, problems) = crate::skin_files::read_skin_files(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(skins.len(), SETS.len());
        assert!(skins.iter().all(|s| s.art.is_some() && !s.built_in));
    }

    #[test]
    fn a_skin_on_disk_replaces_the_built_in_one_with_its_id() {
        let mut edited = built_in_skins().remove(1);
        edited.built_in = false;
        edited.name = "Mine".to_string();
        let skins = with_built_in(vec![edited]);
        assert_eq!(skins.len(), SETS.len());
        let found: Vec<_> = skins.iter().filter(|s| s.id == vintage::ID_3D).collect();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Mine");
    }
}
