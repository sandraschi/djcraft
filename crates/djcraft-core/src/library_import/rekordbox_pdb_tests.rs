//! Tests for the rekordbox device export reader, with a database built in memory.

use super::super::rekordbox_anlz::fixtures as anlz;
use super::*;

const PAGE: usize = 4096;

fn short(text: &str) -> Vec<u8> {
    let mut out = vec![((text.len() as u8 + 1) << 1) | 1];
    out.extend_from_slice(text.as_bytes());
    out
}

fn long_utf16(text: &str) -> Vec<u8> {
    let body: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = vec![0x90];
    out.extend_from_slice(&(body.len() as u16 + 4).to_le_bytes());
    out.push(0);
    out.extend_from_slice(&body);
    out
}

fn long_ascii(text: &str) -> Vec<u8> {
    let mut out = vec![0x40];
    out.extend_from_slice(&(text.len() as u16 + 4).to_le_bytes());
    out.push(0);
    out.extend_from_slice(text.as_bytes());
    out
}

fn u32s(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// One page. `rows` are (bytes, still present).
fn page(index: u32, table: u32, next: u32, flags: u8, rows: &[(Vec<u8>, bool)]) -> Vec<u8> {
    let mut p = vec![0u8; PAGE];
    p[4..8].copy_from_slice(&index.to_le_bytes());
    p[8..12].copy_from_slice(&table.to_le_bytes());
    p[12..16].copy_from_slice(&next.to_le_bytes());
    let live = rows.iter().filter(|(_, present)| *present).count() as u32;
    let packed = rows.len() as u32 | live << 13;
    p[24..27].copy_from_slice(&packed.to_le_bytes()[..3]);
    p[27] = flags;
    let mut heap = PAGE_HEADER;
    for (n, (bytes, present)) in rows.iter().enumerate() {
        p[heap..heap + bytes.len()].copy_from_slice(bytes);
        let base = PAGE - (n / 16) * 0x24;
        let at = base - 6 - 2 * (n % 16);
        p[at..at + 2].copy_from_slice(&((heap - PAGE_HEADER) as u16).to_le_bytes());
        if *present {
            p[base - 4 + (n % 16) / 8] |= 1 << (n % 8);
        }
        heap += bytes.len();
    }
    p
}

fn id_name(id: u32, name: &str) -> (Vec<u8>, bool) {
    let mut row = u32s(&[id]);
    row.extend(short(name));
    (row, true)
}

fn key(id: u32, name: &str) -> (Vec<u8>, bool) {
    let mut row = u32s(&[id, id]);
    row.extend(short(name));
    (row, true)
}

fn artist(id: u32, name: &str, far: bool) -> (Vec<u8>, bool) {
    let mut row = Vec::new();
    row.extend_from_slice(&(if far { 0x64u16 } else { 0x60 }).to_le_bytes());
    row.extend_from_slice(&[0, 0]);
    row.extend(u32s(&[id]));
    if far {
        row.extend_from_slice(&[3, 0]);
        row.extend_from_slice(&12u16.to_le_bytes());
        row.extend(long_utf16(name));
    } else {
        row.extend_from_slice(&[3, 10]);
        row.extend(short(name));
    }
    (row, true)
}

fn album(id: u32, name: &str) -> (Vec<u8>, bool) {
    let mut row = vec![0x80, 0, 0, 0];
    row.extend(u32s(&[0, 0, id, 0]));
    row.extend_from_slice(&[3, 22]);
    row.extend(short(name));
    (row, true)
}

fn tree(parent: u32, order: u32, id: u32, folder: bool, name: &str) -> (Vec<u8>, bool) {
    let mut row = u32s(&[parent, 0, order, id, u32::from(folder)]);
    row.extend(short(name));
    (row, true)
}

struct Track<'a> {
    id: u32,
    path: &'a str,
    title: Vec<u8>,
    artist: u32,
    album: u32,
    genre: u32,
    key: u32,
    tempo: u32,
    analysis: &'a str,
}

fn track(t: &Track) -> Vec<u8> {
    let mut row = vec![0u8; 136];
    row[0] = 0x24;
    row[32..36].copy_from_slice(&t.key.to_le_bytes());
    row[56..60].copy_from_slice(&t.tempo.to_le_bytes());
    row[60..64].copy_from_slice(&t.genre.to_le_bytes());
    row[64..68].copy_from_slice(&t.album.to_le_bytes());
    row[68..72].copy_from_slice(&t.artist.to_le_bytes());
    row[72..76].copy_from_slice(&t.id.to_le_bytes());
    row[78..80].copy_from_slice(&7u16.to_le_bytes());
    row[80..82].copy_from_slice(&2021u16.to_le_bytes());
    row[84..86].copy_from_slice(&245u16.to_le_bytes());
    row[89] = 4;
    for n in 0..21 {
        let text = match n {
            14 => short(t.analysis),
            16 => short("peak time"),
            17 => t.title.clone(),
            20 => long_ascii(t.path),
            _ => short(""),
        };
        let offset = row.len() as u16;
        row[94 + 2 * n..96 + 2 * n].copy_from_slice(&offset.to_le_bytes());
        row.extend(text);
    }
    row
}

/// A database with one index page and one data page per table.
type Rows = Vec<(Vec<u8>, bool)>;

fn database(tables: &[(u32, Rows)]) -> Vec<u8> {
    let mut header = vec![0u8; PAGE];
    header[4..8].copy_from_slice(&(PAGE as u32).to_le_bytes());
    header[8..12].copy_from_slice(&(tables.len() as u32).to_le_bytes());
    let mut pages = Vec::new();
    for (n, (table, rows)) in tables.iter().enumerate() {
        let first = 1 + 2 * n as u32;
        let at = 28 + n * 16;
        header[at..at + 16].copy_from_slice(&u32s(&[*table, 0, first, first + 1]));
        pages.extend(page(first, *table, first + 1, 0x64, &[]));
        pages.extend(page(first + 1, *table, 0, 0x34, rows));
    }
    header.extend(pages);
    header
}

fn sample() -> Vec<u8> {
    let mut genres: Vec<_> = (1..=20)
        .map(|n| id_name(n, &format!("Genre {n}")))
        .collect();
    genres[1].1 = false;
    let tracks = [
        Track {
            id: 1,
            path: "/Contents/Ana/Roads/one.mp3",
            title: short("One"),
            artist: 1,
            album: 1,
            genre: 18,
            key: 2,
            tempo: 12850,
            analysis: "/PIONEER/USBANLZ/P001/0001/ANLZ0000.DAT",
        },
        Track {
            id: 2,
            path: "/Contents/two.flac",
            title: long_utf16("Zwei \u{2013} \u{00dc}ber"),
            artist: 2,
            album: 0,
            genre: 2,
            key: 0,
            tempo: 0,
            analysis: "/PIONEER/USBANLZ/P001/0002/ANLZ0000.DAT",
        },
        Track {
            id: 3,
            path: "/Contents/three.wav",
            title: short("Three"),
            artist: 9,
            album: 0,
            genre: 1,
            key: 1,
            tempo: 9000,
            analysis: "",
        },
    ];
    database(&[
        (TRACKS, tracks.iter().map(|t| (track(t), true)).collect()),
        (GENRES, genres),
        (
            ARTISTS,
            vec![artist(1, "Ana", false), artist(2, "Bj\u{00f6}rk", true)],
        ),
        (ALBUMS, vec![album(1, "Roads")]),
        (KEYS, vec![key(1, "8A"), key(2, "F#m")]),
        (
            PLAYLIST_TREE,
            vec![
                tree(0, 1, 1, true, "Gigs"),
                tree(1, 1, 3, false, "Saturday"),
                tree(1, 0, 2, false, "Friday"),
                tree(0, 0, 4, false, "Warmup"),
            ],
        ),
        (
            PLAYLIST_ENTRIES,
            vec![
                (u32s(&[2, 1, 2]), true),
                (u32s(&[1, 3, 2]), true),
                (u32s(&[3, 99, 2]), true),
                (u32s(&[1, 2, 4]), true),
                (u32s(&[1, 1, 3]), false),
            ],
        ),
    ])
}

struct TempDevice(PathBuf);

impl TempDevice {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("djcraft-rbusb-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create device");
        Self(dir)
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        let path = on_device(&self.0, rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        std::fs::write(path, bytes).expect("write");
    }
}

impl Drop for TempDevice {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_path_in_an_export_stays_on_the_device() {
    let root = PathBuf::from("X:/stick");
    let at = |relative: &str| on_device(&root, relative);
    assert_eq!(
        at("/Contents/A/../a.mp3"),
        root.join("Contents").join("a.mp3")
    );
    assert_eq!(at("/../../secret.DAT"), root.join("secret.DAT"));
    assert!(at("/C:/secret.DAT").starts_with(&root));
}

#[test]
fn reads_tracks_with_their_names_and_the_playlist_tree() {
    let root = PathBuf::from("X:/");
    let (library, analysis) = parse_export(&sample(), &root).expect("parse");
    assert_eq!(library.source, "rekordbox");
    assert_eq!(library.tracks.len(), 3);

    let one = &library.tracks[0];
    assert_eq!(
        PathBuf::from(&one.path),
        root.join("Contents/Ana/Roads/one.mp3")
    );
    assert_eq!((one.title.as_str(), one.artist.as_str()), ("One", "Ana"));
    assert_eq!(
        (one.album.as_str(), one.genre.as_str()),
        ("Roads", "Genre 18")
    );
    assert_eq!(
        one.genre, "Genre 18",
        "row 18 sits in the second group of 16"
    );
    assert_eq!((one.bpm, one.key.as_str()), (128.5, "11A"));
    assert_eq!((one.year, one.rating, one.play_count), (2021, 4, 7));
    assert_eq!(
        (one.duration_sec, one.comment.as_str()),
        (245.0, "peak time")
    );
    assert_eq!(analysis[0], "/PIONEER/USBANLZ/P001/0001/ANLZ0000.DAT");

    let two = &library.tracks[1];
    assert_eq!(two.title, "Zwei \u{2013} \u{00dc}ber");
    assert_eq!(two.artist, "Bj\u{00f6}rk", "name behind a far offset");
    assert_eq!(two.genre, "", "the genre row was deleted");
    assert_eq!((two.bpm, two.key.as_str()), (0.0, ""));
    assert_eq!(library.tracks[2].artist, "", "unknown artist id");
    assert_eq!(library.tracks[2].key, "8A");

    let lists: Vec<(&str, Vec<&str>)> = library
        .playlists
        .iter()
        .map(|p| {
            let names = p
                .tracks
                .iter()
                .map(|t| t.rsplit(['/', '\\']).next().unwrap_or(""))
                .collect();
            (p.path.as_str(), names)
        })
        .collect();
    assert_eq!(
        lists,
        vec![
            ("Warmup", vec!["two.flac"]),
            ("Gigs/Friday", vec!["three.wav", "one.mp3"]),
            ("Gigs/Saturday", vec![]),
        ],
        "sort order, entry order, unknown track and deleted entry dropped"
    );
}

#[test]
fn reads_cues_and_grid_from_the_analysis_files_on_the_device() {
    let device = TempDevice::new("full");
    device.write("PIONEER/rekordbox/export.pdb", &sample());
    // Track 1: plain list in the .DAT, labelled list in the .EXT (which wins).
    device.write(
        "PIONEER/USBANLZ/P001/0001/ANLZ0000.DAT",
        &anlz::file(&[
            anlz::grid(&[(1, 250), (2, 717)]),
            anlz::cues(1, &[(1, 1, 1, 9_000)]),
        ]),
    );
    device.write(
        "PIONEER/USBANLZ/P001/0001/ANLZ0000.EXT",
        &anlz::file(&[
            anlz::extended_cues(
                1,
                &[
                    (3, 1, 60_000, Some("Drop"), Some([0, 255, 0])),
                    (1, 2, 30_000, Some(""), None),
                    (12, 1, 90_000, Some(""), None),
                ],
            ),
            anlz::extended_cues(
                0,
                &[
                    (0, 1, 45_000, Some(""), None),
                    (0, 1, 15_000, Some("In"), None),
                ],
            ),
        ]),
    );
    // Track 2: only the old .DAT, with memory cues only.
    device.write(
        "PIONEER/USBANLZ/P001/0002/ANLZ0000.DAT",
        &anlz::file(&[anlz::cues(0, &[(0, 1, 1, 4_000), (0, 1, 1, 2_000)])]),
    );

    for location in [
        device.0.clone(),
        device.0.join("PIONEER"),
        device.0.join("PIONEER").join("rekordbox"),
        device
            .0
            .join("PIONEER")
            .join("rekordbox")
            .join("export.pdb"),
    ] {
        let library = read_rekordbox_export(&location).expect("read");
        let one = &library.tracks[0];
        assert_eq!(
            PathBuf::from(&one.path),
            device
                .0
                .join("Contents")
                .join("Ana")
                .join("Roads")
                .join("one.mp3"),
            "from {}",
            location.display()
        );
        assert_eq!(one.grid_anchor_sec, 0.25);
        let got: Vec<(usize, f64, &str)> = one
            .cues
            .iter()
            .map(|c| (c.slot, c.position_sec, c.label.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                (0, 30.0, ""),
                (1, 15.0, "In"),
                (2, 60.0, "Drop"),
                (3, 45.0, "Memory")
            ],
            "hot cues keep their pad, memory cues fill the free ones"
        );
        assert_eq!(one.cues[2].color, Some([0, 255, 0]));

        let two = &library.tracks[1];
        assert_eq!(two.grid_anchor_sec, 0.0);
        assert_eq!(two.cues.len(), 2);
        assert_eq!((two.cues[0].slot, two.cues[0].position_sec), (0, 2.0));
        assert!(library.tracks[2].cues.is_empty());

        let warnings = library.warnings.join(" | ");
        assert!(warnings.contains("1 loop(s)"), "{warnings}");
        assert!(warnings.contains("1 cue point(s) beyond"), "{warnings}");
        assert!(!warnings.contains("without an analysis file"), "{warnings}");
    }
}

#[test]
fn missing_analysis_files_are_counted_not_fatal() {
    let device = TempDevice::new("bare");
    device.write("PIONEER/rekordbox/export.pdb", &sample());
    let library = read_rekordbox_export(&device.0).expect("read");
    assert_eq!(library.tracks.len(), 3);
    assert!(library.warnings[0].starts_with("2 track(s) without an analysis file"));
}

/// Prints what is read from a real export: set DJCRAFT_REKORDBOX_EXPORT to its location.
#[test]
#[ignore = "needs a real device export"]
fn dump_a_real_export() {
    let Some(location) = std::env::var_os("DJCRAFT_REKORDBOX_EXPORT") else {
        return;
    };
    let library = read_rekordbox_export(Path::new(&location)).expect("read");
    for t in library.tracks.iter().take(12) {
        println!(
            "{} | {} | {} | {} | {} | {} bpm | key {} | {} s | {} | rating {} | grid {} | {:?}",
            t.path,
            t.title,
            t.artist,
            t.album,
            t.genre,
            t.bpm,
            t.key,
            t.duration_sec,
            t.year,
            t.rating,
            t.grid_anchor_sec,
            t.cues
        );
    }
    for p in library.playlists.iter().take(12) {
        println!("{} ({} tracks)", p.path, p.tracks.len());
    }
    println!(
        "{} tracks, {} playlists, {:?}",
        library.tracks.len(),
        library.playlists.len(),
        library.warnings
    );
}

#[test]
fn refuses_what_is_not_an_export() {
    let device = TempDevice::new("none");
    let error = read_rekordbox_export(&device.0).expect_err("nothing there");
    assert!(error.to_string().contains("export.pdb"));

    device.write(
        "PIONEER/rekordbox/export.pdb",
        b"SQLite format 3\0 and more bytes here",
    );
    let error = read_rekordbox_export(&device.0).expect_err("wrong content");
    assert!(error
        .to_string()
        .contains("not a rekordbox export database"));

    // A database cut in the middle of a page gives what is readable, without a panic.
    let mut cut = sample();
    cut.truncate(PAGE * 2 + 100);
    let (library, _) = parse_export(&cut, Path::new("X:/")).expect("header is intact");
    assert!(library.tracks.is_empty());
}
