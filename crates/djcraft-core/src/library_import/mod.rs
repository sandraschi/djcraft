#![forbid(unsafe_code)]
//! Whole-library import from other DJ applications.
//!
//! Each source (`mixxx`, `vdj_db`, `serato_db`, `engine`) is a reader that turns another
//! application's database into an [`ImportedLibrary`] without ever writing to it.
//! [`CrateStore::apply_import`] then merges that into the DJCraft library in one transaction.
//!
//! Merge rule: an imported value fills an empty field. It never replaces a value DJCraft
//! analysed or the user set, and imported cues are written only for tracks that have none, so
//! running the same import twice changes nothing.

pub mod engine;
pub mod mixxx;
pub mod plex;
mod rekordbox_anlz;
pub mod rekordbox_pdb;
pub mod serato_db;
pub mod vdj_db;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::crates_db::CrateStore;
use crate::rekordbox_xml::tonality_to_camelot;
use crate::DjError;

/// Hot-cue slots stored per track. Decks show the first four.
pub const MAX_CUE_SLOTS: usize = 8;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportedCue {
    pub slot: usize,
    pub position_sec: f64,
    pub label: String,
    pub color: Option<[u8; 3]>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportedTrack {
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub year: i32,
    pub comment: String,
    pub bpm: f64,
    /// Camelot when the source key could be read, else the source text.
    pub key: String,
    pub duration_sec: f64,
    /// 0..=5.
    pub rating: i32,
    pub play_count: i64,
    /// Position of a downbeat in seconds; 0 when the source has none.
    pub grid_anchor_sec: f64,
    pub cues: Vec<ImportedCue>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportedPlaylist {
    /// Slash-separated, without the `Imported/<source>` prefix.
    pub path: String,
    pub tracks: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportedLibrary {
    /// Application name, used as the crate folder: `Imported/<source>/...`.
    pub source: String,
    pub tracks: Vec<ImportedTrack>,
    pub playlists: Vec<ImportedPlaylist>,
    /// Things the reader skipped or could not read, one line each.
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ImportOptions {
    /// Work everything out and report it, but write nothing.
    pub dry_run: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportOutcome {
    pub source: String,
    pub dry_run: bool,
    pub tracks_new: usize,
    /// Known tracks that gained at least one value.
    pub tracks_updated: usize,
    pub tracks_unchanged: usize,
    pub playlists: usize,
    pub cues: usize,
    /// Tracks whose file is not on disk right now (imported anyway).
    pub missing_files: usize,
    pub warnings: Vec<String>,
}

impl ImportOutcome {
    pub fn summary(&self) -> String {
        format!(
            "{}{}: {} new, {} updated, {} unchanged track(s); {} playlist(s); {} cue(s); {} file(s) not on disk",
            if self.dry_run { "Preview of " } else { "" },
            self.source,
            self.tracks_new,
            self.tracks_updated,
            self.tracks_unchanged,
            self.playlists,
            self.cues,
            self.missing_files
        )
    }
}

/// Formats [`read_library`] understands.
pub const LIBRARY_FORMATS: [&str; 5] = ["mixxx", "vdj-db", "serato-db", "engine", "rekordbox-usb"];

/// Reads another application's library. `path` is the database file (or, for `engine`, the
/// `Engine Library` folder).
pub fn read_library(format: &str, path: &Path) -> Result<ImportedLibrary, DjError> {
    match format {
        "mixxx" => mixxx::read_mixxx_library(path),
        "vdj-db" => vdj_db::read_vdj_database(path),
        "serato-db" => serato_db::read_serato_database(path),
        "engine" => engine::read_engine_library(path),
        "rekordbox-usb" => rekordbox_pdb::read_rekordbox_export(path),
        other => Err(DjError::Deck(format!(
            "Unknown library format '{other}'. Expected one of: {}",
            LIBRARY_FORMATS.join(", ")
        ))),
    }
}

/// Brings a key in any common notation to Camelot (`8A`, `11B`). Unknown text is kept as is.
pub fn normalize_key(raw: &str) -> String {
    let text = raw.trim().replace('\u{266f}', "#").replace('\u{266d}', "b");
    if text.is_empty() {
        return String::new();
    }
    // Open Key: 1d..12d (major), 1m..12m (minor).
    let lower = text.to_lowercase();
    if let Some(num) = lower
        .strip_suffix('d')
        .or_else(|| lower.strip_suffix('m'))
        .and_then(|n| n.parse::<u32>().ok())
        .filter(|n| (1..=12).contains(n))
    {
        let camelot = (num + 6) % 12 + 1;
        let letter = if lower.ends_with('d') { 'B' } else { 'A' };
        return format!("{camelot}{letter}");
    }
    // Note names: first letter upper case, the rest as written ("bbm" -> "Bbm").
    let mut chars = text.chars();
    let fixed: String = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => return String::new(),
    };
    tonality_to_camelot(&fixed)
}

/// Key from a chromatic index: 0..=11 major from C, 12..=23 minor from C.
pub fn chromatic_key_to_camelot(index: u32) -> &'static str {
    crate::traktor_nml::traktor_key_to_camelot(index)
}

/// Windows drive paths use backslashes in the DJCraft library, whatever the source wrote.
pub fn normalize_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    if bytes.len() >= 3 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        raw.replace('/', "\\")
    } else {
        raw.to_string()
    }
}

/// Title and artist the folder scan would have guessed from the file name.
fn inferred_from_file_name(path: &str, title: &str) -> bool {
    let stem = Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim();
    title == stem
        || stem
            .split_once(" - ")
            .is_some_and(|(_, rest)| rest.trim() == title)
}

/// Adds the columns whole-library import needs to a database created before them.
pub(crate) fn migrate(conn: &Connection) -> Result<(), DjError> {
    let mut have = HashSet::new();
    {
        let mut stmt = conn
            .prepare("PRAGMA table_info(tracks)")
            .map_err(|e| DjError::Deck(format!("Read tracks schema failed: {e}")))?;
        let names = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .map_err(|e| DjError::Deck(format!("Read tracks schema failed: {e}")))?;
        for name in names.flatten() {
            have.insert(name);
        }
    }
    for (name, decl) in [
        ("album", "TEXT NOT NULL DEFAULT ''"),
        ("year", "INTEGER NOT NULL DEFAULT 0"),
        ("comment", "TEXT NOT NULL DEFAULT ''"),
        ("play_count", "INTEGER NOT NULL DEFAULT 0"),
        ("imported_from", "TEXT NOT NULL DEFAULT ''"),
    ] {
        if !have.contains(name) {
            conn.execute(&format!("ALTER TABLE tracks ADD COLUMN {name} {decl}"), [])
                .map_err(|e| DjError::Deck(format!("Add column {name} failed: {e}")))?;
        }
    }
    Ok(())
}

struct Existing {
    id: i64,
    title: String,
    artist: String,
    album: String,
    genre: String,
    year: i32,
    comment: String,
    bpm: f64,
    key: String,
    duration: f64,
    rating: i32,
    play_count: i64,
    grid: f64,
}

fn db_err(what: &str) -> impl Fn(rusqlite::Error) -> DjError + '_ {
    move |e| DjError::Deck(format!("{what} failed: {e}"))
}

impl CrateStore {
    /// Merges `library` into this store. See the module documentation for the merge rule.
    pub fn apply_import(
        &self,
        library: &ImportedLibrary,
        options: ImportOptions,
    ) -> Result<ImportOutcome, DjError> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(db_err("Begin import"))?;
        let mut outcome = ImportOutcome {
            source: library.source.clone(),
            dry_run: options.dry_run,
            warnings: library.warnings.clone(),
            ..ImportOutcome::default()
        };
        let now = Utc::now().to_rfc3339();
        let mut ids: HashMap<String, i64> = HashMap::with_capacity(library.tracks.len());

        for track in &library.tracks {
            let path = normalize_path(&track.path);
            if path.trim().is_empty() {
                continue;
            }
            if !plex::is_plex_track(&path) && !Path::new(&path).exists() {
                outcome.missing_files += 1;
            }
            let existing = self
                .conn
                .query_row(
                    "SELECT id, title, artist, album, genre, year, comment, bpm, musical_key,
                            duration_seconds, rating, play_count, beatgrid_offset_sec
                     FROM tracks WHERE path = ?1",
                    params![path],
                    |r| {
                        Ok(Existing {
                            id: r.get(0)?,
                            title: r.get(1)?,
                            artist: r.get(2)?,
                            album: r.get(3)?,
                            genre: r.get(4)?,
                            year: r.get(5)?,
                            comment: r.get(6)?,
                            bpm: r.get(7)?,
                            key: r.get(8)?,
                            duration: r.get(9)?,
                            rating: r.get(10)?,
                            play_count: r.get(11)?,
                            grid: r.get(12)?,
                        })
                    },
                )
                .optional()
                .map_err(db_err("Look up track"))?;

            let rating = track.rating.clamp(0, 5);
            let id = match existing {
                None => {
                    let title = if track.title.trim().is_empty() {
                        Path::new(&path)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Untitled")
                            .to_string()
                    } else {
                        track.title.clone()
                    };
                    self.conn
                        .execute(
                            "INSERT INTO tracks (path, title, artist, album, genre, year, comment,
                                bpm, musical_key, duration_seconds, rating, play_count,
                                beatgrid_offset_sec, imported_from, added_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                            params![
                                path,
                                title,
                                track.artist,
                                track.album,
                                track.genre,
                                track.year,
                                track.comment,
                                track.bpm.max(0.0),
                                track.key,
                                track.duration_sec.max(0.0),
                                rating,
                                track.play_count.max(0),
                                track.grid_anchor_sec,
                                library.source,
                                now
                            ],
                        )
                        .map_err(db_err("Insert track"))?;
                    outcome.tracks_new += 1;
                    self.conn.last_insert_rowid()
                }
                Some(old) => {
                    let empty_artist =
                        old.artist.trim().is_empty() || old.artist == "Unknown Artist";
                    let guessed_title =
                        old.title.trim().is_empty() || inferred_from_file_name(&path, &old.title);
                    let title = if guessed_title && !track.title.trim().is_empty() {
                        track.title.clone()
                    } else {
                        old.title.clone()
                    };
                    let artist = if empty_artist && !track.artist.trim().is_empty() {
                        track.artist.clone()
                    } else {
                        old.artist.clone()
                    };
                    let fill = |old: &str, new: &str| {
                        if old.trim().is_empty() {
                            new.to_string()
                        } else {
                            old.to_string()
                        }
                    };
                    let album = fill(&old.album, &track.album);
                    let genre = fill(&old.genre, &track.genre);
                    let comment = fill(&old.comment, &track.comment);
                    let key = fill(&old.key, &track.key);
                    let year = if old.year > 0 { old.year } else { track.year };
                    let bpm = if old.bpm > 0.0 {
                        old.bpm
                    } else {
                        track.bpm.max(0.0)
                    };
                    let duration = if old.duration > 0.0 {
                        old.duration
                    } else {
                        track.duration_sec.max(0.0)
                    };
                    let new_rating = if old.rating > 0 { old.rating } else { rating };
                    let play_count = old.play_count.max(track.play_count);
                    // A grid anchor is only meaningful together with the tempo it came with.
                    let grid = if old.grid == 0.0 && old.bpm <= 0.0 {
                        track.grid_anchor_sec
                    } else {
                        old.grid
                    };
                    let changed = title != old.title
                        || artist != old.artist
                        || album != old.album
                        || genre != old.genre
                        || comment != old.comment
                        || key != old.key
                        || year != old.year
                        || bpm != old.bpm
                        || duration != old.duration
                        || new_rating != old.rating
                        || play_count != old.play_count
                        || grid != old.grid;
                    if changed {
                        self.conn
                            .execute(
                                "UPDATE tracks SET title = ?1, artist = ?2, album = ?3, genre = ?4,
                                    year = ?5, comment = ?6, bpm = ?7, musical_key = ?8,
                                    duration_seconds = ?9, rating = ?10, play_count = ?11,
                                    beatgrid_offset_sec = ?12
                                 WHERE id = ?13",
                                params![
                                    title, artist, album, genre, year, comment, bpm, key, duration,
                                    new_rating, play_count, grid, old.id
                                ],
                            )
                            .map_err(db_err("Update track"))?;
                    }
                    let cues_added = self.import_cues(&path, &track.cues, true)?;
                    if changed || cues_added > 0 {
                        outcome.tracks_updated += 1;
                    } else {
                        outcome.tracks_unchanged += 1;
                    }
                    outcome.cues += cues_added;
                    ids.insert(path, old.id);
                    continue;
                }
            };
            outcome.cues += self.import_cues(&path, &track.cues, false)?;
            ids.insert(path, id);
        }

        let mut in_playlist: HashSet<i64> = HashSet::new();
        for playlist in &library.playlists {
            let name = playlist.path.trim().trim_matches('/');
            if name.is_empty() {
                continue;
            }
            let crate_id =
                self.ensure_crate_path(&format!("Imported/{}/{name}", library.source))?;
            let mut members = Vec::with_capacity(playlist.tracks.len());
            for raw in &playlist.tracks {
                let path = normalize_path(raw);
                let id = match ids.get(&path) {
                    Some(id) => *id,
                    None => {
                        // A playlist entry the source's track table did not list.
                        let known: Option<i64> = self
                            .conn
                            .query_row(
                                "SELECT id FROM tracks WHERE path = ?1",
                                params![path],
                                |r| r.get(0),
                            )
                            .optional()
                            .map_err(db_err("Look up playlist track"))?;
                        match known {
                            Some(id) => id,
                            None => {
                                let stem = Path::new(&path)
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("Untitled")
                                    .to_string();
                                self.conn
                                    .execute(
                                        "INSERT INTO tracks (path, title, imported_from, added_at)
                                         VALUES (?1, ?2, ?3, ?4)",
                                        params![path, stem, library.source, now],
                                    )
                                    .map_err(db_err("Insert playlist track"))?;
                                outcome.tracks_new += 1;
                                self.conn.last_insert_rowid()
                            }
                        }
                    }
                };
                ids.insert(path, id);
                in_playlist.insert(id);
                members.push(id);
            }
            self.fill_crate(crate_id, &members)?;
            outcome.playlists += 1;
        }

        let loose: Vec<i64> = {
            let mut loose: Vec<i64> = ids
                .values()
                .copied()
                .filter(|id| !in_playlist.contains(id))
                .collect();
            loose.sort_unstable();
            loose
        };
        if !loose.is_empty() {
            let crate_id =
                self.ensure_crate_path(&format!("Imported/{}/All Tracks", library.source))?;
            self.fill_crate(crate_id, &loose)?;
        }

        if options.dry_run {
            tx.rollback().map_err(db_err("Discard preview"))?;
        } else {
            tx.commit().map_err(db_err("Commit import"))?;
        }
        Ok(outcome)
    }

    /// Appends `track_ids` to a crate in order, skipping tracks already in it.
    fn fill_crate(&self, crate_id: i64, track_ids: &[i64]) -> Result<(), DjError> {
        let mut next: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(position) + 1, 0) FROM crate_tracks WHERE crate_id = ?1",
                params![crate_id],
                |r| r.get(0),
            )
            .map_err(db_err("Read crate order"))?;
        let mut stmt = self
            .conn
            .prepare_cached(
                "INSERT OR IGNORE INTO crate_tracks (crate_id, track_id, position)
                 VALUES (?1, ?2, ?3)",
            )
            .map_err(db_err("Prepare crate fill"))?;
        for id in track_ids {
            let added = stmt
                .execute(params![crate_id, id, next])
                .map_err(db_err("Add track to crate"))?;
            next += added as i64;
        }
        Ok(())
    }

    /// Writes cues for a track that has none. Returns how many were written.
    fn import_cues(
        &self,
        path: &str,
        cues: &[ImportedCue],
        check_existing: bool,
    ) -> Result<usize, DjError> {
        if cues.is_empty() {
            return Ok(0);
        }
        if check_existing {
            let have: i64 = self
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM track_cues WHERE track_path = ?1",
                    params![path],
                    |r| r.get(0),
                )
                .map_err(db_err("Count cues"))?;
            if have > 0 {
                return Ok(0);
            }
        }
        let mut written = 0usize;
        for cue in cues {
            if cue.slot >= MAX_CUE_SLOTS || !cue.position_sec.is_finite() || cue.position_sec < 0.0
            {
                continue;
            }
            let added = self
                .conn
                .execute(
                    "INSERT OR IGNORE INTO track_cues (track_path, slot, position_seconds)
                     VALUES (?1, ?2, ?3)",
                    params![path, cue.slot as i64, cue.position_sec],
                )
                .map_err(db_err("Save imported cue"))?;
            if added == 0 {
                continue;
            }
            written += 1;
            if !cue.label.is_empty() || cue.color.is_some() {
                let color = cue.color.map(|[r, g, b]| format!("{r},{g},{b}"));
                self.conn
                    .execute(
                        "INSERT OR IGNORE INTO track_cue_meta
                            (track_path, slot, label, color_rgb, behavior)
                         VALUES (?1, ?2, ?3, ?4, 'standard')",
                        params![path, cue.slot as i64, cue.label, color],
                    )
                    .map_err(db_err("Save imported cue label"))?;
            }
        }
        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(path: &str) -> ImportedTrack {
        ImportedTrack {
            path: path.to_string(),
            title: "Night Drive".to_string(),
            artist: "Ana".to_string(),
            album: "Roads".to_string(),
            bpm: 124.0,
            key: "8A".to_string(),
            duration_sec: 300.0,
            rating: 4,
            cues: vec![
                ImportedCue {
                    slot: 0,
                    position_sec: 12.5,
                    label: "Intro".to_string(),
                    color: Some([255, 0, 0]),
                },
                ImportedCue {
                    slot: 6,
                    position_sec: 200.0,
                    ..ImportedCue::default()
                },
                ImportedCue {
                    slot: 9,
                    position_sec: 1.0,
                    ..ImportedCue::default()
                },
            ],
            ..ImportedTrack::default()
        }
    }

    fn library() -> ImportedLibrary {
        ImportedLibrary {
            source: "TestApp".to_string(),
            tracks: vec![
                track("C:/Music/Ana - Night Drive.mp3"),
                track("C:/Music/loose.mp3"),
            ],
            playlists: vec![ImportedPlaylist {
                path: "Gigs/Friday".to_string(),
                tracks: vec![
                    "C:/Music/Ana - Night Drive.mp3".to_string(),
                    "C:/Music/only in playlist.mp3".to_string(),
                ],
            }],
            warnings: vec!["2 loops skipped".to_string()],
        }
    }

    fn count(store: &CrateStore, sql: &str) -> i64 {
        store.conn.query_row(sql, [], |r| r.get(0)).expect("count")
    }

    #[test]
    fn keys_in_any_notation_become_camelot() {
        for (raw, want) in [
            ("Am", "8A"),
            ("am", "8A"),
            ("F#m", "11A"),
            ("F\u{266f}m", "11A"),
            ("B\u{266d}", "6B"),
            ("bbm", "3A"),
            ("C", "8B"),
            ("8a", "8A"),
            ("12B", "12B"),
            ("1d", "8B"),
            ("1m", "8A"),
            ("6d", "1B"),
            ("12m", "7A"),
            ("", ""),
        ] {
            assert_eq!(normalize_key(raw), want, "key {raw:?}");
        }
        assert_eq!(normalize_key("weird"), "Weird", "unknown text is kept");
        assert_eq!(chromatic_key_to_camelot(0), "8B");
        assert_eq!(chromatic_key_to_camelot(21), "8A");
    }

    #[test]
    fn drive_paths_get_backslashes_and_others_stay() {
        assert_eq!(normalize_path("E:/Music/a.mp3"), "E:\\Music\\a.mp3");
        assert_eq!(normalize_path("/home/dj/a.mp3"), "/home/dj/a.mp3");
    }

    #[test]
    fn first_import_creates_tracks_playlists_and_cues() {
        let store = CrateStore::open_in_memory().expect("store");
        let outcome = store
            .apply_import(&library(), ImportOptions::default())
            .expect("import");
        assert_eq!(
            outcome.tracks_new, 3,
            "two listed plus one only in a playlist"
        );
        assert_eq!(outcome.playlists, 1);
        assert_eq!(outcome.cues, 4, "slot 9 is out of range on both tracks");
        assert_eq!(outcome.missing_files, 2);
        assert_eq!(outcome.warnings.len(), 1);
        assert_eq!(count(&store, "SELECT COUNT(*) FROM tracks"), 3);
        assert_eq!(
            count(
                &store,
                "SELECT COUNT(*) FROM crate_tracks ct JOIN crates c ON c.id = ct.crate_id
                 WHERE c.full_path = 'Imported/TestApp/Gigs/Friday'"
            ),
            2
        );
        assert_eq!(
            count(
                &store,
                "SELECT COUNT(*) FROM crate_tracks ct JOIN crates c ON c.id = ct.crate_id
                 WHERE c.full_path = 'Imported/TestApp/All Tracks'"
            ),
            1,
            "only the track that is in no playlist"
        );
        let cues = store
            .get_track_hot_cues("C:\\Music\\loose.mp3")
            .expect("cues");
        assert_eq!(cues[0], Some(12.5));
    }

    #[test]
    fn a_second_import_changes_nothing() {
        let store = CrateStore::open_in_memory().expect("store");
        store
            .apply_import(&library(), ImportOptions::default())
            .expect("first");
        let again = store
            .apply_import(&library(), ImportOptions::default())
            .expect("second");
        assert_eq!(again.tracks_new, 0);
        assert_eq!(again.tracks_updated, 0);
        assert_eq!(again.tracks_unchanged, 2);
        assert_eq!(again.cues, 0);
        assert_eq!(count(&store, "SELECT COUNT(*) FROM crate_tracks"), 3);
    }

    #[test]
    fn a_preview_reports_the_same_numbers_and_writes_nothing() {
        let store = CrateStore::open_in_memory().expect("store");
        let preview = store
            .apply_import(&library(), ImportOptions { dry_run: true })
            .expect("preview");
        assert!(preview.dry_run);
        assert_eq!(preview.tracks_new, 3);
        assert_eq!(count(&store, "SELECT COUNT(*) FROM tracks"), 0);
        assert_eq!(
            count(
                &store,
                "SELECT COUNT(*) FROM crates WHERE full_path LIKE 'Imported%'"
            ),
            0
        );
        let real = store
            .apply_import(&library(), ImportOptions::default())
            .expect("real");
        assert_eq!(real.tracks_new, preview.tracks_new);
        assert_eq!(real.cues, preview.cues);
    }

    #[test]
    fn imported_values_fill_gaps_but_never_replace_own_analysis_or_cues() {
        let store = CrateStore::open_in_memory().expect("store");
        let path = "C:\\Music\\Ana - Night Drive.mp3";
        // What a folder scan leaves behind, then DJCraft's own analysis and a user cue.
        store
            .upsert_track(path, "Night Drive", "Unknown Artist", "", 126.0, "", 0.0)
            .expect("scan");
        store
            .set_track_hot_cue(path, 0, Some(99.0))
            .expect("user cue");

        let outcome = store
            .apply_import(&library(), ImportOptions::default())
            .expect("import");
        assert_eq!(outcome.tracks_updated, 1);
        let (artist, bpm, key, album, rating): (String, f64, String, String, i32) = store
            .conn
            .query_row(
                "SELECT artist, bpm, musical_key, album, rating FROM tracks WHERE path = ?1",
                params![path],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .expect("row");
        assert_eq!(artist, "Ana", "placeholder artist is replaced");
        assert_eq!(bpm, 126.0, "own tempo is kept");
        assert_eq!(key, "8A", "empty key is filled");
        assert_eq!(album, "Roads");
        assert_eq!(rating, 4);
        let cues = store.get_track_hot_cues(path).expect("cues");
        assert_eq!(cues[0], Some(99.0), "the user's cue is kept");
        assert_eq!(
            count(
                &store,
                "SELECT COUNT(*) FROM track_cues WHERE track_path LIKE '%Night Drive%'"
            ),
            1,
            "no imported cue is added next to the user's"
        );
    }

    #[test]
    fn an_old_database_gains_the_new_columns() {
        let conn = Connection::open_in_memory().expect("db");
        conn.execute_batch(
            "CREATE TABLE tracks (id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL);
             INSERT INTO tracks (path, title) VALUES ('a.mp3', 'A');",
        )
        .expect("old schema");
        migrate(&conn).expect("first migration");
        migrate(&conn).expect("second migration is a no-op");
        let album: String = conn
            .query_row("SELECT album FROM tracks WHERE path = 'a.mp3'", [], |r| {
                r.get(0)
            })
            .expect("album column");
        assert_eq!(album, "");
    }
}
