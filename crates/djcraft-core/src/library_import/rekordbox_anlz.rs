#![forbid(unsafe_code)]
//! Reads the beatgrid and cue points from rekordbox analysis files (`ANLZ0000.DAT` and
//! `.EXT`), which sit next to a device export's database.
//!
//! Layout as described by the Deep Symmetry "crate-digger" analysis: big-endian tagged
//! sections after a `PMAI` header. `PQTZ` is the beatgrid, `PCOB` the cue list, `PCO2` the
//! newer cue list with labels and colours (in the `.EXT` file). Times are milliseconds.

/// One cue point as stored by rekordbox.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct AnlzCue {
    /// 0 for a memory cue, 1 for hot cue A, 2 for B, ...
    pub hot_cue: u32,
    pub time_sec: f64,
    pub is_loop: bool,
    pub label: String,
    pub color: Option<[u8; 3]>,
}

/// What one analysis file holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Analysis {
    /// Time of the first downbeat.
    pub grid_anchor_sec: Option<f64>,
    /// From `PCOB` sections.
    pub cues: Vec<AnlzCue>,
    /// From `PCO2` sections; when present these replace `cues`.
    pub extended_cues: Vec<AnlzCue>,
}

fn be16(data: &[u8], pos: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(pos..pos + 2)?.try_into().ok()?))
}

fn be32(data: &[u8], pos: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(pos..pos + 4)?.try_into().ok()?))
}

fn beat_grid(body: &[u8]) -> Option<f64> {
    let count = be32(body, 8)? as usize;
    let mut first = None;
    // Each beat: number in the bar (1..=4), tempo * 100, time in ms.
    for i in 0..count.min(8) {
        let at = 12 + i * 8;
        let (number, time) = (be16(body, at)?, be32(body, at + 4)?);
        let sec = f64::from(time) / 1000.0;
        if number == 1 {
            return Some(sec);
        }
        first.get_or_insert(sec);
    }
    first
}

/// Walks the `PCPT` / `PCP2` entries that start at `pos`.
fn cue_entries(body: &[u8], mut pos: usize, count: usize, out: &mut Vec<AnlzCue>) {
    for _ in 0..count {
        let (Some(magic), Some(len)) = (body.get(pos..pos + 4), be32(body, pos + 8)) else {
            return;
        };
        let len = len as usize;
        let Some(entry) = body.get(pos..pos + len).filter(|_| len >= 12) else {
            return;
        };
        let cue = match magic {
            b"PCPT" => old_entry(entry),
            b"PCP2" => extended_entry(entry),
            _ => return,
        };
        out.extend(cue);
        pos += len;
    }
}

fn old_entry(entry: &[u8]) -> Option<AnlzCue> {
    // Status 0 marks a deleted entry.
    if be32(entry, 16)? == 0 {
        return None;
    }
    Some(AnlzCue {
        hot_cue: be32(entry, 12)?,
        time_sec: f64::from(be32(entry, 32)?) / 1000.0,
        is_loop: *entry.get(28)? == 2,
        label: String::new(),
        color: None,
    })
}

fn extended_entry(entry: &[u8]) -> Option<AnlzCue> {
    let mut cue = AnlzCue {
        hot_cue: be32(entry, 12)?,
        time_sec: f64::from(be32(entry, 20)?) / 1000.0,
        is_loop: *entry.get(16)? == 2,
        label: String::new(),
        color: None,
    };
    // Older entries stop before the comment.
    let comment_len = be32(entry, 40).unwrap_or(0) as usize;
    if let Some(raw) = entry.get(44..44 + comment_len) {
        let units: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c))
            .take_while(|u| *u != 0)
            .collect();
        cue.label = String::from_utf16_lossy(&units).trim().to_string();
        // Colour code, then red, green, blue; code 0 means no colour was chosen.
        if let Some([code, r, g, b]) = entry.get(44 + comment_len..48 + comment_len) {
            if *code != 0 {
                cue.color = Some([*r, *g, *b]);
            }
        }
    }
    Some(cue)
}

/// Parses one analysis file. Anything that is not a readable file gives an empty result.
pub(super) fn parse_anlz(data: &[u8]) -> Analysis {
    let mut out = Analysis::default();
    if data.get(..4) != Some(b"PMAI".as_slice()) {
        return out;
    }
    let mut pos = be32(data, 4).unwrap_or(0) as usize;
    while let (Some(tag), Some(len)) = (data.get(pos..pos + 4), be32(data, pos + 8)) {
        let len = len as usize;
        let Some(body) = data.get(pos + 12..pos + len).filter(|_| len >= 12) else {
            break;
        };
        match tag {
            b"PQTZ" => {
                if out.grid_anchor_sec.is_none() {
                    out.grid_anchor_sec = beat_grid(body);
                }
            }
            b"PCOB" => {
                let count = be16(body, 6).unwrap_or(0) as usize;
                cue_entries(body, 12, count, &mut out.cues);
            }
            b"PCO2" => {
                let count = be16(body, 4).unwrap_or(0) as usize;
                cue_entries(body, 8, count, &mut out.extended_cues);
            }
            _ => {}
        }
        pos += len;
    }
    out
}

#[cfg(test)]
pub(super) mod fixtures {
    //! Builders for analysis files, shared with the database reader's tests.

    fn section(tag: &[u8; 4], header_len: u32, body: &[u8]) -> Vec<u8> {
        let mut out = tag.to_vec();
        out.extend_from_slice(&header_len.to_be_bytes());
        out.extend_from_slice(&(12 + body.len() as u32).to_be_bytes());
        out.extend_from_slice(body);
        out
    }

    pub fn file(sections: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"PMAI".to_vec();
        out.extend_from_slice(&28u32.to_be_bytes());
        let total: usize = 28 + sections.iter().map(Vec::len).sum::<usize>();
        out.extend_from_slice(&(total as u32).to_be_bytes());
        out.resize(28, 0);
        for s in sections {
            out.extend_from_slice(s);
        }
        out
    }

    /// Beats as (number in bar, time in ms) at 120 BPM.
    pub fn grid(beats: &[(u16, u32)]) -> Vec<u8> {
        let mut body = vec![0; 4];
        body.extend_from_slice(&0x0008_0000u32.to_be_bytes());
        body.extend_from_slice(&(beats.len() as u32).to_be_bytes());
        for (number, time) in beats {
            body.extend_from_slice(&number.to_be_bytes());
            body.extend_from_slice(&12000u16.to_be_bytes());
            body.extend_from_slice(&time.to_be_bytes());
        }
        section(b"PQTZ", 24, &body)
    }

    /// Old cue list. Each cue: (hot cue number, status, type, time in ms).
    pub fn cues(list_type: u32, cues: &[(u32, u32, u8, u32)]) -> Vec<u8> {
        let mut body = list_type.to_be_bytes().to_vec();
        body.extend_from_slice(&[0, 0]);
        body.extend_from_slice(&(cues.len() as u16).to_be_bytes());
        body.extend_from_slice(&0u32.to_be_bytes());
        for (hot_cue, status, kind, time) in cues {
            let mut e = b"PCPT".to_vec();
            e.extend_from_slice(&28u32.to_be_bytes());
            e.extend_from_slice(&56u32.to_be_bytes());
            e.extend_from_slice(&hot_cue.to_be_bytes());
            e.extend_from_slice(&status.to_be_bytes());
            e.extend_from_slice(&0x0001_0000u32.to_be_bytes());
            e.extend_from_slice(&[0xff; 4]);
            e.push(*kind);
            e.extend_from_slice(&[0, 0x03, 0xe8]);
            e.extend_from_slice(&time.to_be_bytes());
            e.extend_from_slice(&0xffff_ffffu32.to_be_bytes());
            e.resize(56, 0);
            body.extend_from_slice(&e);
        }
        section(b"PCOB", 24, &body)
    }

    /// Extended cue list. Each cue: (hot cue number, type, time in ms, label, colour).
    /// `None` as the label writes the short entry form without comment and colour.
    #[allow(clippy::type_complexity)]
    pub fn extended_cues(
        list_type: u32,
        cues: &[(u32, u8, u32, Option<&str>, Option<[u8; 3]>)],
    ) -> Vec<u8> {
        let mut body = list_type.to_be_bytes().to_vec();
        body.extend_from_slice(&(cues.len() as u16).to_be_bytes());
        body.extend_from_slice(&[0, 0]);
        for (hot_cue, kind, time, label, color) in cues {
            let mut e = b"PCP2".to_vec();
            e.extend_from_slice(&16u32.to_be_bytes());
            e.extend_from_slice(&0u32.to_be_bytes());
            e.extend_from_slice(&hot_cue.to_be_bytes());
            e.push(*kind);
            e.extend_from_slice(&[0, 0x03, 0xe8]);
            e.extend_from_slice(&time.to_be_bytes());
            e.extend_from_slice(&0xffff_ffffu32.to_be_bytes());
            e.resize(40, 0);
            if let Some(label) = label {
                let mut text: Vec<u8> = label.encode_utf16().flat_map(u16::to_be_bytes).collect();
                text.extend_from_slice(&[0, 0]);
                e.extend_from_slice(&(text.len() as u32).to_be_bytes());
                e.extend_from_slice(&text);
                match color {
                    Some([r, g, b]) => e.extend_from_slice(&[0x22, *r, *g, *b]),
                    None => e.extend_from_slice(&[0, 0, 0, 0]),
                }
                e.extend_from_slice(&[0; 20]);
            }
            let len = e.len() as u32;
            e[8..12].copy_from_slice(&len.to_be_bytes());
            body.extend_from_slice(&e);
        }
        section(b"PCO2", 20, &body)
    }

    pub fn unknown() -> Vec<u8> {
        section(b"PWAV", 20, &[1, 2, 3, 4, 5, 6, 7, 8, 9])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_first_downbeat_and_both_cue_lists() {
        let data = fixtures::file(&[
            fixtures::unknown(),
            // The track starts on beat 3 of a bar; the first downbeat is the third entry.
            fixtures::grid(&[(3, 120), (4, 620), (1, 1120), (2, 1620)]),
            fixtures::cues(
                1,
                &[(1, 1, 1, 10_000), (2, 0, 1, 11_000), (3, 1, 2, 30_000)],
            ),
            fixtures::cues(0, &[(0, 1, 1, 5_500)]),
            fixtures::extended_cues(
                1,
                &[
                    (1, 1, 10_000, Some("Drop"), Some([255, 0, 128])),
                    (4, 2, 42_000, Some(""), None),
                    (2, 1, 20_000, None, None),
                ],
            ),
        ]);
        let got = parse_anlz(&data);
        assert_eq!(got.grid_anchor_sec, Some(1.12));

        assert_eq!(got.cues.len(), 3, "the disabled entry is dropped");
        assert_eq!((got.cues[0].hot_cue, got.cues[0].time_sec), (1, 10.0));
        assert!(got.cues[1].is_loop);
        assert_eq!((got.cues[2].hot_cue, got.cues[2].time_sec), (0, 5.5));

        assert_eq!(got.extended_cues.len(), 3);
        let drop = &got.extended_cues[0];
        assert_eq!(
            (drop.label.as_str(), drop.color),
            ("Drop", Some([255, 0, 128]))
        );
        let plain = &got.extended_cues[1];
        assert_eq!((plain.hot_cue, plain.is_loop, plain.color), (4, true, None));
        assert_eq!(plain.label, "");
        assert_eq!(got.extended_cues[2].time_sec, 20.0, "short entry form");
    }

    #[test]
    fn a_grid_without_a_downbeat_uses_its_first_beat() {
        let got = parse_anlz(&fixtures::file(&[fixtures::grid(&[(2, 250), (3, 750)])]));
        assert_eq!(got.grid_anchor_sec, Some(0.25));
    }

    #[test]
    fn broken_files_give_an_empty_result() {
        assert_eq!(parse_anlz(b""), Analysis::default());
        assert_eq!(parse_anlz(b"RIFF0000"), Analysis::default());
        let mut cut = fixtures::file(&[fixtures::cues(1, &[(1, 1, 1, 1000), (2, 1, 1, 2000)])]);
        cut.truncate(cut.len() - 30);
        assert_eq!(
            parse_anlz(&cut),
            Analysis::default(),
            "a cut section is skipped whole"
        );
        // A section that claims a length below its own header must not loop forever.
        let mut bad = fixtures::file(&[fixtures::unknown()]);
        bad[36..40].copy_from_slice(&4u32.to_be_bytes());
        assert_eq!(parse_anlz(&bad), Analysis::default());
    }
}
