#![forbid(unsafe_code)]
//! Reads a Serato `database V2` file: every track Serato knows, with tags, tempo and key.
//!
//! The file is a list of tag-length-value records. Each `otrk` record is one track and holds
//! fields whose four-letter name starts with the field type: `t` and `p` are UTF-16BE text,
//! `u` a 32-bit number, `b` a flag. Paths are stored without a drive; the drive is the one the
//! `_Serato_` folder is on.
//!
//! Hot cues are not in this file. Serato writes them into the audio files' tags, which
//! [`crate::CrateStore::import_id3_into_track`] reads.
//!
//! Not tested against a real Serato library yet (fixtures only).

use std::path::Path;

use super::{normalize_key, ImportedLibrary, ImportedTrack};
use crate::DjError;

fn utf16be(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_be_bytes(*pair))
        .collect();
    String::from_utf16_lossy(&units)
        .trim_end_matches('\0')
        .to_string()
}

/// Splits `bytes` into `(tag, body)` records; a truncated tail ends the list.
fn records(bytes: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut pos = 0usize;
    std::iter::from_fn(move || {
        let head = bytes.get(pos..pos + 8)?;
        let len = u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let body = bytes.get(pos + 8..pos + 8 + len)?;
        pos += 8 + len;
        Some((&head[..4], body))
    })
}

/// `3:45`, `03:45.20` or `1:02:03` in seconds.
fn parse_length(text: &str) -> f64 {
    let mut total = 0.0;
    for part in text.trim().split(':') {
        let Ok(value) = part.trim().parse::<f64>() else {
            return 0.0;
        };
        total = total * 60.0 + value;
    }
    total
}

/// Drive or volume prefix for the relative paths in a database at `db_path`.
pub fn serato_volume_root(db_path: &Path) -> String {
    let text = db_path.to_string_lossy().replace('\\', "/");
    let bytes = text.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        return format!("{}:/", &text[..1]);
    }
    if let Some(rest) = text.strip_prefix("/Volumes/") {
        if let Some((volume, _)) = rest.split_once('/') {
            return format!("/Volumes/{volume}/");
        }
    }
    "/".to_string()
}

/// Parses the bytes of a `database V2` file. `volume_root` is put in front of relative paths.
pub fn parse_serato_database(bytes: &[u8], volume_root: &str) -> Result<ImportedLibrary, DjError> {
    let mut library = ImportedLibrary {
        source: "Serato".to_string(),
        ..ImportedLibrary::default()
    };
    let mut saw_record = false;
    let mut missing = 0usize;
    for (tag, body) in records(bytes) {
        saw_record = true;
        if tag != b"otrk" {
            continue;
        }
        let mut track = ImportedTrack::default();
        let mut flagged_missing = false;
        for (field, value) in records(body) {
            match field {
                b"pfil" => {
                    let rel = utf16be(value).replace('\\', "/");
                    let absolute = rel.starts_with('/') || rel.as_bytes().get(1) == Some(&b':');
                    track.path = if absolute {
                        rel
                    } else {
                        format!("{volume_root}{rel}")
                    };
                }
                b"tsng" => track.title = utf16be(value),
                b"tart" => track.artist = utf16be(value),
                b"talb" => track.album = utf16be(value),
                b"tgen" => track.genre = utf16be(value),
                b"tcom" => track.comment = utf16be(value),
                b"tkey" => track.key = normalize_key(&utf16be(value)),
                b"tlen" => track.duration_sec = parse_length(&utf16be(value)),
                b"tbpm" => {
                    track.bpm = utf16be(value)
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|b| b.is_finite() && *b > 0.0)
                        .unwrap_or(0.0);
                }
                b"ttyr" => {
                    track.year = utf16be(value)
                        .trim()
                        .get(..4)
                        .and_then(|y| y.parse().ok())
                        .unwrap_or(0);
                }
                b"bmis" => flagged_missing = value.first().is_some_and(|b| *b != 0),
                _ => {}
            }
        }
        if track.path.trim().is_empty() {
            continue;
        }
        if flagged_missing {
            missing += 1;
        }
        library.tracks.push(track);
    }
    if !saw_record {
        return Err(DjError::Deck(
            "Not a Serato database (no records found)".to_string(),
        ));
    }
    if missing > 0 {
        library.warnings.push(format!(
            "{missing} track(s) are marked missing in Serato; they are imported anyway"
        ));
    }
    library.warnings.push(
        "Serato hot cues are read from the audio files' tags, not from the database.".to_string(),
    );
    Ok(library)
}

/// Reads the `database V2` file at `path`.
pub fn read_serato_database(path: &Path) -> Result<ImportedLibrary, DjError> {
    let bytes = std::fs::read(path)
        .map_err(|e| DjError::Deck(format!("Cannot read {}: {e}", path.display())))?;
    parse_serato_database(&bytes, &serato_volume_root(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = tag.to_vec();
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(body);
        out
    }

    fn text(tag: &[u8; 4], value: &str) -> Vec<u8> {
        let bytes: Vec<u8> = value.encode_utf16().flat_map(u16::to_be_bytes).collect();
        record(tag, &bytes)
    }

    fn track(fields: &[Vec<u8>]) -> Vec<u8> {
        record(b"otrk", &fields.concat())
    }

    fn sample() -> Vec<u8> {
        [
            text(b"vrsn", "2.0/Serato Scratch LIVE Database"),
            track(&[
                text(b"ttyp", "mp3"),
                text(b"pfil", "Music/House/Ana - Night Drive.mp3"),
                text(b"tsng", "Night Drive"),
                text(b"tart", "Ana"),
                text(b"talb", "Roads"),
                text(b"tgen", "House"),
                text(b"tlen", "05:00.50"),
                text(b"tbpm", "124.00"),
                text(b"tkey", "Am"),
                text(b"tcom", "warm"),
                text(b"ttyr", "2019"),
                record(b"uadd", &1_700_000_000u32.to_be_bytes()),
                record(b"bmis", &[0]),
            ]),
            track(&[
                text(b"pfil", "Music/Missing \u{e9}t\u{e9}.flac"),
                text(b"tsng", "\u{c9}t\u{e9}"),
                text(b"tbpm", ""),
                record(b"bmis", &[1]),
            ]),
            track(&[text(b"tsng", "No Path")]),
        ]
        .concat()
    }

    #[test]
    fn reads_tracks_with_tags_tempo_and_key() {
        let lib = parse_serato_database(&sample(), "D:/").expect("parse");
        assert_eq!(lib.source, "Serato");
        assert_eq!(lib.tracks.len(), 2, "a record without a path is skipped");
        let t = &lib.tracks[0];
        assert_eq!(t.path, "D:/Music/House/Ana - Night Drive.mp3");
        assert_eq!(
            (t.title.as_str(), t.artist.as_str()),
            ("Night Drive", "Ana")
        );
        assert_eq!((t.album.as_str(), t.genre.as_str()), ("Roads", "House"));
        assert_eq!(t.duration_sec, 300.5);
        assert_eq!(t.bpm, 124.0);
        assert_eq!(t.key, "8A");
        assert_eq!((t.comment.as_str(), t.year), ("warm", 2019));
        assert_eq!(lib.tracks[1].title, "\u{c9}t\u{e9}");
        assert_eq!(lib.tracks[1].bpm, 0.0);
        assert!(lib
            .warnings
            .iter()
            .any(|w| w.contains("1 track(s) are marked missing")));
    }

    #[test]
    fn a_truncated_file_gives_the_tracks_read_so_far() {
        let mut bytes = sample();
        bytes.truncate(bytes.len() - 5);
        let lib = parse_serato_database(&bytes, "D:/").expect("parse");
        assert_eq!(lib.tracks.len(), 2);
        assert!(parse_serato_database(b"junk", "D:/").is_err());
        assert!(parse_serato_database(&[], "D:/").is_err());
    }

    #[test]
    fn paths_are_rooted_on_the_volume_of_the_serato_folder() {
        assert_eq!(
            serato_volume_root(Path::new("C:\\Users\\dj\\Music\\_Serato_\\database V2")),
            "C:/"
        );
        assert_eq!(
            serato_volume_root(Path::new("/Volumes/GIGS/_Serato_/database V2")),
            "/Volumes/GIGS/"
        );
        assert_eq!(
            serato_volume_root(Path::new("/Users/dj/Music/_Serato_/database V2")),
            "/"
        );
        assert_eq!(parse_length("3:45"), 225.0);
        assert_eq!(parse_length("1:02:03"), 3723.0);
        assert_eq!(parse_length("n/a"), 0.0);
    }
}
