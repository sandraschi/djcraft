#![forbid(unsafe_code)]
//! Finds the libraries of other DJ applications on this computer, so first-run setup can offer
//! to import them.
//!
//! Detection only looks at well-known folders and file names. Importing reads the other
//! application's files and never writes to them. Formats DJCraft cannot read are still
//! reported, with a note that says what to do instead.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::crates_db::CrateStore;
use crate::library_import::{read_library, ImportOptions, ImportOutcome};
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

/// A whole-library database [`read_library`] can read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedDatabase {
    /// One of [`crate::library_import::LIBRARY_FORMATS`].
    pub format: String,
    pub path: PathBuf,
}

/// One application's library as found on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedLibrary {
    pub app: DjApp,
    /// Folder the library lives in.
    pub root: PathBuf,
    /// Track databases: every track with its tags, tempo, key and cues.
    pub databases: Vec<DetectedDatabase>,
    /// Crate, playlist or collection files.
    pub files: Vec<PathBuf>,
    /// Set when part or all of the library cannot be imported, with what to do about it.
    pub note: Option<String>,
}

impl DetectedLibrary {
    pub fn importable(&self) -> bool {
        !self.files.is_empty() || !self.databases.is_empty()
    }

    /// "track database + 7 playlist file(s)".
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        match self.databases.len() {
            0 => {}
            1 => parts.push("track database".to_string()),
            n => parts.push(format!("{n} track databases")),
        }
        if !self.files.is_empty() {
            parts.push(format!("{} playlist file(s)", self.files.len()));
        }
        parts.join(" + ")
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
    /// Roots of the other drives: music drives carry their own Serato, VirtualDJ and Engine
    /// folders.
    pub drives: Vec<PathBuf>,
}

impl SearchRoots {
    /// Reads the environment and probes drive letters, which can take a moment when a network
    /// drive is not reachable; call it off the UI thread.
    pub fn from_env() -> Self {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let home = var("USERPROFILE").or_else(|| var("HOME"));
        let sub = |name: &str| home.as_ref().map(|h| h.join(name));
        let mut drives = Vec::new();
        if cfg!(windows) {
            for letter in b'D'..=b'Z' {
                let root = PathBuf::from(format!("{}:\\", letter as char));
                if root.is_dir() {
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

fn database(format: &str, path: PathBuf) -> Vec<DetectedDatabase> {
    if path.is_file() {
        vec![DetectedDatabase {
            format: format.to_string(),
            path,
        }]
    } else {
        Vec::new()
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
        let databases = database("serato-db", root.join("database V2"));
        let files = files_with_ext(&root.join("Subcrates"), &["crate"]);
        let note = (databases.is_empty() && files.is_empty())
            .then(|| "This Serato folder has no track database and no crates.".to_string());
        out.push(DetectedLibrary {
            app: DjApp::Serato,
            root,
            databases,
            files,
            note,
        });
    }
}

fn detect_virtualdj(roots: &SearchRoots, out: &mut Vec<DetectedLibrary>) {
    let mut homes: Vec<PathBuf> = [&roots.local_app_data, &roots.documents]
        .into_iter()
        .flatten()
        .map(|b| b.join("VirtualDJ"))
        .collect();
    // VirtualDJ keeps one track database per drive, next to the music.
    homes.extend(roots.drives.iter().map(|d| d.join("VirtualDJ")));
    for root in homes {
        if !root.is_dir() {
            continue;
        }
        let databases = database("vdj-db", root.join("database.xml"));
        let mut files = Vec::new();
        for sub in ["Folders", "Playlists", "MyLists"] {
            files.extend(files_with_ext(
                &root.join(sub),
                &["vdjfolder", "m3u", "m3u8"],
            ));
        }
        let note = (databases.is_empty() && files.is_empty()).then(|| {
            "No track database or playlists here. VirtualDJ keeps the track database on the \
             drive the music is on."
                .to_string()
        });
        out.push(DetectedLibrary {
            app: DjApp::VirtualDj,
            root,
            databases,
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
            databases: Vec::new(),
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
        databases: Vec::new(),
        files,
        note,
    });
}

/// Sticks and cards prepared for club players carry their own database.
fn detect_rekordbox_devices(roots: &SearchRoots, out: &mut Vec<DetectedLibrary>) {
    for drive in &roots.drives {
        let root = drive.join("PIONEER").join("rekordbox");
        let databases = database("rekordbox-usb", root.join("export.pdb"));
        if !databases.is_empty() {
            out.push(DetectedLibrary {
                app: DjApp::Rekordbox,
                root,
                databases,
                files: Vec::new(),
                note: None,
            });
        }
    }
}

fn detect_mixxx(roots: &SearchRoots, out: &mut Vec<DetectedLibrary>) {
    let homes = [
        roots.local_app_data.as_ref().map(|d| d.join("Mixxx")),
        roots.home.as_ref().map(|d| d.join(".mixxx")),
    ];
    for root in homes.into_iter().flatten() {
        let databases = database("mixxx", root.join("mixxxdb.sqlite"));
        if !databases.is_empty() {
            out.push(DetectedLibrary {
                app: DjApp::Mixxx,
                root,
                databases,
                files: Vec::new(),
                note: None,
            });
        }
    }
}

fn detect_engine(roots: &SearchRoots, out: &mut Vec<DetectedLibrary>) {
    let mut bases: Vec<PathBuf> = roots.music.iter().cloned().collect();
    bases.extend(roots.drives.iter().cloned());
    for root in bases.into_iter().map(|b| b.join("Engine Library")) {
        if !root.is_dir() {
            continue;
        }
        let found = root.join("Database2").join("m.db").is_file();
        out.push(DetectedLibrary {
            app: DjApp::EngineDj,
            databases: if found {
                vec![DetectedDatabase {
                    format: "engine".to_string(),
                    path: root.clone(),
                }]
            } else {
                Vec::new()
            },
            root,
            files: Vec::new(),
            note: (!found).then(|| {
                "This is an Engine Prime 1.x library, which cannot be imported. Open it once in \
                 Engine DJ 2 or later to convert it, or add the music folders themselves."
                    .to_string()
            }),
        });
    }
}

/// Every DJ library found under `roots`, importable ones first.
pub fn detect_dj_libraries(roots: &SearchRoots) -> Vec<DetectedLibrary> {
    let mut out = Vec::new();
    detect_serato(roots, &mut out);
    detect_virtualdj(roots, &mut out);
    detect_rekordbox(roots, &mut out);
    detect_rekordbox_devices(roots, &mut out);
    detect_traktor(roots, &mut out);
    detect_mixxx(roots, &mut out);
    detect_engine(roots, &mut out);
    out.sort_by_key(|lib| !lib.importable());
    out
}

/// What importing (or previewing) one detected library did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryImportReport {
    /// One outcome per track database.
    pub databases: Vec<ImportOutcome>,
    pub files_imported: usize,
    /// Track entries read from playlist files (a track in two crates counts twice).
    pub tracks: usize,
    /// Cues read from the audio files' own tags after a database import (Serato).
    pub tag_cues: usize,
    /// One line per database or file that could not be imported.
    pub failed: Vec<String>,
}

impl LibraryImportReport {
    /// One line for a status bar.
    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = self.databases.iter().map(ImportOutcome::summary).collect();
        if self.files_imported > 0 {
            parts.push(format!(
                "{} playlist file(s) with {} track entries",
                self.files_imported, self.tracks
            ));
        }
        if self.tag_cues > 0 {
            parts.push(format!("{} cue(s) from file tags", self.tag_cues));
        }
        if !self.failed.is_empty() {
            parts.push(format!("{} failed", self.failed.len()));
        }
        if parts.is_empty() {
            "nothing to import".to_string()
        } else {
            parts.join("; ")
        }
    }
}

/// Imports `library` into `store`: track databases first, so that the playlists imported after
/// them refer to tracks that already carry their data. With `dry_run` the databases are only
/// previewed and playlist files are not read. A database or file that fails is reported and
/// skipped.
pub fn import_detected_library(
    store: &CrateStore,
    library: &DetectedLibrary,
    dry_run: bool,
) -> LibraryImportReport {
    let mut report = LibraryImportReport::default();
    for db in &library.databases {
        let result = read_library(&db.format, &db.path).and_then(|read| {
            let outcome = store.apply_import(&read, ImportOptions { dry_run })?;
            Ok((read, outcome))
        });
        match result {
            Ok((read, outcome)) => {
                // Serato keeps hot cues in the audio files; read them for the tracks that
                // just arrived.
                if !dry_run && library.app == DjApp::Serato {
                    for track in &read.tracks {
                        let path = crate::library_import::normalize_path(&track.path);
                        if Path::new(&path).is_file() {
                            report.tag_cues += store.import_id3_into_track(&path).unwrap_or(0);
                        }
                    }
                }
                report.databases.push(outcome);
            }
            Err(e) => report.failed.push(format!("{}: {e}", db.path.display())),
        }
    }
    if dry_run {
        return report;
    }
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
                drives: vec![self.0.join("DriveE")],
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
        tree.file("DriveE/VirtualDJ/database.xml", "");
        tree.file("Documents/rekordbox.xml", "");
        tree.file(
            "Documents/Native Instruments/Traktor 3.11.1/collection.nml",
            "",
        );
        tree.file("Local/Mixxx/mixxxdb.sqlite", "");
        tree.file("Music/Engine Library/Database2/m.db", "");
        tree.file("DriveE/Engine Library/m.db", "");
        tree.file("DriveE/PIONEER/rekordbox/export.pdb", "");

        let libs = detect_dj_libraries(&tree.roots());
        let serato = find(&libs, DjApp::Serato);
        assert_eq!(serato.files.len(), 2);
        assert_eq!(serato.databases[0].format, "serato-db");
        assert_eq!(serato.describe(), "track database + 2 playlist file(s)");

        let vdj: Vec<_> = libs.iter().filter(|l| l.app == DjApp::VirtualDj).collect();
        assert_eq!(
            vdj.len(),
            2,
            "home folder and the database on the music drive"
        );
        assert!(vdj
            .iter()
            .any(|l| l.files.len() == 2 && l.databases.is_empty()));
        assert!(vdj
            .iter()
            .any(|l| l.databases.len() == 1 && l.databases[0].format == "vdj-db"));

        let rb: Vec<_> = libs.iter().filter(|l| l.app == DjApp::Rekordbox).collect();
        assert_eq!(
            rb.len(),
            2,
            "the xml export and the device export on the drive"
        );
        assert!(rb.iter().any(|l| l.files.len() == 1));
        assert!(rb
            .iter()
            .any(|l| l.databases.len() == 1 && l.databases[0].format == "rekordbox-usb"));
        assert_eq!(find(&libs, DjApp::Traktor).files.len(), 1);
        assert_eq!(find(&libs, DjApp::Mixxx).databases[0].format, "mixxx");

        let engine: Vec<_> = libs.iter().filter(|l| l.app == DjApp::EngineDj).collect();
        assert_eq!(engine.len(), 2);
        let current = engine.iter().find(|l| l.importable()).expect("Engine DJ 2");
        assert!(current.databases[0].path.ends_with("Engine Library"));
        let old = engine
            .iter()
            .find(|l| !l.importable())
            .expect("Engine Prime 1");
        assert!(old.note.as_deref().unwrap_or("").contains("1.x"));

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
    fn import_runs_the_database_first_then_playlists_and_reports_failures() {
        let tree = TempTree::new("import");
        let db = tree.file(
            "DriveE/VirtualDJ/database.xml",
            r#"<VirtualDJ_Database Version="2024">
 <Song FilePath="C:\Music\one.mp3"><Tags Author="Ana" Title="One" />
  <Scan Bpm="0.5" Key="Am" /><Poi Pos="4.0" Num="1" /></Song>
</VirtualDJ_Database>"#,
        );
        let good = tree.file(
            "DriveE/VirtualDJ/Playlists/Warmup.m3u",
            "#EXTM3U\nC:\\Music\\one.mp3\nC:\\Music\\two.mp3\n",
        );
        let missing = tree.0.join("DriveE/VirtualDJ/Playlists/Gone.m3u");
        let library = DetectedLibrary {
            app: DjApp::VirtualDj,
            root: tree.0.join("DriveE/VirtualDJ"),
            databases: vec![DetectedDatabase {
                format: "vdj-db".to_string(),
                path: db,
            }],
            files: vec![good, missing],
            note: None,
        };
        let store = CrateStore::open_in_memory().expect("store");

        let preview = import_detected_library(&store, &library, true);
        assert_eq!(preview.databases[0].tracks_new, 1);
        assert_eq!(
            preview.files_imported, 0,
            "a preview reads no playlist files"
        );
        assert_eq!(store.track_count().expect("count"), 0);

        let report = import_detected_library(&store, &library, false);
        assert_eq!(report.databases[0].tracks_new, 1);
        assert_eq!(report.databases[0].cues, 1);
        assert_eq!(report.files_imported, 1);
        assert_eq!(report.tracks, 2);
        assert_eq!(report.failed.len(), 1);
        assert!(report.failed[0].contains("Gone.m3u"));
        assert!(report.summary().contains("1 new"));
        assert_eq!(store.track_count().expect("count"), 2);
        // The playlist import that ran second did not wipe what the database brought.
        let cues = store
            .get_track_hot_cues("C:\\Music\\one.mp3")
            .expect("cues");
        assert_eq!(cues[0], Some(4.0));
    }
}
