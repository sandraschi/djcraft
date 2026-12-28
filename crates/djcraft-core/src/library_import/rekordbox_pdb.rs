#![forbid(unsafe_code)]
//! Reads a rekordbox device export (the USB stick or SD card prepared for club players):
//! `PIONEER/rekordbox/export.pdb` for tracks and playlists, and the analysis files it points
//! to for the beatgrid and cue points.
//!
//! Layout as described by the Deep Symmetry "crate-digger" analysis: little-endian pages of
//! one table each; rows are found through an offset table at the end of the page. Track paths
//! are relative to the root of the device.
//!
//! The encrypted databases (`master.db` on the computer, `exportLibrary.db` on newer exports)
//! are not read; rekordbox still writes `export.pdb` next to the latter.
//! Not tested with a real USB stick yet (fixtures only).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::rekordbox_anlz::{parse_anlz, AnlzCue};
use super::{
    normalize_key, ImportedCue, ImportedLibrary, ImportedPlaylist, ImportedTrack, MAX_CUE_SLOTS,
};
use crate::DjError;

const PAGE_HEADER: usize = 40;
const TRACKS: u32 = 0;
const GENRES: u32 = 1;
const ARTISTS: u32 = 2;
const ALBUMS: u32 = 3;
const KEYS: u32 = 5;
const PLAYLIST_TREE: u32 = 7;
const PLAYLIST_ENTRIES: u32 = 8;

struct Pdb<'a> {
    data: &'a [u8],
    page_len: usize,
    /// Table type -> (first page, last page).
    tables: HashMap<u32, (u32, u32)>,
}

impl<'a> Pdb<'a> {
    fn open(data: &'a [u8]) -> Option<Self> {
        let mut pdb = Self {
            data,
            page_len: 0,
            tables: HashMap::new(),
        };
        let page_len = pdb.u32(4)? as usize;
        let count = pdb.u32(8)? as usize;
        if pdb.u32(0)? != 0 || !(1024..=65536).contains(&page_len) || count > 64 {
            return None;
        }
        pdb.page_len = page_len;
        for i in 0..count {
            let at = 28 + i * 16;
            pdb.tables
                .insert(pdb.u32(at)?, (pdb.u32(at + 8)?, pdb.u32(at + 12)?));
        }
        Some(pdb)
    }

    fn u8(&self, pos: usize) -> Option<u8> {
        self.data.get(pos).copied()
    }

    fn u16(&self, pos: usize) -> Option<u16> {
        Some(u16::from_le_bytes(
            self.data.get(pos..pos + 2)?.try_into().ok()?,
        ))
    }

    fn u32(&self, pos: usize) -> Option<u32> {
        Some(u32::from_le_bytes(
            self.data.get(pos..pos + 4)?.try_into().ok()?,
        ))
    }

    /// Start offsets of every live row of one table.
    fn rows(&self, table: u32) -> Vec<usize> {
        let mut out = Vec::new();
        let Some(&(first, last)) = self.tables.get(&table) else {
            return out;
        };
        let mut seen = HashSet::new();
        let mut index = first;
        while seen.insert(index) {
            let page = index as usize * self.page_len;
            if self.page_rows(page, table, &mut out).is_none() || index == last {
                break;
            }
            index = self.u32(page + 12).unwrap_or(last);
        }
        out
    }

    /// `None` when the page lies outside the file.
    fn page_rows(&self, page: usize, table: u32, out: &mut Vec<usize>) -> Option<()> {
        self.data.get(page..page + self.page_len)?;
        // Index pages (flag 0x40) and pages of another table hold no rows of this one.
        if self.u32(page + 8)? != table || self.u8(page + 27)? & 0x40 != 0 {
            return Some(());
        }
        let packed = self.u32(page + 24)? & 0x00ff_ffff;
        let offsets = (packed & 0x1fff) as usize;
        // Rows come in groups of 16, each with a bit mask of the rows that still exist; the
        // groups are laid out backwards from the end of the page.
        for row in 0..offsets {
            let base = page + self.page_len - (row / 16) * 0x24;
            let present = self.u16(base - 4)?;
            if present >> (row % 16) & 1 == 1 {
                let offset = self.u16(base - 6 - 2 * (row % 16))? as usize;
                out.push(page + PAGE_HEADER + offset);
            }
        }
        Some(())
    }

    /// A DeviceSQL string: short ASCII, long ASCII or long UTF-16.
    fn string(&self, pos: usize) -> String {
        let read = || -> Option<String> {
            let kind = self.u8(pos)?;
            match kind {
                0x40 | 0x90 => {
                    let len = self.u16(pos + 1)? as usize;
                    let raw = self.data.get(pos + 4..pos + len.max(4))?;
                    Some(if kind == 0x40 {
                        String::from_utf8_lossy(raw).to_string()
                    } else {
                        let units: Vec<u16> = raw
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|c| u16::from_le_bytes(*c))
                            .collect();
                        String::from_utf16_lossy(&units)
                    })
                }
                k if k & 1 == 1 => {
                    let len = (k >> 1) as usize;
                    let raw = self.data.get(pos + 1..pos + len.max(1))?;
                    Some(String::from_utf8_lossy(raw).to_string())
                }
                _ => None,
            }
        };
        read()
            .unwrap_or_default()
            .trim_matches(|c: char| c == '\0' || c.is_whitespace())
            .to_string()
    }

    /// id -> name for the tables whose rows are `id, [skip], name`.
    fn names(&self, table: u32, name_at: usize) -> HashMap<u32, String> {
        self.rows(table)
            .into_iter()
            .filter_map(|row| Some((self.u32(row)?, self.string(row + name_at))))
            .collect()
    }

    /// id -> name for artist and album rows, whose name sits behind a near or far offset.
    fn offset_names(&self, table: u32, id_at: usize, near_at: usize) -> HashMap<u32, String> {
        self.rows(table)
            .into_iter()
            .filter_map(|row| {
                let far = self.u16(row)? & 0x04 != 0;
                let offset = if far {
                    self.u16(row + near_at + 1)? as usize
                } else {
                    self.u8(row + near_at)? as usize
                };
                Some((self.u32(row + id_at)?, self.string(row + offset)))
            })
            .collect()
    }
}

/// `/Contents/Artist/a.mp3` below the device root, without touching the disk. A damaged or
/// made-up export cannot lead out of the device: `..` stops at the root, drive names are left out.
fn on_device(root: &Path, relative: &str) -> PathBuf {
    let mut out = root.to_path_buf();
    for part in relative.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                if out != root {
                    out.pop();
                }
            }
            drive if cfg!(windows) && drive.contains(':') => {}
            name => out.push(name),
        }
    }
    out
}

/// Hot cues keep their pad; memory cues take the pads left free, earliest first.
/// Returns the number of cue points that did not fit.
fn place_cues(mut found: Vec<AnlzCue>, track: &mut ImportedTrack) -> usize {
    let mut skipped = 0;
    let mut used = [false; MAX_CUE_SLOTS];
    found.sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));
    let (hot, memory): (Vec<_>, Vec<_>) = found.into_iter().partition(|c| c.hot_cue > 0);
    for cue in hot {
        let slot = cue.hot_cue as usize - 1;
        if slot >= MAX_CUE_SLOTS || used[slot] {
            skipped += 1;
            continue;
        }
        used[slot] = true;
        track.cues.push(ImportedCue {
            slot,
            position_sec: cue.time_sec,
            label: cue.label,
            color: cue.color,
        });
    }
    for cue in memory {
        let Some(slot) = used.iter().position(|u| !u) else {
            skipped += 1;
            continue;
        };
        used[slot] = true;
        track.cues.push(ImportedCue {
            slot,
            position_sec: cue.time_sec,
            label: if cue.label.is_empty() {
                "Memory".to_string()
            } else {
                cue.label
            },
            color: cue.color,
        });
    }
    track.cues.sort_by_key(|c| c.slot);
    skipped
}

/// Finds `export.pdb` from the device root, the `PIONEER` folder, its `rekordbox` folder or
/// the file itself. Returns the database path and the device root.
fn locate(location: &Path) -> Option<(PathBuf, PathBuf)> {
    if location.is_file() {
        let root = location.parent()?.parent()?.parent()?.to_path_buf();
        return Some((location.to_path_buf(), root));
    }
    let candidates = [
        (location.join("PIONEER").join("rekordbox"), 0),
        // macOS hides the folder on some file systems.
        (location.join(".PIONEER").join("rekordbox"), 0),
        (location.join("rekordbox"), 1),
        (location.to_path_buf(), 2),
    ];
    for (dir, levels_up) in candidates {
        let db = dir.join("export.pdb");
        if db.is_file() {
            let mut root = location.to_path_buf();
            for _ in 0..levels_up {
                root = root.parent()?.to_path_buf();
            }
            return Some((db, root));
        }
    }
    None
}

/// The folder that is taken as the device root for an export at `location`; analysis files are
/// read from below it.
pub fn rekordbox_export_root(location: &Path) -> Option<PathBuf> {
    locate(location).map(|(_, root)| root)
}

/// Reads the rekordbox device export at `location`: the drive root, the `PIONEER` folder, the
/// `rekordbox` folder inside it, or `export.pdb` itself.
pub fn read_rekordbox_export(location: &Path) -> Result<ImportedLibrary, DjError> {
    let (db_path, root) = locate(location).ok_or_else(|| {
        DjError::Deck(format!(
            "No rekordbox device export at {} (expected PIONEER/rekordbox/export.pdb)",
            location.display()
        ))
    })?;
    let data = std::fs::read(&db_path)
        .map_err(|e| DjError::Deck(format!("Cannot read {}: {e}", db_path.display())))?;
    let (mut library, analysis) = parse_export(&data, &root).ok_or_else(|| {
        DjError::Deck(format!(
            "{} is not a rekordbox export database",
            db_path.display()
        ))
    })?;

    // Beatgrid and cues live in one analysis file per track (plus an `.EXT` with labels).
    let mut missing = 0usize;
    let mut skipped = 0usize;
    let mut loops = 0usize;
    for (track, analysis_path) in library.tracks.iter_mut().zip(&analysis) {
        if analysis_path.is_empty() {
            continue;
        }
        let dat = on_device(&root, analysis_path);
        let Ok(bytes) = std::fs::read(&dat) else {
            missing += 1;
            continue;
        };
        let main = parse_anlz(&bytes);
        let ext = std::fs::read(dat.with_extension("EXT"))
            .map(|b| parse_anlz(&b))
            .unwrap_or_default();
        track.grid_anchor_sec = main.grid_anchor_sec.or(ext.grid_anchor_sec).unwrap_or(0.0);
        // The extended list carries labels and colours; fall back to the plain one.
        let cues = [ext.extended_cues, main.extended_cues, ext.cues, main.cues]
            .into_iter()
            .find(|list| !list.is_empty())
            .unwrap_or_default();
        loops += cues.iter().filter(|c| c.is_loop).count();
        skipped += place_cues(cues, track);
    }
    if missing > 0 {
        library.warnings.push(format!(
            "{missing} track(s) without an analysis file: no cues or beatgrid for them"
        ));
    }
    if loops > 0 {
        library.warnings.push(format!(
            "{loops} loop(s) imported as a cue at the loop start"
        ));
    }
    if skipped > 0 {
        library.warnings.push(format!(
            "{skipped} cue point(s) beyond {MAX_CUE_SLOTS} per track skipped"
        ));
    }
    Ok(library)
}

/// Tracks and playlists from the database bytes, plus each track's analysis file path (same
/// order as the tracks). `None` when the bytes are not an export database.
fn parse_export(data: &[u8], root: &Path) -> Option<(ImportedLibrary, Vec<String>)> {
    let pdb = Pdb::open(data)?;
    let mut library = ImportedLibrary {
        source: "rekordbox".to_string(),
        ..ImportedLibrary::default()
    };
    let genres = pdb.names(GENRES, 4);
    let keys = pdb.names(KEYS, 8);
    let artists = pdb.offset_names(ARTISTS, 4, 9);
    let albums = pdb.offset_names(ALBUMS, 12, 21);
    let lookup = |map: &HashMap<u32, String>, id: Option<u32>| {
        id.and_then(|id| map.get(&id)).cloned().unwrap_or_default()
    };

    let mut analysis = Vec::new();
    let mut by_id: HashMap<u32, usize> = HashMap::new();
    for row in pdb.rows(TRACKS) {
        // Field 20 of the string offsets is the file path, 17 the title, 16 the comment,
        // 14 the analysis file.
        let text = |n: usize| {
            pdb.u16(row + 94 + 2 * n)
                .map(|offset| pdb.string(row + offset as usize))
                .unwrap_or_default()
        };
        let (Some(id), file_path) = (pdb.u32(row + 72), text(20)) else {
            continue;
        };
        if file_path.is_empty() {
            continue;
        }
        let track = ImportedTrack {
            path: on_device(root, &file_path).to_string_lossy().to_string(),
            title: text(17),
            artist: lookup(&artists, pdb.u32(row + 68)),
            album: lookup(&albums, pdb.u32(row + 64)),
            genre: lookup(&genres, pdb.u32(row + 60)),
            comment: text(16),
            year: i32::from(pdb.u16(row + 80).unwrap_or(0)),
            // Stored as beats per minute times 100.
            bpm: f64::from(pdb.u32(row + 56).unwrap_or(0)) / 100.0,
            key: normalize_key(&lookup(&keys, pdb.u32(row + 32))),
            duration_sec: f64::from(pdb.u16(row + 84).unwrap_or(0)),
            rating: i32::from(pdb.u8(row + 89).unwrap_or(0)).clamp(0, 5),
            play_count: i64::from(pdb.u16(row + 78).unwrap_or(0)),
            ..ImportedTrack::default()
        };
        // A row rewritten by rekordbox can appear twice; the later one is current.
        match by_id.get(&id) {
            Some(&idx) => {
                library.tracks[idx] = track;
                analysis[idx] = text(14);
            }
            None => {
                by_id.insert(id, library.tracks.len());
                library.tracks.push(track);
                analysis.push(text(14));
            }
        }
    }

    // Playlist tree: parent 0 is the root; folders only give their name to the path.
    struct Node {
        id: u32,
        parent: u32,
        order: u32,
        folder: bool,
        name: String,
    }
    let nodes: Vec<Node> = pdb
        .rows(PLAYLIST_TREE)
        .into_iter()
        .filter_map(|row| {
            Some(Node {
                parent: pdb.u32(row)?,
                order: pdb.u32(row + 8)?,
                id: pdb.u32(row + 12)?,
                folder: pdb.u32(row + 16)? != 0,
                name: pdb.string(row + 20).replace('/', "-"),
            })
        })
        .collect();
    let mut entries: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
    for row in pdb.rows(PLAYLIST_ENTRIES) {
        if let (Some(index), Some(track), Some(list)) =
            (pdb.u32(row), pdb.u32(row + 4), pdb.u32(row + 8))
        {
            entries.entry(list).or_default().push((index, track));
        }
    }
    let children = |parent: u32| {
        let mut found: Vec<usize> = (0..nodes.len())
            .filter(|i| nodes[*i].parent == parent)
            .collect();
        found.sort_by_key(|i| nodes[*i].order);
        // Reversed, because the walk below takes the last one first.
        found.reverse();
        found
    };
    let mut stack: Vec<(usize, String)> = Vec::new();
    stack.extend(children(0).into_iter().map(|i| (i, String::new())));
    let mut visited = HashSet::new();
    while let Some((index, prefix)) = stack.pop() {
        let node = &nodes[index];
        if !visited.insert(node.id) {
            continue;
        }
        let path = if prefix.is_empty() {
            node.name.clone()
        } else {
            format!("{prefix}/{}", node.name)
        };
        if node.folder {
            stack.extend(children(node.id).into_iter().map(|i| (i, path.clone())));
            continue;
        }
        let mut list = entries.remove(&node.id).unwrap_or_default();
        list.sort_by_key(|(index, _)| *index);
        library.playlists.push(ImportedPlaylist {
            path,
            tracks: list
                .into_iter()
                .filter_map(|(_, track)| by_id.get(&track))
                .map(|idx| library.tracks[*idx].path.clone())
                .collect(),
        });
    }
    Some((library, analysis))
}

#[cfg(test)]
#[path = "rekordbox_pdb_tests.rs"]
mod tests;
