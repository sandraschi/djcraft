#![forbid(unsafe_code)]
//! Reads an Engine DJ library (`Engine Library/Database2/m.db`, Engine DJ 2 and later):
//! tracks, the playlist tree, hot cues and the beatgrid anchor.
//!
//! Layout as documented by the libdjinterop project: track paths are relative to the
//! `Engine Library` folder; `quickCues`, `beatData` and `trackData` are zlib streams behind a
//! 4-byte big-endian length; playlists and their entries are linked lists. Up to schema 2.x
//! the blobs are columns of `Track`, from 3.0 they are in `PerformanceData`.
//!
//! Engine Prime 1.x (`m.db` next to `p.db`) is not read.
//! Not tested against a real Engine library yet (fixtures only).

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use rusqlite::types::Value;

use super::mixxx::{has_column, int, open_read_only, real, text};
use super::{ImportedCue, ImportedLibrary, ImportedPlaylist, ImportedTrack, MAX_CUE_SLOTS};
use crate::DjError;

/// Upper bound for one decompressed blob; real ones are a few kilobytes.
const MAX_BLOB: u64 = 16 * 1024 * 1024;

fn err(what: &str) -> impl Fn(rusqlite::Error) -> DjError + '_ {
    move |e| DjError::Deck(format!("Engine library: {what} failed: {e}"))
}

/// Engine numbers keys around the circle of fifths: 0 C major, 1 A minor, 2 G major, ...
pub fn engine_key_to_camelot(index: i64) -> String {
    if !(0..24).contains(&index) {
        return String::new();
    }
    let number = (7 + index / 2) % 12 + 1;
    format!("{number}{}", if index % 2 == 0 { 'B' } else { 'A' })
}

/// Undoes the 4-byte length plus zlib wrapping. An empty or broken blob gives `None`.
fn inflate(blob: &[u8]) -> Option<Vec<u8>> {
    let declared = u32::from_be_bytes(blob.get(..4)?.try_into().ok()?) as u64;
    if declared == 0 || declared > MAX_BLOB {
        return None;
    }
    let mut out = Vec::with_capacity(declared as usize);
    flate2::read::ZlibDecoder::new(&blob[4..])
        .take(MAX_BLOB)
        .read_to_end(&mut out)
        .ok()?;
    Some(out)
}

/// Sequential big- or little-endian reads that stop cleanly at the end of the data.
struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let bytes = self.data.get(self.pos..self.pos + N)?;
        self.pos += N;
        bytes.try_into().ok()
    }

    fn bytes(&mut self, len: usize) -> Option<&'a [u8]> {
        let bytes = self.data.get(self.pos..self.pos + len)?;
        self.pos += len;
        Some(bytes)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|b| b[0])
    }

    fn i64_be(&mut self) -> Option<i64> {
        self.take().map(i64::from_be_bytes)
    }

    fn f64_be(&mut self) -> Option<f64> {
        self.take().map(f64::from_be_bytes)
    }

    fn i64_le(&mut self) -> Option<i64> {
        self.take().map(i64::from_le_bytes)
    }

    fn f64_le(&mut self) -> Option<f64> {
        self.take().map(f64::from_le_bytes)
    }
}

/// Hot cues from a decompressed `quickCues` blob; positions are still in samples.
fn parse_quick_cues(data: &[u8]) -> Vec<(usize, f64, String, [u8; 3])> {
    let mut cur = Cursor::new(data);
    let mut cues = Vec::new();
    let Some(count) = cur.i64_be().filter(|n| (0..=64).contains(n)) else {
        return cues;
    };
    for slot in 0..count as usize {
        let Some(label) = cur
            .u8()
            .and_then(|len| cur.bytes(len as usize))
            .map(|b| String::from_utf8_lossy(b).to_string())
        else {
            break;
        };
        let (Some(offset), Some(argb)) = (cur.f64_be(), cur.take::<4>()) else {
            break;
        };
        // -1 marks an unset cue.
        if offset.is_finite() && offset >= 0.0 {
            cues.push((slot, offset, label, [argb[1], argb[2], argb[3]]));
        }
    }
    cues
}

/// Sample rate and the position (in samples) of a beat at or just after the start of the
/// track, from a decompressed `beatData` blob. The adjusted grid wins over the default one.
fn parse_beat_data(data: &[u8]) -> Option<(f64, Option<f64>)> {
    let mut cur = Cursor::new(data);
    let sample_rate = cur.f64_be()?;
    let _samples = cur.f64_be()?;
    let _is_set = cur.u8()?;
    let mut anchor = None;
    for _grid in 0..2 {
        let Some(count) = cur.i64_be().filter(|n| (0..=100_000).contains(n)) else {
            break;
        };
        let mut markers = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let (Some(offset), Some(beat), Some(_tail)) =
                (cur.f64_le(), cur.i64_le(), cur.take::<8>())
            else {
                break;
            };
            markers.push((offset, beat));
        }
        if let [(o0, b0), (o1, b1), ..] = markers[..] {
            let beat_len = (o1 - o0) / (b1 - b0) as f64;
            if b1 != b0 && beat_len.is_finite() && beat_len > 0.0 {
                // Slide the grid to the first beat that is not before the start.
                let zero = o0 - b0 as f64 * beat_len;
                anchor = Some(zero.rem_euclid(beat_len));
            }
        }
    }
    (sample_rate.is_finite() && sample_rate > 0.0).then_some((sample_rate, anchor))
}

/// Resolves a library-relative path (`../Music/a.mp3`) against the Engine Library folder,
/// without touching the disk.
fn resolve(library_dir: &Path, relative: &str) -> String {
    let rel = relative.replace('\\', "/");
    let absolute = rel.starts_with('/') || rel.as_bytes().get(1) == Some(&b':');
    if absolute {
        return rel;
    }
    let mut out: PathBuf = library_dir.to_path_buf();
    for part in rel.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            name => out.push(name),
        }
    }
    out.to_string_lossy().to_string()
}

fn blob(row: &rusqlite::Row, idx: usize) -> Vec<u8> {
    match row.get::<_, Value>(idx) {
        Ok(Value::Blob(b)) => b,
        _ => Vec::new(),
    }
}

/// Reads the Engine library in `location`: the `Engine Library` folder, its `Database2`
/// folder, or the `m.db` file itself.
pub fn read_engine_library(location: &Path) -> Result<ImportedLibrary, DjError> {
    let db_path = if location.is_file() {
        location.to_path_buf()
    } else if location.join("Database2").join("m.db").is_file() {
        location.join("Database2").join("m.db")
    } else {
        location.join("m.db")
    };
    let in_database2 = db_path
        .parent()
        .and_then(|p| p.file_name())
        .is_some_and(|n| n.eq_ignore_ascii_case("Database2"));
    if !in_database2 {
        return Err(DjError::Deck(format!(
            "No Engine DJ 2 library at {} (expected Engine Library/Database2/m.db; Engine Prime \
             1.x libraries are not supported)",
            location.display()
        )));
    }
    let library_dir = db_path
        .parent()
        .and_then(Path::parent)
        .unwrap_or(location)
        .to_path_buf();
    let conn = open_read_only(&db_path, "Engine library")?;
    let mut library = ImportedLibrary {
        source: "Engine DJ".to_string(),
        ..ImportedLibrary::default()
    };

    let blobs_in_track = has_column(&conn, "Track", "quickCues");
    let separate = !blobs_in_track && has_column(&conn, "PerformanceData", "quickCues");
    let sql = format!(
        "SELECT t.id, t.path, t.title, t.artist, t.album, t.genre, t.comment, t.year, t.length,
                t.bpm, t.bpmAnalyzed, t.key, t.rating, {} FROM Track t {} ORDER BY t.id",
        if blobs_in_track {
            "t.quickCues, t.beatData, t.trackData"
        } else if separate {
            "p.quickCues, p.beatData, p.trackData"
        } else {
            "NULL, NULL, NULL"
        },
        if separate {
            "LEFT JOIN PerformanceData p ON p.trackId = t.id"
        } else {
            ""
        }
    );
    if separate {
        library.warnings.push(
            "This library uses the Engine DJ 4.1+ layout; cue and grid reading for it is \
             untested."
                .to_string(),
        );
    } else if !blobs_in_track {
        library
            .warnings
            .push("No cue or beatgrid data found in this library.".to_string());
    }

    let mut by_id: HashMap<i64, usize> = HashMap::new();
    let mut skipped_cues = 0usize;
    {
        let mut stmt = conn.prepare(&sql).map_err(err("read tracks"))?;
        let mut rows = stmt.query([]).map_err(err("read tracks"))?;
        while let Some(row) = rows.next().map_err(err("read tracks"))? {
            let relative = text(row, 1);
            if relative.trim().is_empty() {
                continue;
            }
            let analysed = real(row, 10);
            let key = match row.get::<_, Value>(11) {
                Ok(Value::Integer(k)) => engine_key_to_camelot(k),
                _ => String::new(),
            };
            let mut track = ImportedTrack {
                path: resolve(&library_dir, &relative),
                title: text(row, 2),
                artist: text(row, 3),
                album: text(row, 4),
                genre: text(row, 5),
                comment: text(row, 6),
                year: int(row, 7).clamp(0, 9999) as i32,
                duration_sec: real(row, 8).max(0.0),
                bpm: if analysed > 0.0 {
                    analysed
                } else {
                    real(row, 9).max(0.0)
                },
                key,
                // Stored as 0..=100 in steps of 20.
                rating: ((real(row, 12) / 20.0).round() as i32).clamp(0, 5),
                ..ImportedTrack::default()
            };
            let grid = inflate(&blob(row, 14)).and_then(|data| parse_beat_data(&data));
            // `trackData` starts with the sample rate too, for tracks without a grid.
            let sample_rate = grid.map(|(rate, _)| rate).or_else(|| {
                inflate(&blob(row, 15))
                    .and_then(|data| Cursor::new(&data).f64_be())
                    .filter(|rate| rate.is_finite() && *rate > 0.0)
            });
            if let Some(sample_rate) = sample_rate {
                if let Some(anchor) = grid.and_then(|(_, anchor)| anchor) {
                    track.grid_anchor_sec = anchor / sample_rate;
                }
                let cues = inflate(&blob(row, 13))
                    .map(|data| parse_quick_cues(&data))
                    .unwrap_or_default();
                for (slot, offset, label, color) in cues {
                    if slot >= MAX_CUE_SLOTS {
                        skipped_cues += 1;
                        continue;
                    }
                    track.cues.push(ImportedCue {
                        slot,
                        position_sec: offset / sample_rate,
                        label,
                        color: Some(color),
                    });
                }
            }
            by_id.insert(int(row, 0), library.tracks.len());
            library.tracks.push(track);
        }
    }
    if skipped_cues > 0 {
        library.warnings.push(format!(
            "{skipped_cues} hot cue(s) above slot {MAX_CUE_SLOTS} skipped"
        ));
    }

    // Playlist tree: `parentListId` 0 is the root.
    let lists: Vec<(i64, String, i64)> = conn
        .prepare("SELECT id, title, parentListId FROM Playlist ORDER BY id")
        .and_then(|mut stmt| {
            let rows = stmt.query_map([], |r| Ok((int(r, 0), text(r, 1), int(r, 2))))?;
            Ok(rows.flatten().collect())
        })
        .map_err(err("read playlists"))?;
    let parents: HashMap<i64, (String, i64)> = lists
        .iter()
        .map(|(id, title, parent)| (*id, (title.clone(), *parent)))
        .collect();
    let mut entries = conn
        .prepare("SELECT id, trackId, nextEntityId FROM PlaylistEntity WHERE listId = ?1")
        .map_err(err("read playlist entries"))?;
    for (id, title, _) in &lists {
        let mut names = vec![title.replace('/', "-")];
        let mut seen = HashSet::from([*id]);
        let mut up = parents.get(id).map(|(_, parent)| *parent).unwrap_or(0);
        while let Some((name, parent)) = parents.get(&up) {
            if !seen.insert(up) {
                break;
            }
            names.push(name.replace('/', "-"));
            up = *parent;
        }
        names.reverse();

        // Entries are a linked list: the head is the one nothing points to, 0 ends it.
        let rows: Vec<(i64, i64, i64)> = entries
            .query_map([id], |r| Ok((int(r, 0), int(r, 1), int(r, 2))))
            .map_err(err("read playlist entries"))?
            .flatten()
            .collect();
        let by_entry: HashMap<i64, (i64, i64)> =
            rows.iter().map(|(e, t, n)| (*e, (*t, *n))).collect();
        let pointed: HashSet<i64> = rows.iter().map(|(_, _, next)| *next).collect();
        let mut ordered = Vec::with_capacity(rows.len());
        let mut visited = HashSet::new();
        let mut at = rows
            .iter()
            .map(|(e, _, _)| *e)
            .find(|e| !pointed.contains(e));
        while let Some(entry) = at {
            let Some((track_id, next)) = by_entry.get(&entry) else {
                break;
            };
            if !visited.insert(entry) {
                break;
            }
            ordered.push(*track_id);
            at = (*next != 0).then_some(*next);
        }
        // A broken chain must not lose tracks.
        for (entry, track_id, _) in &rows {
            if !visited.contains(entry) {
                ordered.push(*track_id);
            }
        }
        library.playlists.push(ImportedPlaylist {
            path: names.join("/"),
            tracks: ordered
                .into_iter()
                .filter_map(|track_id| by_id.get(&track_id))
                .map(|idx| library.tracks[*idx].path.clone())
                .collect(),
        });
    }
    Ok(library)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::{params, Connection};
    use std::io::Write;

    fn deflate(data: &[u8]) -> Vec<u8> {
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(data).expect("compress");
        out.extend(enc.finish().expect("finish"));
        out
    }

    fn quick_cues(cues: &[(&str, f64, [u8; 4])]) -> Vec<u8> {
        let mut data = (cues.len() as i64).to_be_bytes().to_vec();
        for (label, offset, argb) in cues {
            data.push(label.len() as u8);
            data.extend_from_slice(label.as_bytes());
            data.extend_from_slice(&offset.to_be_bytes());
            data.extend_from_slice(argb);
        }
        data.extend_from_slice(&0f64.to_be_bytes());
        data.push(0);
        data.extend_from_slice(&0f64.to_be_bytes());
        deflate(&data)
    }

    fn beat_data(sample_rate: f64, markers: &[(f64, i64)]) -> Vec<u8> {
        let mut data = sample_rate.to_be_bytes().to_vec();
        data.extend_from_slice(&(sample_rate * 300.0).to_be_bytes());
        data.push(1);
        for _grid in 0..2 {
            data.extend_from_slice(&(markers.len() as i64).to_be_bytes());
            for (offset, beat) in markers {
                data.extend_from_slice(&offset.to_le_bytes());
                data.extend_from_slice(&beat.to_le_bytes());
                data.extend_from_slice(&0i32.to_le_bytes());
                data.extend_from_slice(&0i32.to_le_bytes());
            }
        }
        deflate(&data)
    }

    struct TempLib(PathBuf);

    impl TempLib {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("djcraft-engine-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("Engine Library").join("Database2"))
                .expect("create library");
            Self(dir)
        }

        fn library(&self) -> PathBuf {
            self.0.join("Engine Library")
        }

        fn db(&self) -> Connection {
            Connection::open(self.library().join("Database2").join("m.db")).expect("create m.db")
        }
    }

    impl Drop for TempLib {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const PLAYLIST_TABLES: &str = "
        CREATE TABLE Playlist (id INTEGER PRIMARY KEY, title TEXT, parentListId INTEGER,
            isPersisted BOOLEAN, nextListId INTEGER);
        CREATE TABLE PlaylistEntity (id INTEGER PRIMARY KEY, listId INTEGER, trackId INTEGER,
            databaseUuid TEXT, nextEntityId INTEGER, membershipReference INTEGER);";

    #[test]
    fn keys_follow_the_circle_of_fifths() {
        for (index, want) in [
            (0, "8B"),
            (1, "8A"),
            (2, "9B"),
            (5, "10A"),
            (22, "7B"),
            (23, "7A"),
        ] {
            assert_eq!(engine_key_to_camelot(index), want, "key {index}");
        }
        assert_eq!(engine_key_to_camelot(24), "");
        assert_eq!(engine_key_to_camelot(-1), "");
    }

    #[test]
    fn reads_tracks_cues_grid_and_ordered_playlists() {
        let lib = TempLib::new("v2");
        let conn = lib.db();
        conn.execute_batch(&format!(
            "CREATE TABLE Track (id INTEGER PRIMARY KEY, length INTEGER, bpm INTEGER,
                year INTEGER, path TEXT, filename TEXT, bpmAnalyzed REAL, title TEXT, artist TEXT,
                album TEXT, genre TEXT, comment TEXT, key INTEGER, rating INTEGER,
                trackData BLOB, beatData BLOB, quickCues BLOB, loops BLOB);
             {PLAYLIST_TABLES}
             INSERT INTO Playlist VALUES (1, 'Gigs', 0, 1, 0), (2, 'Friday', 1, 1, 0);
             -- stored out of order: 12 is the head, then 10, then 11
             INSERT INTO PlaylistEntity VALUES (10, 2, 2, 'u', 11, 0), (11, 2, 1, 'u', 0, 0),
                (12, 2, 3, 'u', 10, 0);"
        ))
        .expect("schema");
        // 120 BPM at 44.1 kHz: a beat is 22050 samples. Markers at beats -4 and 508 put a beat
        // 2205 samples (0.05 s) after the start.
        let beat = 22050.0;
        let grid = beat_data(
            44100.0,
            &[(2205.0 - 4.0 * beat, -4), (2205.0 + 508.0 * beat, 508)],
        );
        let cues = quick_cues(&[
            ("Intro", 441000.0, [255, 255, 0, 0]),
            ("", -1.0, [0, 0, 0, 0]),
            ("Drop", 882000.0, [255, 0, 0, 255]),
        ]);
        conn.execute(
            "INSERT INTO Track VALUES (1, 300, 120, 2019, '../Music/House/one.mp3', 'one.mp3',
                120.01, 'One', 'Ana', 'Roads', 'House', 'warm', 1, 80, NULL, ?1, ?2, NULL)",
            params![grid, cues],
        )
        .expect("track 1");
        conn.execute_batch(
            "INSERT INTO Track VALUES (2, 200, 128, NULL, '../Music/two.flac', 'two.flac', NULL,
                'Two', 'Ben', '', '', '', NULL, 0, NULL, NULL, NULL, NULL);
             INSERT INTO Track VALUES (3, 100, 0, 0, 'Music/three.wav', 'three.wav', 0,
                'Three', '', '', '', '', 22, 100, NULL, x'00', x'0000000500', NULL);",
        )
        .expect("tracks");
        drop(conn);

        let read = read_engine_library(&lib.library()).expect("read");
        assert_eq!(read.source, "Engine DJ");
        assert_eq!(read.tracks.len(), 3);
        let one = &read.tracks[0];
        assert_eq!(
            PathBuf::from(&one.path),
            lib.0.join("Music").join("House").join("one.mp3"),
            "relative to the Engine Library folder"
        );
        assert_eq!((one.title.as_str(), one.artist.as_str()), ("One", "Ana"));
        assert_eq!(one.bpm, 120.01, "analysed tempo wins over the rounded one");
        assert_eq!(one.key, "8A");
        assert_eq!((one.rating, one.year), (4, 2019));
        assert!(
            (one.grid_anchor_sec - 0.05).abs() < 1e-9,
            "{}",
            one.grid_anchor_sec
        );
        assert_eq!(one.cues.len(), 2, "the unset cue is skipped");
        assert_eq!((one.cues[0].slot, one.cues[0].position_sec), (0, 10.0));
        assert_eq!(one.cues[0].color, Some([255, 0, 0]));
        assert_eq!((one.cues[1].slot, one.cues[1].position_sec), (2, 20.0));
        assert_eq!(one.cues[1].label, "Drop");

        let two = &read.tracks[1];
        assert_eq!(two.bpm, 128.0);
        assert_eq!(two.key, "", "no key is not C major");
        let three = &read.tracks[2];
        assert_eq!((three.key.as_str(), three.rating), ("7B", 5));
        assert!(three.cues.is_empty(), "broken blobs are ignored");
        assert!(PathBuf::from(&three.path).ends_with("Engine Library/Music/three.wav"));

        assert_eq!(read.playlists.len(), 2);
        assert_eq!(read.playlists[0].path, "Gigs");
        assert_eq!(read.playlists[1].path, "Gigs/Friday");
        let names: Vec<&str> = read.playlists[1]
            .tracks
            .iter()
            .map(|p| p.rsplit(['/', '\\']).next().unwrap_or(""))
            .collect();
        assert_eq!(
            names,
            vec!["three.wav", "two.flac", "one.mp3"],
            "linked-list order"
        );

        // The other two accepted locations give the same library.
        let by_folder = read_engine_library(&lib.library().join("Database2")).expect("folder");
        let by_file =
            read_engine_library(&lib.library().join("Database2").join("m.db")).expect("file");
        assert_eq!(by_folder.tracks.len(), 3);
        assert_eq!(by_file.tracks[0].path, one.path);
    }

    #[test]
    fn reads_cues_from_the_separate_table_of_newer_libraries() {
        let lib = TempLib::new("v3");
        let conn = lib.db();
        conn.execute_batch(&format!(
            "CREATE TABLE Track (id INTEGER PRIMARY KEY, length INTEGER, bpm INTEGER,
                year INTEGER, path TEXT, bpmAnalyzed REAL, title TEXT, artist TEXT, album TEXT,
                genre TEXT, comment TEXT, key INTEGER, rating INTEGER);
             CREATE TABLE PerformanceData (trackId INTEGER PRIMARY KEY, trackData BLOB,
                beatData BLOB, quickCues BLOB, loops BLOB);
             {PLAYLIST_TABLES}
             INSERT INTO Track VALUES (1, 300, 120, 2020, '../a.mp3', 120.0, 'A', '', '', '', '',
                0, 0);"
        ))
        .expect("schema");
        conn.execute(
            "INSERT INTO PerformanceData VALUES (1, NULL, ?1, ?2, NULL)",
            params![
                beat_data(48000.0, &[]),
                quick_cues(&[("", 96000.0, [255, 1, 2, 3])])
            ],
        )
        .expect("performance data");
        drop(conn);

        let read = read_engine_library(&lib.library()).expect("read");
        assert_eq!(read.tracks[0].cues.len(), 1);
        assert_eq!(read.tracks[0].cues[0].position_sec, 2.0);
        assert_eq!(read.tracks[0].key, "8B");
        assert!(read.warnings.iter().any(|w| w.contains("untested")));
    }

    #[test]
    fn an_engine_prime_1_library_is_refused_with_a_reason() {
        let lib = TempLib::new("v1");
        std::fs::write(lib.library().join("m.db"), "").expect("old m.db");
        std::fs::remove_dir_all(lib.library().join("Database2")).expect("remove Database2");
        let error = read_engine_library(&lib.library()).expect_err("must refuse");
        assert!(error.to_string().contains("1.x"));
    }
}
