#![forbid(unsafe_code)]
//! Figures about the library and the sets played, for the home dashboard.
//!
//! Everything is counted from the database. The built-in demo tracks (`demo://`) are left out,
//! so an empty library reads as empty.

use chrono::{Duration, Utc};
use rusqlite::params;
use serde::Serialize;

use crate::crates_db::CrateStore;
use crate::DjError;

/// Lowest tempo column of [`LibraryStats::tempo`]; slower tracks are counted in it.
pub const TEMPO_FIRST_BPM: u32 = 60;
/// Width of a tempo column in BPM.
pub const TEMPO_STEP_BPM: u32 = 10;
/// Number of tempo columns; the last one also counts everything faster.
pub const TEMPO_COLUMNS: usize = 14;
/// Rows in each of the short lists.
const LIST_ROWS: usize = 6;

const REAL_TRACKS: &str = "path NOT LIKE 'demo://%'";

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct StatsTrack {
    pub title: String,
    pub artist: String,
    pub bpm: f64,
    pub musical_key: String,
    /// Plays in DJCraft sets; 0 in lists that are not about plays.
    pub plays: u64,
}

/// The set that was played last.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LastSet {
    pub session_id: String,
    /// RFC 3339, UTC.
    pub started_utc: String,
    pub ended_utc: String,
    pub tracks: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LibraryStats {
    pub tracks: u64,
    pub crates: u64,
    pub total_seconds: f64,
    /// Tracks whose playing time is known.
    pub with_length: u64,
    pub with_tempo: u64,
    pub with_key: u64,
    /// Tracks with at least one hot cue.
    pub with_cues: u64,
    pub rated: u64,
    pub added_last_30_days: u64,
    /// Tracks per tempo column, [`TEMPO_COLUMNS`] entries starting at [`TEMPO_FIRST_BPM`].
    pub tempo: Vec<u64>,
    /// Tracks per Camelot key: index 0..12 is 1A..12A, 12..24 is 1B..12B.
    pub keys: Vec<u64>,
    /// Tracks whose key is set but is not a Camelot code.
    pub other_keys: u64,
    /// Most common genres with their track counts.
    pub genres: Vec<(String, u64)>,
    pub recently_added: Vec<StatsTrack>,
    /// Most played in DJCraft sets.
    pub most_played: Vec<StatsTrack>,
    /// Sets with at least one track played.
    pub sets: u64,
    /// Tracks played over all sets.
    pub plays: u64,
    pub last_set: Option<LastSet>,
}

impl LibraryStats {
    /// Share of tracks, 0..=1; 0 for an empty library.
    pub fn share(&self, part: u64) -> f64 {
        if self.tracks == 0 {
            0.0
        } else {
            part as f64 / self.tracks as f64
        }
    }
}

/// Index into [`LibraryStats::keys`] for a Camelot code such as `8A` or `12b`.
pub fn camelot_index(key: &str) -> Option<usize> {
    let key = key.trim();
    let letter = key.chars().last()?;
    let number = &key[..key.len() - letter.len_utf8()];
    let number: usize = number.parse().ok().filter(|n| (1..=12).contains(n))?;
    match letter {
        'A' | 'a' => Some(number - 1),
        'B' | 'b' => Some(number + 11),
        _ => None,
    }
}

fn failed(error: rusqlite::Error) -> DjError {
    DjError::Deck(format!("Library statistics failed: {error}"))
}

impl CrateStore {
    fn stat_count(&self, sql: &str) -> Result<u64, DjError> {
        self.conn
            .query_row(sql, [], |row| row.get::<_, i64>(0))
            .map(|n| n.max(0) as u64)
            .map_err(failed)
    }

    fn stat_tracks(&self, sql: &str) -> Result<Vec<StatsTrack>, DjError> {
        let mut statement = self.conn.prepare(sql).map_err(failed)?;
        let rows = statement
            .query_map(params![LIST_ROWS as i64], |row| {
                Ok(StatsTrack {
                    title: row.get(0)?,
                    artist: row.get(1)?,
                    bpm: row.get(2)?,
                    musical_key: row.get(3)?,
                    plays: row.get::<_, i64>(4)?.max(0) as u64,
                })
            })
            .map_err(failed)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(failed)
    }

    /// Counts the library and the set history.
    pub fn library_stats(&self) -> Result<LibraryStats, DjError> {
        let mut stats = LibraryStats {
            tempo: vec![0; TEMPO_COLUMNS],
            keys: vec![0; 24],
            ..LibraryStats::default()
        };
        let count = |condition: &str| {
            self.stat_count(&format!(
                "SELECT COUNT(*) FROM tracks WHERE {REAL_TRACKS} AND {condition}"
            ))
        };
        stats.tracks = count("1")?;
        stats.with_length = count("duration_seconds > 0")?;
        stats.with_tempo = count("bpm > 0")?;
        stats.with_key = count("musical_key <> ''")?;
        stats.rated = count("rating > 0")?;
        let month_ago = (Utc::now() - Duration::days(30)).to_rfc3339();
        stats.added_last_30_days = self
            .conn
            .query_row(
                &format!("SELECT COUNT(*) FROM tracks WHERE {REAL_TRACKS} AND added_at >= ?1"),
                params![month_ago],
                |row| row.get::<_, i64>(0),
            )
            .map(|n| n.max(0) as u64)
            .map_err(failed)?;
        stats.total_seconds = self
            .conn
            .query_row(
                &format!(
                    "SELECT COALESCE(SUM(duration_seconds), 0.0) FROM tracks WHERE {REAL_TRACKS}"
                ),
                [],
                |row| row.get(0),
            )
            .map_err(failed)?;
        stats.with_cues = self.stat_count(
            "SELECT COUNT(DISTINCT track_path) FROM track_cues
             WHERE track_path NOT LIKE 'demo://%'",
        )?;
        // Crates that hold at least one real track, or none at all (made by the user).
        stats.crates = self.stat_count(
            "SELECT COUNT(*) FROM crates c WHERE NOT EXISTS (
                 SELECT 1 FROM crate_tracks ct JOIN tracks t ON t.id = ct.track_id
                 WHERE ct.crate_id = c.id AND t.path LIKE 'demo://%')",
        )?;

        {
            let mut statement = self
                .conn
                .prepare(&format!(
                    "SELECT CAST(bpm / {TEMPO_STEP_BPM} AS INTEGER), COUNT(*) FROM tracks
                     WHERE {REAL_TRACKS} AND bpm > 0 GROUP BY 1"
                ))
                .map_err(failed)?;
            let rows = statement
                .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
                .map_err(failed)?;
            let first = i64::from(TEMPO_FIRST_BPM / TEMPO_STEP_BPM);
            for row in rows {
                let (step, tracks) = row.map_err(failed)?;
                let column = (step - first).clamp(0, TEMPO_COLUMNS as i64 - 1) as usize;
                stats.tempo[column] += tracks.max(0) as u64;
            }
        }
        {
            let mut statement = self
                .conn
                .prepare(&format!(
                    "SELECT musical_key, COUNT(*) FROM tracks
                     WHERE {REAL_TRACKS} AND musical_key <> '' GROUP BY 1"
                ))
                .map_err(failed)?;
            let rows = statement
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                })
                .map_err(failed)?;
            for row in rows {
                let (key, tracks) = row.map_err(failed)?;
                let tracks = tracks.max(0) as u64;
                match camelot_index(&key) {
                    Some(index) => stats.keys[index] += tracks,
                    None => stats.other_keys += tracks,
                }
            }
        }
        {
            let mut statement = self
                .conn
                .prepare(&format!(
                    "SELECT genre, COUNT(*) FROM tracks WHERE {REAL_TRACKS} AND TRIM(genre) <> ''
                     GROUP BY genre COLLATE NOCASE ORDER BY 2 DESC, 1 LIMIT ?1"
                ))
                .map_err(failed)?;
            let rows = statement
                .query_map(params![LIST_ROWS as i64], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                })
                .map_err(failed)?;
            for row in rows {
                let (genre, tracks) = row.map_err(failed)?;
                stats.genres.push((genre, tracks.max(0) as u64));
            }
        }
        stats.recently_added = self.stat_tracks(&format!(
            "SELECT title, artist, bpm, musical_key, 0 FROM tracks WHERE {REAL_TRACKS}
             ORDER BY added_at DESC, id DESC LIMIT ?1"
        ))?;

        let played = "track_path NOT LIKE 'demo://%'";
        stats.plays =
            self.stat_count(&format!("SELECT COUNT(*) FROM set_history WHERE {played}"))?;
        stats.sets = self.stat_count(&format!(
            "SELECT COUNT(DISTINCT session_id) FROM set_history WHERE {played}"
        ))?;
        stats.most_played = self.stat_tracks(&format!(
            "SELECT title, artist, MAX(bpm), MAX(musical_key), COUNT(*) FROM set_history
             WHERE {played} GROUP BY track_path ORDER BY 5 DESC, MAX(id) DESC LIMIT ?1"
        ))?;
        stats.last_set = self
            .conn
            .query_row(
                &format!(
                    "SELECT session_id, MIN(played_at_utc), MAX(played_at_utc), COUNT(*)
                     FROM set_history WHERE {played}
                     GROUP BY session_id ORDER BY MAX(id) DESC LIMIT 1"
                ),
                [],
                |row| {
                    Ok(LastSet {
                        session_id: row.get(0)?,
                        started_utc: row.get(1)?,
                        ended_utc: row.get(2)?,
                        tracks: row.get::<_, i64>(3)?.max(0) as u64,
                    })
                },
            )
            .map(Some)
            .or_else(|error| match error {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                other => Err(failed(other)),
            })?;
        Ok(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(store: &CrateStore, path: &str, genre: &str, bpm: f64, key: &str, seconds: f64) {
        store
            .conn
            .execute(
                "INSERT INTO tracks (path, title, artist, genre, bpm, musical_key,
                                     duration_seconds, rating, added_at)
                 VALUES (?1, ?1, 'Artist', ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    path,
                    genre,
                    bpm,
                    key,
                    seconds,
                    i64::from(bpm > 125.0),
                    Utc::now().to_rfc3339()
                ],
            )
            .expect("insert");
    }

    #[test]
    fn an_empty_library_counts_nothing_even_with_demo_tracks() {
        let store = CrateStore::open_in_memory().expect("store");
        store.seed_demo_if_empty().expect("demo");
        store
            .log_set_play("s0", "A", "demo://one", "Demo", "", 120.0, "8A", 0.0)
            .expect("play");
        let stats = store.library_stats().expect("stats");
        assert_eq!(
            (
                stats.tracks,
                stats.crates,
                stats.with_cues,
                stats.sets,
                stats.plays
            ),
            (0, 0, 0, 0, 0)
        );
        assert_eq!(stats.total_seconds, 0.0);
        assert!(stats.recently_added.is_empty() && stats.most_played.is_empty());
        assert_eq!(stats.last_set, None);
        assert_eq!(stats.share(0), 0.0);
        assert_eq!(stats.tempo.len(), TEMPO_COLUMNS);
        assert_eq!(stats.keys.len(), 24);
    }

    #[test]
    fn tracks_keys_tempo_genres_and_sets_are_counted() {
        let store = CrateStore::open_in_memory().expect("store");
        store.seed_demo_if_empty().expect("demo");
        add(&store, "a.mp3", "House", 124.0, "8A", 300.0);
        add(&store, "b.mp3", "house", 128.5, "8a", 200.0);
        add(&store, "c.mp3", "Techno", 140.0, "12B", 100.0);
        add(&store, "d.mp3", "", 0.0, "", 60.0);
        add(&store, "e.mp3", "Techno", 45.0, "Cm", 0.0);
        add(&store, "f.mp3", "House", 260.0, "1B", 0.0);
        store
            .conn
            .execute(
                "UPDATE tracks SET added_at = '2020-01-01T00:00:00+00:00' WHERE path = 'a.mp3'",
                [],
            )
            .expect("old");
        store.set_track_hot_cue("a.mp3", 0, Some(1.0)).expect("cue");
        store.set_track_hot_cue("a.mp3", 1, Some(2.0)).expect("cue");
        store.set_track_hot_cue("c.mp3", 0, Some(1.0)).expect("cue");
        let own = store.ensure_crate_path("Gigs/Friday").expect("crate");
        let _ = own;
        for (session, path) in [("s1", "a.mp3"), ("s1", "b.mp3"), ("s2", "a.mp3")] {
            store
                .log_set_play(session, "A", path, path, "Artist", 124.0, "8A", 0.0)
                .expect("play");
        }

        let stats = store.library_stats().expect("stats");
        assert_eq!(stats.tracks, 6);
        assert_eq!(stats.total_seconds, 660.0);
        assert_eq!(stats.with_length, 4);
        assert_eq!(
            (stats.with_tempo, stats.with_key, stats.with_cues),
            (5, 5, 2)
        );
        assert_eq!(stats.rated, 3);
        assert_eq!(stats.added_last_30_days, 5);
        assert_eq!(stats.crates, 2, "Gigs and Gigs/Friday, not the demo crates");
        // 45 BPM falls into the first column, 260 into the last.
        assert_eq!(stats.tempo[0], 1);
        assert_eq!(stats.tempo[6], 2, "120 to 129");
        assert_eq!(stats.tempo[8], 1, "140 to 149");
        assert_eq!(stats.tempo[TEMPO_COLUMNS - 1], 1);
        assert_eq!(stats.tempo.iter().sum::<u64>(), stats.with_tempo);
        assert_eq!(stats.keys[7], 2, "8A in either case");
        assert_eq!(stats.keys[23], 1, "12B");
        assert_eq!(stats.keys[12], 1, "1B");
        assert_eq!(stats.other_keys, 1, "Cm is no Camelot code");
        assert_eq!(stats.genres[0].1, 3, "House in either case");
        assert_eq!(stats.genres[1], ("Techno".to_string(), 2));
        assert_eq!(stats.recently_added.len(), 6);
        assert_eq!(
            stats.recently_added[5].title, "a.mp3",
            "the oldest comes last"
        );
        assert_eq!((stats.sets, stats.plays), (2, 3));
        assert_eq!(stats.most_played[0].title, "a.mp3");
        assert_eq!(stats.most_played[0].plays, 2);
        let last = stats.last_set.clone().expect("last set");
        assert_eq!((last.session_id.as_str(), last.tracks), ("s2", 1));
        assert!((stats.share(stats.with_cues) - 2.0 / 6.0).abs() < 1e-9);
    }

    #[test]
    fn camelot_codes_map_to_their_column() {
        assert_eq!(camelot_index("1A"), Some(0));
        assert_eq!(camelot_index(" 12a "), Some(11));
        assert_eq!(camelot_index("1B"), Some(12));
        assert_eq!(camelot_index("12B"), Some(23));
        for bad in ["", "A", "0A", "13B", "8C", "Am", "8", "8\u{e9}"] {
            assert_eq!(camelot_index(bad), None, "{bad}");
        }
    }
}
