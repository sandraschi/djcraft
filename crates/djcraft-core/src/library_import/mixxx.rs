#![forbid(unsafe_code)]
//! Reads a Mixxx library (`mixxxdb.sqlite`): tracks, playlists, crates and hot cues.
//!
//! The database is opened read-only. Beatgrids are not read: Mixxx stores them as a protobuf
//! blob, so only the tempo comes across and DJCraft finds the grid anchor itself.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags, Row};

use super::{
    chromatic_key_to_camelot, normalize_key, ImportedCue, ImportedLibrary, ImportedPlaylist,
    ImportedTrack, MAX_CUE_SLOTS,
};
use crate::DjError;

/// Mixxx `cues.type` value of a hot cue.
const CUE_TYPE_HOT: i64 = 1;

fn err(what: &str) -> impl Fn(rusqlite::Error) -> DjError + '_ {
    move |e| DjError::Deck(format!("Mixxx library: {what} failed: {e}"))
}

/// SQLite columns are loosely typed (Mixxx keeps the year as text); read whatever is there.
pub(super) fn text(row: &Row, idx: usize) -> String {
    match row.get::<_, Value>(idx) {
        Ok(Value::Text(s)) => s,
        Ok(Value::Integer(n)) => n.to_string(),
        Ok(Value::Real(f)) => f.to_string(),
        _ => String::new(),
    }
}

pub(super) fn real(row: &Row, idx: usize) -> f64 {
    match row.get::<_, Value>(idx) {
        Ok(Value::Real(f)) if f.is_finite() => f,
        Ok(Value::Integer(n)) => n as f64,
        Ok(Value::Text(s)) => s.trim().parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

pub(super) fn int(row: &Row, idx: usize) -> i64 {
    match row.get::<_, Value>(idx) {
        Ok(Value::Integer(n)) => n,
        Ok(Value::Real(f)) if f.is_finite() => f as i64,
        Ok(Value::Text(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// First four-digit year in a text like `2019-05-01` or `1971`.
pub(super) fn year_from(text: &str) -> i32 {
    let digits: String = text.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.len() == 4 {
        digits.parse().unwrap_or(0)
    } else {
        0
    }
}

pub(super) fn has_column(conn: &Connection, table: &str, column: &str) -> bool {
    conn.prepare(&format!("PRAGMA table_info({table})"))
        .and_then(|mut stmt| {
            let names = stmt.query_map([], |r| r.get::<_, String>(1))?;
            Ok(names.flatten().any(|n| n.eq_ignore_ascii_case(column)))
        })
        .unwrap_or(false)
}

pub(super) fn open_read_only(path: &Path, what: &str) -> Result<Connection, DjError> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| DjError::Deck(format!("Cannot open {what} {}: {e}", path.display())))
}

fn safe_name(name: &str) -> String {
    let cleaned = name.replace(['/', '\\'], "-");
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        "Untitled".to_string()
    } else {
        cleaned.to_string()
    }
}

/// Reads the Mixxx database at `db_path`.
pub fn read_mixxx_library(db_path: &Path) -> Result<ImportedLibrary, DjError> {
    let conn = open_read_only(db_path, "Mixxx library")?;
    let mut library = ImportedLibrary {
        source: "Mixxx".to_string(),
        ..ImportedLibrary::default()
    };

    let key_id = if has_column(&conn, "library", "key_id") {
        "l.key_id"
    } else {
        "0"
    };
    // Locations are read on their own: Mixxx declares `library.location` in a way that keeps
    // SQLite from joining the two tables by row id, and a join scans one table per track.
    let mut locations: HashMap<i64, String> = HashMap::new();
    {
        let mut stmt = conn
            .prepare("SELECT id, location FROM track_locations WHERE COALESCE(fs_deleted, 0) = 0")
            .map_err(err("read locations"))?;
        let mut rows = stmt.query([]).map_err(err("read locations"))?;
        while let Some(row) = rows.next().map_err(err("read locations"))? {
            locations.insert(int(row, 0), text(row, 1));
        }
    }
    let sql = format!(
        "SELECT l.id, l.location, l.artist, l.title, l.album, l.genre, l.year, l.comment,
                l.duration, l.bpm, l.key, {key_id}, l.rating, l.timesplayed, l.samplerate
         FROM library l WHERE COALESCE(l.mixxx_deleted, 0) = 0
         ORDER BY l.id"
    );
    // Track id -> (index into library.tracks, sample rate).
    let mut by_id: HashMap<i64, (usize, f64)> = HashMap::new();
    {
        let mut stmt = conn.prepare(&sql).map_err(err("read tracks"))?;
        let mut rows = stmt.query([]).map_err(err("read tracks"))?;
        while let Some(row) = rows.next().map_err(err("read tracks"))? {
            let Some(path) = locations
                .get(&int(row, 1))
                .filter(|p| !p.trim().is_empty())
                .cloned()
            else {
                continue;
            };
            let key_index = int(row, 11);
            // Mixxx numbers keys 1..=24 (C major first, then the minors); 0 is "none".
            let key = if (1..=24).contains(&key_index) {
                chromatic_key_to_camelot(key_index as u32 - 1).to_string()
            } else {
                normalize_key(&text(row, 10))
            };
            by_id.insert(int(row, 0), (library.tracks.len(), real(row, 14)));
            library.tracks.push(ImportedTrack {
                path,
                artist: text(row, 2),
                title: text(row, 3),
                album: text(row, 4),
                genre: text(row, 5),
                year: year_from(&text(row, 6)),
                comment: text(row, 7),
                duration_sec: real(row, 8).max(0.0),
                bpm: real(row, 9).max(0.0),
                key,
                rating: int(row, 12).clamp(0, 5) as i32,
                play_count: int(row, 13).max(0),
                ..ImportedTrack::default()
            });
        }
    }

    // Hot cues. Positions are in stereo samples: two per audio frame.
    let mut skipped_cues = 0usize;
    {
        let has_label = has_column(&conn, "cues", "label");
        let has_color = has_column(&conn, "cues", "color");
        let sql = format!(
            "SELECT track_id, position, hotcue, {}, {} FROM cues
             WHERE type = {CUE_TYPE_HOT} AND hotcue >= 0 AND position >= 0
             ORDER BY track_id, hotcue",
            if has_label { "label" } else { "''" },
            if has_color { "color" } else { "NULL" },
        );
        let mut stmt = conn.prepare(&sql).map_err(err("read cues"))?;
        let mut rows = stmt.query([]).map_err(err("read cues"))?;
        while let Some(row) = rows.next().map_err(err("read cues"))? {
            let slot = int(row, 2) as usize;
            let Some(&(idx, sample_rate)) = by_id.get(&int(row, 0)) else {
                continue;
            };
            if slot >= MAX_CUE_SLOTS || sample_rate <= 0.0 {
                skipped_cues += 1;
                continue;
            }
            let color = match row.get::<_, Value>(4) {
                Ok(Value::Integer(c)) => Some([(c >> 16) as u8, (c >> 8) as u8, c as u8]),
                _ => None,
            };
            library.tracks[idx].cues.push(ImportedCue {
                slot,
                position_sec: real(row, 1) / (sample_rate * 2.0),
                label: text(row, 3),
                color,
            });
        }
    }
    if skipped_cues > 0 {
        library.warnings.push(format!(
            "{skipped_cues} hot cue(s) skipped (slot above {MAX_CUE_SLOTS} or unknown sample rate)"
        ));
    }

    let path_of = |track_id: i64| by_id.get(&track_id).map(|(idx, _)| *idx);
    let mut collect = |folder: &str, list_sql: &str, member_sql: &str| -> Result<(), DjError> {
        let mut lists = conn.prepare(list_sql).map_err(err("read playlists"))?;
        let named: Vec<(i64, String)> = lists
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, text(r, 1))))
            .map_err(err("read playlists"))?
            .flatten()
            .collect();
        let mut members = conn
            .prepare(member_sql)
            .map_err(err("read playlist tracks"))?;
        for (id, name) in named {
            let tracks: Vec<String> = members
                .query_map([id], |r| r.get::<_, i64>(0))
                .map_err(err("read playlist tracks"))?
                .flatten()
                .filter_map(path_of)
                .map(|idx| library.tracks[idx].path.clone())
                .collect();
            library.playlists.push(ImportedPlaylist {
                path: format!("{folder}/{}", safe_name(&name)),
                tracks,
            });
        }
        Ok(())
    };
    // `hidden` is 0 for the user's playlists; Auto DJ and history are 1 and 2.
    collect(
        "Playlists",
        "SELECT id, name FROM Playlists WHERE COALESCE(hidden, 0) = 0 ORDER BY name",
        "SELECT track_id FROM PlaylistTracks WHERE playlist_id = ?1 ORDER BY position",
    )?;
    collect(
        "Crates",
        "SELECT id, name FROM crates ORDER BY name",
        "SELECT track_id FROM crate_tracks WHERE crate_id = ?1 ORDER BY track_id",
    )?;

    library
        .warnings
        .push("Beatgrids are not imported from Mixxx; tempo is.".to_string());
    Ok(library)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) struct TempFile(pub std::path::PathBuf);

    impl TempFile {
        pub(crate) fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("djcraft-import-{}-{name}", std::process::id()));
            let _ = std::fs::remove_file(&path);
            Self(path)
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn fixture(file: &TempFile) {
        let conn = Connection::open(&file.0).expect("create fixture");
        conn.execute_batch(
            "CREATE TABLE track_locations (id INTEGER PRIMARY KEY, location TEXT, fs_deleted INTEGER);
             CREATE TABLE library (id INTEGER PRIMARY KEY, artist TEXT, title TEXT, album TEXT,
                year TEXT, genre TEXT, comment TEXT, location INTEGER, duration REAL, bpm REAL,
                key TEXT, key_id INTEGER, rating INTEGER, timesplayed INTEGER,
                samplerate INTEGER, mixxx_deleted INTEGER);
             CREATE TABLE cues (id INTEGER PRIMARY KEY, track_id INTEGER, type INTEGER,
                position INTEGER, length INTEGER, hotcue INTEGER, label TEXT, color INTEGER);
             CREATE TABLE Playlists (id INTEGER PRIMARY KEY, name TEXT, hidden INTEGER);
             CREATE TABLE PlaylistTracks (id INTEGER PRIMARY KEY, playlist_id INTEGER,
                track_id INTEGER, position INTEGER);
             CREATE TABLE crates (id INTEGER PRIMARY KEY, name TEXT);
             CREATE TABLE crate_tracks (crate_id INTEGER, track_id INTEGER);

             INSERT INTO track_locations VALUES (1, 'E:/Music/one.mp3', 0),
                (2, 'E:/Music/two.flac', 0), (3, 'E:/Music/gone.mp3', 1),
                (4, 'E:/Music/removed.mp3', 0);
             INSERT INTO library VALUES
                (1, 'Ana', 'One', 'Roads', '2019-05-01', 'House', 'warm', 1, 300.5, 124.0,
                 'Am', 22, 4, 7, 44100, 0),
                (2, 'Ben', 'Two', '', 1998, 'Techno', '', 2, 200.0, NULL, 'F#m', 0, 0, 0, 48000, 0),
                (3, 'Cy', 'Gone', '', '', '', '', 3, 100.0, 120.0, '', 0, 0, 0, 44100, 0),
                (4, 'Di', 'Removed', '', '', '', '', 4, 100.0, 120.0, '', 0, 0, 0, 44100, 1);
             -- hot cue 0 at 10 s (44100 Hz, stereo samples), hot cue 9 out of range,
             -- an intro cue (type 6) that is not a hot cue
             INSERT INTO cues VALUES (1, 1, 1, 882000, 0, 0, 'Drop', 255),
                (2, 1, 1, 441000, 0, 9, '', 0), (3, 1, 6, 88200, 0, -1, '', 0),
                (4, 2, 1, 96000, 0, 3, '', 16711680);
             INSERT INTO Playlists VALUES (1, 'Auto DJ', 1), (2, 'Friday / Late', 0);
             INSERT INTO PlaylistTracks VALUES (1, 2, 2, 1), (2, 2, 1, 2), (3, 2, 4, 3),
                (4, 1, 1, 1);
             INSERT INTO crates VALUES (1, 'Warmup');
             INSERT INTO crate_tracks VALUES (1, 1);",
        )
        .expect("fill fixture");
    }

    #[test]
    fn reads_tracks_cues_playlists_and_crates() {
        let file = TempFile::new("mixxx.sqlite");
        fixture(&file);
        let lib = read_mixxx_library(&file.0).expect("read");

        assert_eq!(lib.source, "Mixxx");
        assert_eq!(
            lib.tracks.len(),
            2,
            "deleted and missing-on-disk rows are skipped"
        );
        let one = &lib.tracks[0];
        assert_eq!(one.path, "E:/Music/one.mp3");
        assert_eq!((one.artist.as_str(), one.album.as_str()), ("Ana", "Roads"));
        assert_eq!(one.year, 2019);
        assert_eq!(one.bpm, 124.0);
        assert_eq!(one.key, "8A", "key_id 22 is A minor");
        assert_eq!((one.rating, one.play_count), (4, 7));
        assert_eq!(
            one.cues.len(),
            1,
            "slot 9 and the intro cue are not hot cues"
        );
        assert_eq!(one.cues[0].slot, 0);
        assert!((one.cues[0].position_sec - 10.0).abs() < 1e-9);
        assert_eq!(one.cues[0].label, "Drop");
        assert_eq!(one.cues[0].color, Some([0, 0, 255]));

        let two = &lib.tracks[1];
        assert_eq!(two.year, 1998, "year stored as a number");
        assert_eq!(two.bpm, 0.0, "NULL tempo");
        assert_eq!(two.key, "11A", "falls back to the key text");
        assert!(
            (two.cues[0].position_sec - 1.0).abs() < 1e-9,
            "48 kHz track"
        );
        assert_eq!(two.cues[0].color, Some([255, 0, 0]));

        assert_eq!(lib.playlists.len(), 2, "Auto DJ is hidden");
        assert_eq!(lib.playlists[0].path, "Playlists/Friday - Late");
        assert_eq!(
            lib.playlists[0].tracks,
            vec!["E:/Music/two.flac", "E:/Music/one.mp3"],
            "playlist order, without the removed track"
        );
        assert_eq!(lib.playlists[1].path, "Crates/Warmup");
        assert!(lib
            .warnings
            .iter()
            .any(|w| w.contains("1 hot cue(s) skipped")));
    }

    #[test]
    fn a_missing_database_is_an_error_not_an_empty_library() {
        let file = TempFile::new("absent.sqlite");
        assert!(read_mixxx_library(&file.0).is_err());
    }
}
