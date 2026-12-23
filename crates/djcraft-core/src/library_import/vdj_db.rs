#![forbid(unsafe_code)]
//! Reads a VirtualDJ `database.xml`: tracks with tags, tempo, key, grid anchor and hot cues.
//!
//! VirtualDJ keeps one database per drive (`<drive>:\VirtualDJ\database.xml`) next to the one
//! in its home folder. Playlists are separate files and stay with the `.vdjfolder` / M3U
//! import. Loops, automix and remix points are counted and skipped.

use std::path::Path;

use super::{normalize_key, ImportedCue, ImportedLibrary, ImportedTrack, MAX_CUE_SLOTS};
use crate::DjError;

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let Some(end) = tail.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let entity = &tail[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "lt" => Some('<'),
            "gt" => Some('>'),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Value of attribute `name` in the inside of a tag. The name must start at a word boundary,
/// so `Bpm` does not match `AltBpm`.
fn attr(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let mut from = 0usize;
    while let Some(found) = tag[from..].find(&needle) {
        let start = from + found;
        let boundary = start == 0 || tag.as_bytes()[start - 1].is_ascii_whitespace();
        let value_start = start + needle.len();
        if boundary {
            let end = tag[value_start..].find('"')?;
            return Some(unescape(&tag[value_start..value_start + end]));
        }
        from = value_start;
    }
    None
}

fn attr_f64(tag: &str, name: &str) -> f64 {
    attr(tag, name)
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
}

/// Inside of the first `<name ...>` tag in `block` (attributes only).
fn child<'a>(block: &'a str, name: &str) -> Option<&'a str> {
    children(block, name).next()
}

fn children<'a>(block: &'a str, name: &str) -> impl Iterator<Item = &'a str> + 'a {
    let open = format!("<{name}");
    let mut rest = block;
    std::iter::from_fn(move || loop {
        let start = rest.find(&open)?;
        let after = &rest[start + open.len()..];
        let end = after.find('>')?;
        rest = &after[end + 1..];
        // `<Poi ` and `<Poi/>` match; `<Pointer` does not.
        if after.starts_with(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>') {
            return Some(after[..end].trim_end_matches('/'));
        }
    })
}

/// VirtualDJ stores colours as a decimal ARGB number.
fn color(tag: &str) -> Option<[u8; 3]> {
    let value = attr(tag, "Color")?.trim().parse::<i64>().ok()?;
    Some([(value >> 16) as u8, (value >> 8) as u8, value as u8])
}

/// Parses the text of a `database.xml`.
pub fn parse_vdj_database(xml: &str) -> ImportedLibrary {
    let mut library = ImportedLibrary {
        source: "VirtualDJ".to_string(),
        ..ImportedLibrary::default()
    };
    let mut skipped_points = 0usize;
    let mut skipped_cues = 0usize;
    let mut online = 0usize;

    let mut rest = xml;
    while let Some(start) = rest.find("<Song") {
        let after = &rest[start + 5..];
        let Some(tag_end) = after.find('>') else {
            break;
        };
        let head = &after[..tag_end];
        let self_closed = head.ends_with('/');
        let (body, next) = if self_closed {
            ("", &after[tag_end + 1..])
        } else {
            match after[tag_end + 1..].find("</Song>") {
                Some(close) => (
                    &after[tag_end + 1..tag_end + 1 + close],
                    &after[tag_end + 1 + close + 7..],
                ),
                None => (&after[tag_end + 1..], ""),
            }
        };
        rest = next;
        if !head.starts_with(|c: char| c.is_ascii_whitespace()) {
            continue;
        }

        let Some(path) = attr(head, "FilePath").filter(|p| !p.trim().is_empty()) else {
            continue;
        };
        // Streaming-service entries have no file: `netsearch://...`, `td123456`, ...
        let is_file = path.starts_with('/')
            || path.starts_with("\\\\")
            || path.as_bytes().get(1) == Some(&b':');
        if !is_file {
            online += 1;
            continue;
        }

        let mut track = ImportedTrack {
            path,
            ..ImportedTrack::default()
        };
        if let Some(tags) = child(body, "Tags") {
            track.artist = attr(tags, "Author").unwrap_or_default();
            track.title = attr(tags, "Title").unwrap_or_default();
            track.album = attr(tags, "Album").unwrap_or_default();
            track.genre = attr(tags, "Genre").unwrap_or_default();
            track.year = attr_f64(tags, "Year") as i32;
            track.rating = (attr_f64(tags, "Stars") as i32).clamp(0, 5);
        }
        if let Some(infos) = child(body, "Infos") {
            track.duration_sec = attr_f64(infos, "SongLength").max(0.0);
            track.play_count = attr_f64(infos, "PlayCount").max(0.0) as i64;
        }
        if let Some(open) = body.find("<Comment>") {
            if let Some(close) = body[open..].find("</Comment>") {
                track.comment = unescape(body[open + 9..open + close].trim());
            }
        }
        if let Some(scan) = child(body, "Scan") {
            // Tempo is stored as the length of one beat in seconds.
            let beat_sec = attr_f64(scan, "Bpm");
            if beat_sec > 0.0 {
                track.bpm = 60.0 / beat_sec;
                track.grid_anchor_sec = attr_f64(scan, "Phase").max(0.0);
            }
            track.key = normalize_key(&attr(scan, "Key").unwrap_or_default());
        }
        for poi in children(body, "Poi") {
            let kind = attr(poi, "Type").unwrap_or_else(|| "cue".to_string());
            if kind != "cue" {
                skipped_points += 1;
                continue;
            }
            // `Num` is 1-based; a cue without it takes the next free slot.
            let slot = match attr(poi, "Num").and_then(|n| n.trim().parse::<usize>().ok()) {
                Some(n) if n >= 1 => n - 1,
                Some(_) => {
                    skipped_cues += 1;
                    continue;
                }
                None => (0..MAX_CUE_SLOTS)
                    .find(|s| track.cues.iter().all(|c| c.slot != *s))
                    .unwrap_or(MAX_CUE_SLOTS),
            };
            if slot >= MAX_CUE_SLOTS || track.cues.iter().any(|c| c.slot == slot) {
                skipped_cues += 1;
                continue;
            }
            track.cues.push(ImportedCue {
                slot,
                position_sec: attr_f64(poi, "Pos").max(0.0),
                label: attr(poi, "Name").unwrap_or_default(),
                color: color(poi),
            });
        }
        library.tracks.push(track);
    }

    if online > 0 {
        library
            .warnings
            .push(format!("{online} streaming-service entry(ies) skipped"));
    }
    if skipped_cues > 0 {
        library.warnings.push(format!(
            "{skipped_cues} cue(s) skipped (slot above {MAX_CUE_SLOTS} or used twice)"
        ));
    }
    if skipped_points > 0 {
        library.warnings.push(format!(
            "{skipped_points} loop, automix, beatgrid or remix point(s) not imported"
        ));
    }
    library
}

/// Reads the `database.xml` at `path`.
pub fn read_vdj_database(path: &Path) -> Result<ImportedLibrary, DjError> {
    let bytes = std::fs::read(path)
        .map_err(|e| DjError::Deck(format!("Cannot read {}: {e}", path.display())))?;
    let xml = String::from_utf8_lossy(&bytes);
    if !xml.contains("<VirtualDJ_Database") {
        return Err(DjError::Deck(format!(
            "{} is not a VirtualDJ database",
            path.display()
        )));
    }
    Ok(parse_vdj_database(&xml))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<VirtualDJ_Database Version="2024">
 <Song FilePath="E:\Music\Rock &amp; Roll\AC_DC - T.N.T..mp3" FileSize="123" Flag="16">
  <Tags Author="AC/DC" Title="T.N.T." Genre="Rock" Album="T.N.T." Year="1975" Stars="4" Flag="1" />
  <Infos SongLength="214.5" LastModified="1" PlayCount="3" Bitrate="320" />
  <Comment>loud &lt;very&gt;</Comment>
  <Scan Version="801" Bpm="0.5" Phase="0.25" AltBpm="0.887619" Volume="0.9" Key="Am" Flag="0" />
  <Poi Pos="0.25" Type="beatgrid" />
  <Poi Pos="10.5" Type="automix" Point="realStart" />
  <Poi Name="Intro" Pos="12.5" Num="1" Type="cue" Color="4294901760" />
  <Poi Name="Drop &quot;big&quot;" Pos="64.0" Num="3" />
  <Poi Pos="70.0" Num="3" />
  <Poi Pos="80.0" Num="12" Type="cue" />
  <Poi Pos="90.0" Type="loop" Size="4" />
 </Song>
 <Song FilePath="netsearch://dz12345" Flag="2">
  <Tags Author="Stream" Title="Online" />
 </Song>
 <Song FilePath="D:\Music\plain.wav" FileSize="5" />
 <Song FilePath="D:\Music\no scan.flac">
  <Tags Author="Ben" Title="No Scan" />
  <Poi Pos="5.0" />
  <Poi Pos="6.0" />
 </Song>
</VirtualDJ_Database>"#;

    #[test]
    fn reads_tags_tempo_key_and_cues() {
        let lib = parse_vdj_database(SAMPLE);
        assert_eq!(lib.source, "VirtualDJ");
        assert_eq!(lib.tracks.len(), 3, "the streaming entry is not a file");

        let t = &lib.tracks[0];
        assert_eq!(t.path, "E:\\Music\\Rock & Roll\\AC_DC - T.N.T..mp3");
        assert_eq!((t.artist.as_str(), t.title.as_str()), ("AC/DC", "T.N.T."));
        assert_eq!((t.album.as_str(), t.genre.as_str()), ("T.N.T.", "Rock"));
        assert_eq!((t.year, t.rating, t.play_count), (1975, 4, 3));
        assert_eq!(t.comment, "loud <very>");
        assert_eq!(t.duration_sec, 214.5);
        assert_eq!(
            t.bpm, 120.0,
            "0.5 s per beat, and AltBpm is not read as Bpm"
        );
        assert_eq!(t.grid_anchor_sec, 0.25);
        assert_eq!(t.key, "8A");

        assert_eq!(t.cues.len(), 2);
        assert_eq!((t.cues[0].slot, t.cues[0].position_sec), (0, 12.5));
        assert_eq!(t.cues[0].label, "Intro");
        assert_eq!(t.cues[0].color, Some([255, 0, 0]));
        assert_eq!((t.cues[1].slot, t.cues[1].position_sec), (2, 64.0));
        assert_eq!(t.cues[1].label, "Drop \"big\"");

        assert_eq!(
            lib.tracks[1].path, "D:\\Music\\plain.wav",
            "self-closed song"
        );
        let free = &lib.tracks[2];
        assert_eq!(free.bpm, 0.0);
        assert_eq!(
            free.cues.iter().map(|c| c.slot).collect::<Vec<_>>(),
            vec![0, 1],
            "cues without a number take the next free slot"
        );

        let warnings = lib.warnings.join(" | ");
        assert!(warnings.contains("1 streaming-service"), "{warnings}");
        assert!(warnings.contains("2 cue(s) skipped"), "{warnings}");
        assert!(warnings.contains("3 loop, automix"), "{warnings}");
    }

    #[test]
    fn entities_and_attribute_boundaries() {
        assert_eq!(
            unescape("a &amp; b &#233; &#x41; &unknown; &"),
            "a & b \u{e9} A &unknown; &"
        );
        assert_eq!(attr(r#" AltBpm="2" Bpm="1""#, "Bpm").as_deref(), Some("1"));
        assert_eq!(attr(r#" AltBpm="2""#, "Bpm"), None);
    }

    #[test]
    fn a_file_that_is_not_a_database_is_refused() {
        let path = std::env::temp_dir().join(format!("djcraft-vdj-{}.xml", std::process::id()));
        std::fs::write(&path, "<html></html>").expect("write");
        assert!(read_vdj_database(&path).is_err());
        let _ = std::fs::remove_file(&path);
        assert!(read_vdj_database(&path).is_err(), "missing file");
    }
}
