//! Tests for the Plex reader against a small stand-in server.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use super::*;

const TOKEN: &str = "test-token-123";

/// Requests the stand-in server saw: (path with query, token header).
type Seen = Arc<Mutex<Vec<(String, String)>>>;

fn track_json(n: usize, file: &str) -> Value {
    serde_json::json!({
        "ratingKey": n.to_string(),
        "title": format!("Track {n}"),
        "grandparentTitle": "Album Artist",
        "parentTitle": "The Album",
        "parentYear": 1999,
        "duration": 200_000 + n,
        "Media": [{"Part": [{"file": file}]}]
    })
}

fn answer(path: &str) -> (u16, Value) {
    let query = |name: &str| -> usize {
        path.split(['?', '&'])
            .find_map(|pair| pair.strip_prefix(&format!("{name}=")))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    };
    let start = query("X-Plex-Container-Start");
    let route = path.split('?').next().unwrap_or("");
    let body = match route {
        "/identity" => serde_json::json!({"MediaContainer": {"version": "1.43.6.1"}}),
        "/library/sections" => serde_json::json!({"MediaContainer": {"Directory": [
            {"key": "1", "type": "movie", "title": "Films"},
            {"key": "3", "type": "artist", "title": "Music"},
        ]}}),
        // 501 tracks: one full page and one more track.
        "/library/sections/3/all" => {
            let total = 501;
            let page: Vec<Value> = (start..total.min(start + 500))
                .map(|n| match n {
                    0 => serde_json::json!({
                        "title": " First ", "originalTitle": "Guest Artist",
                        "grandparentTitle": "Album Artist", "parentTitle": "The Album",
                        "year": "2001", "duration": "183500", "userRating": 9.0,
                        "viewCount": 7, "Genre": [{"tag": "House"}],
                        "Media": [{"Part": [{"file": "/volume1/music/a/first.flac"}]}]
                    }),
                    1 => serde_json::json!({"title": "No file", "Media": []}),
                    n => track_json(n, &format!("/volume1/music/a/{n}.mp3")),
                })
                .collect();
            serde_json::json!({"MediaContainer": {"totalSize": total, "Metadata": page}})
        }
        "/playlists" => serde_json::json!({"MediaContainer": {"Metadata": [
            {"ratingKey": "77", "title": "Warm up / early"},
        ]}}),
        "/playlists/77/items" => serde_json::json!({"MediaContainer": {"Metadata": [
            track_json(5, "/volume1/music/a/5.mp3"),
            track_json(0, "/volume1/music/a/first.flac"),
        ]}}),
        _ => return (404, serde_json::json!({})),
    };
    (200, body)
}

/// Starts the stand-in server and returns its address.
fn server(seen: Seen) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = format!("http://{}", listener.local_addr().expect("address"));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let path = first.split(' ').nth(1).unwrap_or("").to_string();
            let mut token = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    if name.eq_ignore_ascii_case("x-plex-token") {
                        token = value.trim().to_string();
                    }
                }
            }
            let needs_token = !path.starts_with("/identity");
            let (code, body) = if needs_token && token != TOKEN {
                (401, serde_json::json!({}))
            } else {
                answer(&path)
            };
            if let Ok(mut seen) = seen.lock() {
                seen.push((path, token));
            }
            let body = body.to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    address
}

fn settings(url: &str) -> PlexSettings {
    PlexSettings {
        url: format!("{url}/"),
        token: TOKEN.to_string(),
        path_from: "/volume1/music".to_string(),
        path_to: "Z:\\Music\\".to_string(),
        libraries: Vec::new(),
    }
}

#[test]
fn a_music_library_is_read_page_by_page_with_its_playlists() {
    let seen: Seen = Arc::default();
    let url = server(Arc::clone(&seen));
    assert_eq!(plex_server_version(&url).expect("identity"), "1.43.6.1");

    let settings = settings(&url);
    assert_eq!(
        plex_music_sections(&settings).expect("sections"),
        vec![PlexSection {
            key: "3".to_string(),
            title: "Music".to_string()
        }]
    );
    let library = read_plex_library(&settings).expect("read");
    assert_eq!(library.source, "Plex");
    assert_eq!(library.tracks.len(), 500, "501 listed, one without a file");

    let first = &library.tracks[0];
    assert_eq!(first.path, "Z:\\Music\\a\\first.flac");
    assert_eq!(
        (first.title.as_str(), first.artist.as_str()),
        ("First", "Guest Artist")
    );
    assert_eq!(
        (first.album.as_str(), first.genre.as_str()),
        ("The Album", "House")
    );
    assert_eq!((first.year, first.rating, first.play_count), (2001, 5, 7));
    assert_eq!(first.duration_sec, 183.5);
    assert_eq!((first.bpm, first.key.as_str()), (0.0, ""));
    let last = &library.tracks[499];
    assert_eq!(last.path, "Z:\\Music\\a\\500.mp3");
    assert_eq!(
        (last.artist.as_str(), last.year, last.rating),
        ("Album Artist", 1999, 0)
    );

    assert_eq!(
        library.playlists.len(),
        1,
        "one music library makes no crate of its own"
    );
    assert_eq!(library.playlists[0].path, "Warm up - early");
    assert_eq!(
        library.playlists[0].tracks,
        vec!["Z:\\Music\\a\\5.mp3", "Z:\\Music\\a\\first.flac"]
    );
    let warnings = library.warnings.join("\n");
    assert!(warnings.contains("1 track(s) have no file"), "{warnings}");
    assert!(warnings.contains("no tempo, key or cues"), "{warnings}");
    assert!(
        warnings.contains("not reachable from this computer"),
        "{warnings}"
    );

    let seen = seen.lock().expect("seen");
    let pages: Vec<&str> = seen
        .iter()
        .map(|(path, _)| path.as_str())
        .filter(|path| path.starts_with("/library/sections/3/all"))
        .collect();
    assert_eq!(pages.len(), 2, "{pages:?}");
    assert!(pages[1].contains("X-Plex-Container-Start=500"), "{pages:?}");
    for (path, token) in seen.iter() {
        assert!(
            !path.contains(TOKEN),
            "the token must not be in the address: {path}"
        );
        if !path.starts_with("/identity") {
            assert_eq!(token, TOKEN, "{path}");
        }
    }
}

#[test]
fn a_missing_or_wrong_token_and_a_dead_server_give_clear_errors() {
    let url = server(Arc::default());
    let mut settings = settings(&url);
    settings.token = "wrong-secret".to_string();
    let error = read_plex_library(&settings)
        .expect_err("refused")
        .to_string();
    assert!(error.contains("refused the token"), "{error}");
    assert!(!error.contains("wrong-secret"), "{error}");

    settings.token.clear();
    let error = read_plex_library(&settings)
        .expect_err("no token")
        .to_string();
    assert!(error.contains("needs a token"), "{error}");

    // A port nothing listens on.
    let free = TcpListener::bind("127.0.0.1:0").expect("bind");
    let dead = format!("http://{}", free.local_addr().expect("address"));
    drop(free);
    let error = plex_server_version(&dead).expect_err("dead").to_string();
    assert!(error.contains("No Plex server reachable"), "{error}");

    for bad in [
        "ftp://host",
        "127.0.0.1:32400",
        "http://host/?X-Plex-Token=abc",
    ] {
        let settings = PlexSettings {
            url: bad.to_string(),
            ..PlexSettings::default()
        };
        assert!(plex_music_sections(&settings).is_err(), "{bad}");
    }
}

#[test]
fn paths_are_mapped_only_under_the_given_folder() {
    let mut settings = PlexSettings::default();
    assert_eq!(settings.local_path("D:\\Music\\a.mp3"), "D:\\Music\\a.mp3");
    settings.path_from = "/data/music".to_string();
    settings.path_to = "\\\\nas\\music".to_string();
    assert_eq!(
        settings.local_path("/data/music/x/y.mp3"),
        "\\\\nas\\music\\x\\y.mp3"
    );
    assert_eq!(settings.local_path("/other/y.mp3"), "/other/y.mp3");
    settings.path_to = "/mnt/music/".to_string();
    assert_eq!(
        settings.local_path("/data/music/x/y.mp3"),
        "/mnt/music/x/y.mp3"
    );
    settings.path_to.clear();
    assert_eq!(
        settings.local_path("/data/music/x/y.mp3"),
        "/data/music/x/y.mp3"
    );
}

#[test]
fn the_token_does_not_show_when_settings_are_printed() {
    let settings = PlexSettings {
        url: "http://host:32400".to_string(),
        token: "very-secret".to_string(),
        ..PlexSettings::default()
    };
    let printed = format!("{settings:?}");
    assert!(!printed.contains("very-secret"), "{printed}");
    assert!(printed.contains("(set)"), "{printed}");
}
