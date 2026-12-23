#![forbid(unsafe_code)]
//! Finds the libraries of other DJ applications on this computer, so first-run setup can offer
//! to import them.
//!
//! Detection only looks at well-known folders and file names; it never opens another
//! application's database. Formats DJCraft cannot read yet are still reported, with a note that
//! says what to do instead.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::crates_db::CrateStore;
use crate::rekordbox_xml::import_rekordbox_xml_file;
use crate::traktor_nml::import_traktor_nml_file;

/// How deep the search goes below a library root for nested playlist folders.
const MAX_DEPTH: usize = 5;
/// Upper bound on files collected per application, so a broken folder tree cannot stall setup.
const MAX_FILES: usize = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DjApp {
    Serato,
    VirtualDj,
    Rekordbox,
    Traktor,
    Mixxx,
    EngineDj,
}

impl DjApp {
    pub fn label(self) -> &'static str {
        match self {
            Self::Serato => "Serato DJ",
            Self::VirtualDj => "VirtualDJ",
            Self::Rekordbox => "rekordbox",
            Self::Traktor => "Traktor",
            Self::Mixxx => "Mixxx",
            Self::EngineDj => "Engine DJ",
        }
    }
}

/// One application's library as found on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedLibrary {
    pub app: DjApp,
    /// Folder the library lives in.
    pub root: PathBuf,
    /// Crate, playlist or collection files DJCraft can import.
    pub files: Vec<PathBuf>,
    /// Set when part or all of the library cannot be imported, with what to do about it.
    pub note: Option<String>,
}

impl DetectedLibrary {
    pub fn importable(&self) -> bool {
        !self.files.is_empty()
    }
}

/// The folders detection looks in. Built from the environment in the app, by hand in tests.
#[derive(Debug, Clone, Default)]
pub struct SearchRoots {
    pub home: Option<PathBuf>,
    pub documents: Option<PathBuf>,
    pub music: Option<PathBuf>,
    pub desktop: Option<PathBuf>,
    pub local_app_data: Option<PathBuf>,
    pub roaming_app_data: Option<PathBuf>,
    /// Roots of other drives (external music drives carry their own Serato folder).
    pub drives: Vec<PathBuf>,
}

impl SearchRoots {
    pub fn from_env() -> Self {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let home = var("USERPROFILE").or_else(|| var("HOME"));
        let sub = |name: &str| home.as_ref().map(|h| h.join(name));
        let mut drives = Vec::new();
        if cfg!(windows) {
            for letter in b'D'..=b'Z' {
                let root = PathBuf::from(format!("{}:\\", letter as char));
                if root.join("_Serato_").is_dir() {
                    drives.push(root);
                }
            }
        }
        Self {
            documents: sub("Documents"),
            music: sub("Music"),
            desktop: sub("Desktop"),
            local_app_data: var("LOCALAPPDATA").or_else(|| sub(".local/share")),
            roaming_app_data: var("APPDATA").or_else(|| sub(".config")),
            home,
            drives,
        }
    }
}

/// Files below `dir` (at most `MAX_DEPTH` levels) whose extension is one of `exts` (lower case).
fn files_with_ext(dir: &Path, exts: &[&str]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((cur, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| exts.contains(&e.to_lowercase().as_str()))
            {
                found.push(path);
                if found.len() >= MAX_FILES {
                    found.sort();
                    return found;
                }
            }
        }
    }
    found.sort();
    found
}

fn detect_serato(roots: &SearchRoots, out: &mut Vec<DetectedLibrary>) {
    let mut bases: Vec<PathBuf> = roots.music.iter().cloned().collect();
    bases.extend(roots.drives.iter().cloned());
    for base in bases {
        let root = base.join("_Serato_");
        if !root.is_dir() {
            continue;
        }
        let files = files_with_ext(&root.join("Subcrates"), &["crate"]);
        let note = files.is_empty().then(|| {
            "No crates in this Serato folder. Tracks that are only in the Serato library, not in \
             a crate, cannot be imported yet."
                .to_string()
        });
        out.push(DetectedLibrary {
            app: DjApp::Serato,
            root,
            files,
            note,
        });
    }
}

fn detect_virtualdj(roots: &SearchRoots, out: &mut Vec<DetectedLibrary>) {
    let homes = [&roots.local_app_data, &roots.documents];
    for root in homes.into_iter().flatten().map(|b| b.join("VirtualDJ")) {
        if !root.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        for sub in ["Folders", "Playlists", "MyLists"] {
            files.extend(files_with_ext(
                &root.join(sub),
                &["vdjfolder", "m3u", "m3u8"],
            ));
        }
        let note = Some(if files.is_empty() {
            "No playlists or virtual folders found. The VirtualDJ track database \
             (database.xml) cannot be imported yet."
                .to_string()
        } else {
            "Playlists and virtual folders are imported. Cues and BPM stored in the VirtualDJ \
             database (database.xml) are not."
                .to_string()
        });
        out.push(DetectedLibrary {
            app: DjApp::VirtualDj,
            root,
            files,
            note,
        });
    }
}

fn detect_traktor(roots: &SearchRoots, out: &mut Vec<DetectedLibrary>) {
    let Some(ni) = roots
        .documents
        .as_ref()
        .map(|d| d.join("Native Instruments"))
    else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(&ni) else {
        return;
    };
    // Every Traktor version keeps its own collection; the newest one is the library in use.
    let newest = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_lowercase().starts_with("traktor"))
        })
        .map(|p| p.join("collection.nml"))
        .filter(|p| p.is_file())
        .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    if let Some(collection) = newest {
        out.push(DetectedLibrary {
            app: DjApp::Traktor,
            root: collection.parent().unwrap_or(&ni).to_path_buf(),
            files: vec![collection],
            note: None,
        });
    }
}

fn detect_rekordbox(roots: &SearchRoots, out: &mut Vec<DetectedLibrary>) {
    let install = roots
        .roaming_app_data
        .as_ref()
        .map(|r| r.join("Pioneer").join("rekordbox"))
        .filter(|p| p.is_dir());
    let mut files = Vec::new();
    let places = [&roots.documents, &roots.desktop, &roots.music, &roots.home];
    for dir in places.into_iter().flatten() {
        let xml = dir.join("rekordbox.xml");
        if xml.is_file() && !files.contains(&xml) {
            files.push(xml);
        }
    }
    if files.is_empty() && install.is_none() {
        return;
    }
    let note = files.is_empty().then(|| {
        "rekordbox keeps its library in an encrypted database. In rekordbox choose File > Export \
         Collection in xml format, save it as rekordbox.xml in Documents, then scan again."
            .to_string()
    });
    let root = files
        .first()
        .and_then(|f| f.parent().map(Path::to_path_buf))
        .or(install)
        .unwrap_or_default();
    out.push(DetectedLibrary {
        app: DjApp::Rekordbox,
        root,
        files,
        note,
    });
}

fn detect_unsupported(roots: &SearchRoots, out: &mut Vec<DetectedLibrary>) {
    let mixxx = [
        roots.local_app_data.as_ref().map(|d| d.join("Mixxx")),
        roots.home.as_ref().map(|d| d.join(".mixxx")),
    ];
    for root in mixxx.into_iter().flatten() {
        if root.join("mixxxdb.sqlite").is_file() {
            out.push(DetectedLibrary {
                app: DjApp::Mixxx,
                root,
                files: Vec::new(),
                note: Some(
                    "The Mixxx database cannot be imported yet. In Mixxx, export each playlist \
                     or crate as M3U and import those files in Crates & Gig Prep."
                        .to_string(),
                ),
            });
        }
    }
    if let Some(root) = roots.music.as_ref().map(|m| m.join("Engine Library")) {
        if root.is_dir() {
            out.push(DetectedLibrary {
                app: DjApp::EngineDj,
                root,
                files: Vec::new(),
                note: Some(
                    "The Engine DJ database cannot be imported yet. Add the music folders \
                     themselves instead."
                        .to_string(),
                ),
            });
        }
    }
}

/// Every DJ library found under `roots`, importable ones first.
pub fn detect_dj_libraries(roots: &SearchRoots) -> Vec<DetectedLibrary> {
    let mut out = Vec::new();
    detect_serato(roots, &mut out);
    detect_virtualdj(roots, &mut out);
    detect_rekordbox(roots, &mut out);
    detect_traktor(roots, &mut out);
    detect_unsupported(roots, &mut out);
    out.sort_by_key(|lib| !lib.importable());
    out
}

/// What importing one detected library did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryImportReport {
    pub files_imported: usize,
    /// Track entries read from those files (a track in two crates counts twice).
    pub tracks: usize,
    /// One line per file that could not be imported.
    pub failed: Vec<String>,
}

/// Imports every file of `library` into `store`. A file that fails is reported and skipped.
pub fn import_detected_library(
    store: &CrateStore,
    library: &DetectedLibrary,
) -> LibraryImportReport {
    let mut report = LibraryImportReport::default();
    for file in &library.files {
        let ext = file
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_lowercase)
            .unwrap_or_default();
        let result = match ext.as_str() {
            "crate" => store.import_serato_crate(file),
            "vdjfolder" | "m3u" | "m3u8" => store.import_vdj_file(file),
            "xml" => import_rekordbox_xml_file(store, file),
            "nml" => import_traktor_nml_file(store, file),
            other => Err(crate::DjError::Deck(format!(
                "Unknown library file type '.{other}'"
            ))),
        };
        match result {
            Ok(summary) => {
                report.files_imported += 1;
                report.tracks += summary.imported_tracks;
            }
            Err(e) => report.failed.push(format!("{}: {e}", file.display())),
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempTree(PathBuf);

    impl TempTree {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("djcraft-djapps-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp tree");
            Self(dir)
        }

        fn file(&self, rel: &str, content: &str) -> PathBuf {
            let path = self.0.join(rel);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("create dirs");
            std::fs::write(&path, content).expect("write file");
            path
        }

        fn roots(&self) -> SearchRoots {
            SearchRoots {
                home: Some(self.0.clone()),
                documents: Some(self.0.join("Documents")),
                music: Some(self.0.join("Music")),
                desktop: Some(self.0.join("Desktop")),
                local_app_data: Some(self.0.join("Local")),
                roaming_app_data: Some(self.0.join("Roaming")),
                drives: Vec::new(),
            }
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn find(libs: &[DetectedLibrary], app: DjApp) -> &DetectedLibrary {
        libs.iter()
            .find(|l| l.app == app)
            .unwrap_or_else(|| panic!("{app:?} not detected"))
    }

    #[test]
    fn nothing_installed_detects_nothing() {
        let tree = TempTree::new("empty");
        assert!(detect_dj_libraries(&tree.roots()).is_empty());
    }

    #[test]
    fn finds_each_app_in_its_usual_place() {
        let tree = TempTree::new("all");
        tree.file("Music/_Serato_/Subcrates/House.crate", "");
        tree.file("Music/_Serato_/Subcrates/House%%Deep.crate", "");
        tree.file("Music/_Serato_/database V2", "");
        tree.file("Local/VirtualDJ/Folders/Gigs/Friday.vdjfolder", "");
        tree.file("Local/VirtualDJ/Playlists/Warmup.m3u", "");
        tree.file("Local/VirtualDJ/database.xml", "");
        tree.file("Documents/rekordbox.xml", "");
        tree.file(
            "Documents/Native Instruments/Traktor 3.11.1/collection.nml",
            "",
        );
        tree.file("Local/Mixxx/mixxxdb.sqlite", "");
        tree.file("Music/Engine Library/Database2/m.db", "");

        let libs = detect_dj_libraries(&tree.roots());
        assert_eq!(find(&libs, DjApp::Serato).files.len(), 2);
        let vdj = find(&libs, DjApp::VirtualDj);
        assert_eq!(vdj.files.len(), 2, "database.xml is not an importable file");
        assert!(vdj.note.as_deref().unwrap_or("").contains("database.xml"));
        assert_eq!(find(&libs, DjApp::Rekordbox).files.len(), 1);
        assert_eq!(find(&libs, DjApp::Traktor).files.len(), 1);
        for app in [DjApp::Mixxx, DjApp::EngineDj] {
            let lib = find(&libs, app);
            assert!(!lib.importable());
            assert!(
                lib.note.is_some(),
                "{app:?} must say why it is not imported"
            );
        }
        let first_blocked = libs.iter().position(|l| !l.importable()).unwrap_or(0);
        assert!(
            libs[first_blocked..].iter().all(|l| !l.importable()),
            "importable libraries are listed first"
        );
    }

    #[test]
    fn rekordbox_without_an_xml_export_says_how_to_make_one() {
        let tree = TempTree::new("rb");
        tree.file("Roaming/Pioneer/rekordbox/master.db", "");
        let libs = detect_dj_libraries(&tree.roots());
        let rb = find(&libs, DjApp::Rekordbox);
        assert!(!rb.importable());
        assert!(rb.note.as_deref().unwrap_or("").contains("Export"));
    }

    #[test]
    fn a_repeated_folder_sync_adds_only_new_files() {
        let tree = TempTree::new("sync");
        tree.file("Music/House/Artist - One.mp3", "");
        tree.file("Music/House/Deep/Artist - Two.flac", "");
        tree.file("Music/House/cover.jpg", "");
        let dir = tree.0.join("Music/House");
        let store = CrateStore::open_in_memory().expect("store");
        let crate_id = store.ensure_crate_path("Library/House").expect("crate");

        assert_eq!(
            store.sync_audio_folder(crate_id, &dir).expect("first sync"),
            2
        );
        assert_eq!(
            store
                .sync_audio_folder(crate_id, &dir)
                .expect("second sync"),
            0
        );
        tree.file("Music/House/Artist - Three.wav", "");
        assert_eq!(
            store.sync_audio_folder(crate_id, &dir).expect("third sync"),
            1
        );
        assert_eq!(store.track_count().expect("count"), 3);
        assert!(store
            .sync_audio_folder(crate_id, &tree.0.join("Nowhere"))
            .is_err());
    }

    #[test]
    fn import_reads_playlists_and_reports_files_it_cannot_read() {
        let tree = TempTree::new("import");
        let good = tree.file(
            "Local/VirtualDJ/Playlists/Warmup.m3u",
            "#EXTM3U\nC:/Music/one.mp3\nC:/Music/two.mp3\n",
        );
        let missing = tree.0.join("Local/VirtualDJ/Playlists/Gone.m3u");
        let store = CrateStore::open_in_memory().expect("store");
        let library = DetectedLibrary {
            app: DjApp::VirtualDj,
            root: tree.0.join("Local/VirtualDJ"),
            files: vec![good, missing],
            note: None,
        };
        let report = import_detected_library(&store, &library);
        assert_eq!(report.files_imported, 1);
        assert_eq!(report.tracks, 2);
        assert_eq!(report.failed.len(), 1);
        assert!(report.failed[0].contains("Gone.m3u"));
    }
}
