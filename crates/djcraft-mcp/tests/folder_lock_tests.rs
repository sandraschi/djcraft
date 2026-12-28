//! The folder lock (`--allow-path`) through the real MCP server, with a home, library, settings
//! and temp folder of its own, and a stand-in for the running DJCraft window.
#![allow(clippy::expect_used)]

use djcraft_core::CrateStore;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

struct Bench {
    base: PathBuf,
}

/// Two seconds of a quiet 110 Hz tone, 16-bit mono.
fn wav() -> Vec<u8> {
    let rate = 44_100_u32;
    let samples: Vec<u8> = (0..rate * 2)
        .flat_map(|i| {
            let t = f64::from(i) / f64::from(rate);
            let v = (t * 110.0 * std::f64::consts::TAU).sin() * 8000.0;
            (v as i16).to_le_bytes()
        })
        .collect();
    let size = u32::try_from(samples.len()).expect("size");
    let mut out = b"RIFF".to_vec();
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend(1_u16.to_le_bytes());
    out.extend(1_u16.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(2_u16.to_le_bytes());
    out.extend(16_u16.to_le_bytes());
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    out.extend(samples);
    out
}

impl Bench {
    /// `base/ok` is allowed, `base/other` is not. The server starts in `base/other`.
    fn new(name: &str) -> Self {
        // Not the temp folder: on GitHub its path holds a short name (RUNNER~1), which is refused.
        let base = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("folder-lock-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for dir in ["ok", "other", "home/djcraft", "tmp"] {
            std::fs::create_dir_all(base.join(dir)).expect("dir");
        }
        for dir in ["ok", "other"] {
            std::fs::write(base.join(dir).join("a.wav"), wav()).expect("write");
            std::fs::write(base.join(dir).join("list.m3u"), "#EXTM3U\nx.mp3\n").expect("write");
        }
        // Found by the server, but cannot be started.
        std::fs::write(base.join("home/dettato.exe"), "no program").expect("write");
        Self { base }
    }

    fn at(&self, rel: &str) -> String {
        self.base.join(rel).to_string_lossy().into_owned()
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_djcraft-mcp"));
        cmd.current_dir(self.base.join("other"));
        for home in [
            "USERPROFILE",
            "HOME",
            "APPDATA",
            "LOCALAPPDATA",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
        ] {
            cmd.env(home, self.base.join("home"));
        }
        for tmp in ["TEMP", "TMP", "TMPDIR"] {
            cmd.env(tmp, self.base.join("tmp"));
        }
        cmd.env("DETTATO_BIN", self.base.join("home/dettato.exe"))
            .env_remove("CODEX_HOME")
            .env_remove("DJCRAFT_MCP_COMPACT")
            .env_remove("DJCRAFT_MCP_ALL_TOOLS")
            .env_remove("DJCRAFT_MODELS");
        cmd
    }

    fn talk(&self, options: &[&str], calls: &[(&str, Value)]) -> Vec<(bool, String)> {
        let mut child = self
            .command()
            .args(options)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start");
        let mut lines = String::new();
        for (id, (name, args)) in calls.iter().enumerate() {
            let call = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": {"name": name, "arguments": args}});
            lines.push_str(&format!("{call}\n"));
        }
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(lines.as_bytes())
            .expect("send");
        let out = child.wait_with_output().expect("end");
        let answers: Vec<(bool, String)> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|v| v["id"].is_number())
            .map(|v| {
                let text = v["result"]["content"][0]["text"].as_str().unwrap_or("");
                (v["result"]["isError"] == true, text.to_string())
            })
            .collect();
        assert_eq!(answers.len(), calls.len(), "one answer for each call");
        answers
    }

    fn locked(&self, calls: &[(&str, Value)]) -> Vec<(bool, String)> {
        let ok = self.at("ok");
        self.talk(&["--require-allow-path", "--allow-path", &ok], calls)
    }

    /// Every call must be refused, and by the lock, not by chance.
    fn refuses(&self, calls: &[(&str, Value)]) {
        for ((name, args), (failed, text)) in calls.iter().zip(self.locked(calls)) {
            assert!(failed, "{name} {args} was let through: {text}");
            assert!(
                ["outside", "locked", "refused", "is a link"]
                    .iter()
                    .any(|w| text.contains(w)),
                "{name} {args}: {text}"
            );
        }
    }

    /// Every file and folder outside the server's own home, with forward slashes.
    fn places(&self) -> Vec<String> {
        fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).expect("list").flatten() {
                let path = entry.path();
                let rel = path.strip_prefix(base).expect("below").to_string_lossy();
                out.push(rel.replace('\\', "/"));
                if path.is_dir() {
                    walk(&path, base, out);
                }
            }
        }
        let mut out = Vec::new();
        for dir in ["ok", "other", "tmp"] {
            walk(&self.base.join(dir), &self.base, &mut out);
        }
        out.sort();
        out
    }

    /// A crate in the library with these tracks.
    fn crate_of(&self, name: &str, tracks: &[String]) -> i64 {
        let store = CrateStore::open(&self.base.join("home/djcraft/crates.db")).expect("library");
        let id = store.create_subcrate(None, name).expect("crate");
        for path in tracks {
            let track = store
                .upsert_track(path, "T", "A", "", 0.0, "", 0.0)
                .expect("track");
            store.add_track_to_crate(id, track).expect("add");
            store
                .set_track_hot_cue(path, 0, Some(1.0))
                .expect("a cue to write");
        }
        id
    }

    /// Answers like the DJCraft window and keeps what it was asked.
    fn window(&self) -> Arc<Mutex<Vec<Value>>> {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        std::fs::write(
            self.base.join("home/djcraft/live.port"),
            json!({"port": port, "pid": 1}).to_string(),
        )
        .expect("write");
        let asked = Arc::new(Mutex::new(Vec::new()));
        let keep = Arc::clone(&asked);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut line = String::new();
                let _ = BufReader::new(&stream).read_line(&mut line);
                if let Ok(request) = serde_json::from_str::<Value>(&line) {
                    let nothing_to_undo = request["command"]["type"] == "undo";
                    keep.lock().expect("lock").push(request);
                    let data = json!({"ok": !nothing_to_undo, "message": "from the window"});
                    let _ = writeln!(stream, "{}", json!({"ok": true, "data": data}));
                }
            }
        });
        asked
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

#[test]
fn an_address_like_path_does_not_lead_out() {
    let b = Bench::new("scheme");
    let asked = b.window();
    let before = b.places();
    let set = json!({"name": "s", "steps": []}).to_string();
    std::fs::write(b.base.join("other/set.json"), &set).expect("write");
    let mut calls = Vec::new();
    for scheme in ["http://", "https://", "plex://", "HTTP://"] {
        let out = |file: &str| format!("{scheme}../../other/{file}");
        calls.extend([
            ("djcraft_analyze_audio", json!({"path": out("a.wav")})),
            ("djcraft_stems_status", json!({"path": out("a.wav")})),
            (
                "djcraft_crate_import",
                json!({"format": "vdj", "path": out("list.m3u")}),
            ),
            (
                "djcraft_crate_export",
                json!({"format": "vdj", "crate_id": 1, "dest": out("x.m3u8")}),
            ),
            (
                "djcraft_setlist_export",
                json!({"format": "txt", "dest": out("x.txt")}),
            ),
            (
                "djcraft_crate_scan",
                json!({"folder": format!("{scheme}../../other")}),
            ),
            (
                "djcraft_crate_id3_read",
                json!({"track_path": out("a.wav")}),
            ),
            (
                "djcraft_crate_id3_write",
                json!({"track_path": out("a.wav")}),
            ),
            ("djcraft_run_set", json!({"path": out("set.json")})),
            (
                "djcraft_macro_record",
                json!({"action": "stop", "save_path": out("m.json")}),
            ),
            (
                "djcraft_set_playback",
                json!({"action": "start", "path": out("set.json")}),
            ),
        ]);
    }
    b.refuses(&calls);
    std::fs::remove_file(b.base.join("other/set.json")).expect("remove");
    assert_eq!(b.places(), before);
    assert!(asked.lock().expect("lock").is_empty(), "{asked:?}");
}

#[test]
fn a_set_file_cannot_name_files_outside() {
    let b = Bench::new("set");
    let asked = b.window();
    std::fs::write(b.base.join("other/v.mp4"), "v").expect("write");
    let steps = [
        json!({"op": "load_file", "deck": "DeckA", "path": b.at("other/a.wav")}),
        json!({"op": "load_file", "deck": "DeckA", "path": "a.wav"}),
        json!({"op": "load_video", "deck": "DeckA", "path": b.at("other/v.mp4")}),
        json!({"op": "macro_control", "action": "stop", "save_path": b.at("other/m.json")}),
        json!({"op": "set_playback", "action": "start", "path": b.at("ok/set.json")}),
        json!({"op": "command", "command":
            {"type": "analyze_track_dettato", "audio_path": b.at("other/a.wav")}}),
    ];
    for (i, step) in steps.iter().enumerate() {
        let mut step = step.clone();
        step["at_ms"] = json!(0);
        let set = json!({"name": "s", "steps": [step]});
        // It has to be a set DJCraft accepts, or the refusal proves nothing.
        serde_json::from_value::<djcraft_core::ipc::SetScript>(set.clone()).expect("a set");
        let file = b.at(&format!("ok/set{i}.json"));
        std::fs::write(&file, set.to_string()).expect("write");
        b.refuses(&[
            ("djcraft_run_set", json!({"path": file})),
            (
                "djcraft_set_playback",
                json!({"action": "start", "path": file}),
            ),
        ]);
    }
    assert!(asked.lock().expect("lock").is_empty(), "{asked:?}");
}

#[test]
fn a_crate_with_tracks_outside_is_not_opened() {
    let b = Bench::new("crate");
    let asked = b.window();
    let inside = b.crate_of("Inside", &[b.at("ok/a.wav"), b.at("ok/gone.wav")]);
    let calls = |id: i64| {
        [
            ("djcraft_crate_analyze", json!({"crate_id": id})),
            ("djcraft_crate_id3_batch_read", json!({"crate_id": id})),
            ("djcraft_crate_id3_batch_write", json!({"crate_id": id})),
            ("djcraft_room2", json!({"action": "play", "crate_id": id})),
        ]
    };
    for (failed, text) in b.locked(&calls(inside)) {
        assert!(!failed, "{text}");
    }
    assert_eq!(asked.lock().expect("lock").len(), 1);

    let mixed = b.crate_of("Mixed", &[b.at("ok/a.wav"), b.at("other/a.wav")]);
    let before = std::fs::read(b.base.join("other/a.wav")).expect("read");
    b.refuses(&calls(mixed));
    // Without a crate the whole library is analysed.
    b.refuses(&[("djcraft_crate_analyze", json!({}))]);
    assert_eq!(
        std::fs::read(b.base.join("other/a.wav")).expect("read"),
        before
    );
    assert_eq!(asked.lock().expect("lock").len(), 1);
}

#[test]
fn the_window_gets_the_checked_path() {
    let b = Bench::new("window");
    let asked = b.window();
    let dettato = |audio: String| {
        json!({"command":
            {"type": "analyze_track_dettato", "audio_path": audio, "output_dir": null, "device": null}})
    };
    let plex = "plex:/library/parts/12/34/a.mp3";
    let answers = b.locked(&[
        (
            "djcraft_load_file",
            json!({"deck": "a", "path": "../ok/a.wav"}),
        ),
        ("djcraft_load_file", json!({"deck": "a", "path": plex})),
        (
            "djcraft_macro_record",
            json!({"action": "stop", "save_path": "../ok/m.json"}),
        ),
        ("djcraft_dispatch", dettato("../ok/a.wav".to_string())),
        ("djcraft_dispatch", dettato(b.at("other/a.wav"))),
    ]);
    let failed: Vec<bool> = answers.iter().map(|a| a.0).collect();
    assert_eq!(failed, [false, false, false, false, true], "{answers:?}");
    let asked = asked.lock().expect("lock");
    assert_eq!(asked.len(), 4);
    let same = |value: &Value, rel: &str| {
        let given = value.as_str().expect("a path");
        assert!(Path::new(given).is_absolute(), "{given}");
        assert_eq!(given.replace('\\', "/"), b.at(rel).replace('\\', "/"));
    };
    same(&asked[0]["path"], "ok/a.wav");
    assert_eq!(asked[1]["path"], plex);
    same(&asked[2]["save_path"], "ok/m.json");
    same(&asked[3]["command"]["audio_path"], "ok/a.wav");
    // DJCraft would pick this folder by itself; it is named, so it is the one that was checked.
    same(&asked[3]["command"]["output_dir"], "ok/dettato_out");
}

#[cfg(windows)]
fn link_folder(at: &Path, to: &Path) {
    // A junction: unlike a symlink it needs no special rights.
    let native = |p: &Path| p.to_string_lossy().replace('/', "\\");
    let done = Command::new("cmd")
        .args(["/c", "mklink", "/J", &native(at), &native(to)])
        .output()
        .expect("mklink");
    assert!(done.status.success(), "{done:?}");
}

#[cfg(unix)]
fn link_folder(at: &Path, to: &Path) {
    std::os::unix::fs::symlink(to, at).expect("link");
}

fn unlink(at: &Path) {
    if cfg!(windows) {
        std::fs::remove_dir(at).expect("unlink");
    } else {
        std::fs::remove_file(at).expect("unlink");
    }
}

#[test]
fn a_link_in_the_folder_does_not_lead_out() {
    let b = Bench::new("links");
    let ok = b.at("ok");
    std::fs::create_dir_all(b.base.join("ok/real")).expect("dir");
    link_folder(&b.base.join("ok/inner"), &b.base.join("ok/real"));
    let inside = b.locked(&[("djcraft_crate_scan", json!({"folder": ok}))]);
    assert!(!inside[0].0, "a link that stays inside is fine: {inside:?}");

    let out = b.base.join("ok/dettato_out");
    link_folder(&out, &b.base.join("other"));
    b.refuses(&[
        ("djcraft_crate_scan", json!({"folder": ok})),
        (
            "djcraft_crate_import",
            json!({"format": "engine", "path": ok}),
        ),
        (
            "djcraft_analyze_dettato",
            json!({"audio_path": b.at("ok/a.wav")}),
        ),
    ]);
    // Take the links away first, so cleaning up cannot follow them.
    unlink(&out);
    unlink(&b.base.join("ok/inner"));
}

#[test]
fn a_device_export_is_not_read_above_the_folder() {
    let b = Bench::new("device");
    // From here the reader takes the folder two levels up as the device.
    std::fs::write(b.base.join("ok/export.pdb"), "x").expect("write");
    b.refuses(&[
        (
            "djcraft_crate_import",
            json!({"format": "rekordbox-usb", "path": b.at("ok")}),
        ),
        (
            "djcraft_crate_import",
            json!({"format": "rekordbox-usb", "path": b.at("ok/export.pdb")}),
        ),
    ]);
}

#[test]
fn arguments_the_tool_does_not_have_are_refused_under_a_lock() {
    let b = Bench::new("unknown");
    b.refuses(&[(
        "djcraft_analyze_audio",
        json!({"path": b.at("ok/a.wav"), "output": b.at("other/x.json")}),
    )]);
}

#[test]
fn work_inside_the_folder_goes_on() {
    let b = Bench::new("allow");
    let id = b.crate_of("Set", &[b.at("ok/a.wav")]);
    let calls = [
        ("djcraft_analyze_audio", json!({"path": b.at("ok/a.wav")})),
        ("djcraft_crate_scan", json!({"folder": b.at("ok")})),
        (
            "djcraft_crate_import",
            json!({"format": "vdj", "path": b.at("ok/list.m3u")}),
        ),
        (
            "djcraft_crate_export",
            json!({"format": "vdj", "crate_id": id, "dest": b.at("ok/new/usb/x.m3u8")}),
        ),
        (
            "djcraft_setlist_export",
            json!({"format": "txt", "dest": b.at("ok/set.txt")}),
        ),
        (
            "djcraft_crate_set_cue",
            json!({"track_path": b.at("ok/a.wav"), "slot": 1, "value": "2.5"}),
        ),
        (
            "djcraft_crate_cues",
            json!({"track_path": b.at("ok/a.wav")}),
        ),
        (
            "djcraft_crate_cues",
            json!({"track_path": "plex:/library/parts/12/34/a.mp3"}),
        ),
        ("djcraft_status", json!({})),
        ("djcraft_crates_list", json!({})),
    ];
    let answers = b.locked(&calls);
    for ((name, args), (failed, text)) in calls.iter().zip(&answers) {
        assert!(!failed, "{name} {args}: {text}");
    }
    assert!(answers[6].1.contains("2.5"), "{}", answers[6].1);
    let places = b.places();
    assert!(places.contains(&"ok/new/usb/x.m3u8".to_string()));
    assert!(places.contains(&"ok/set.txt".to_string()));
    assert_eq!(
        places.iter().filter(|p| !p.starts_with("ok/")).count(),
        2,
        "{places:?}"
    );
}

#[test]
fn a_failed_step_is_a_failure_and_stops_a_batch() {
    let b = Bench::new("batch");
    let play =
        json!({"command": "djcraft_deck_control", "params": {"deck": "a", "action": "play_pause"}});
    let fade = json!({"command": "djcraft_mixer_control", "params": {"crossfader": 1.0}});
    // No window is running, so nothing can be moved.
    let answers = b.talk(
        &[],
        &[
            (
                "djcraft_deck_control",
                json!({"deck": "a", "action": "play_pause"}),
            ),
            ("djcraft_mixer_control", json!({"crossfader": 1.0})),
            ("batch", json!({"commands": [play, fade]})),
        ],
    );
    for (failed, text) in &answers {
        assert!(*failed && text.contains("not running"), "{text}");
    }
    let batch: Value = serde_json::from_str(&answers[2].1).expect("json");
    assert_eq!(batch["not_run"], json!([1]), "{batch}");

    let _asked = b.window();
    let undo = json!({"command": {"type": "undo"}});
    let answers = b.talk(
        &[],
        &[
            ("djcraft_dispatch", undo),
            ("djcraft_mixer_control", json!({"crossfader": 1.0})),
        ],
    );
    assert!(answers[0].0, "{answers:?}");
    assert!(!answers[1].0, "{answers:?}");
}

#[test]
fn cues_that_could_not_be_saved_are_a_failure() {
    let b = Bench::new("import");
    // The library cannot be opened: a folder is in its place.
    std::fs::create_dir_all(b.base.join("home/djcraft/crates.db")).expect("dir");
    let read = |import: bool| json!({"track_path": b.at("ok/a.wav"), "import": import});
    let answers = b.talk(
        &[],
        &[
            ("djcraft_crate_id3_read", read(false)),
            ("djcraft_crate_id3_read", read(true)),
        ],
    );
    assert!(!answers[0].0, "{answers:?}");
    assert!(answers[1].0, "{answers:?}");
}

#[test]
fn listing_crates_adds_none() {
    let b = Bench::new("list");
    let answers = b.talk(&[], &[("djcraft_crates_list", json!({}))]);
    assert_eq!(answers[0], (false, "[]".to_string()));
}

#[test]
fn setup_hands_the_lock_on_to_the_client() {
    let b = Bench::new("setup");
    let ok = b.at("ok");
    let run = |args: &[&str]| {
        b.command()
            .args(["mcp", "setup", "--client", "cursor"])
            .args(args)
            .output()
            .expect("run")
            .status
            .success()
    };
    let file = b.base.join("home/.cursor/mcp.json");
    std::fs::create_dir_all(b.base.join("home/.cursor")).expect("dir");
    // A lock on a folder that is not there is an error, not a client without a lock.
    assert!(!run(&["--allow-path", &b.at("missing")]));
    assert!(!run(&["--require-allow-path"]));
    assert!(!file.exists());

    assert!(run(&[
        "--require-allow-path",
        "--allow-path",
        &ok,
        "--compact",
        "--param-check",
        "strict",
    ]));
    // Changing the lock of a registered client is not silently skipped.
    assert!(!run(&["--allow-path", &b.at("other")]));
    let config: Value =
        serde_json::from_str(&std::fs::read_to_string(&file).expect("read")).expect("json");
    let args: Vec<String> =
        serde_json::from_value(config["mcpServers"]["djcraft"]["args"].clone()).expect("args");
    let (folder, flags) = args.split_last().expect("args");
    assert_eq!(
        flags,
        [
            "--compact",
            "--require-allow-path",
            "--param-check",
            "strict",
            "--allow-path"
        ]
    );
    assert!(
        Path::new(folder).is_absolute() && folder.ends_with("ok"),
        "{folder}"
    );
    // It can be removed without naming the old folder, but says so when it was not.
    assert!(!run(&["--remove"]));
    assert!(run(&["--remove", "--force"]));
    let left = std::fs::read_to_string(&file).expect("read");
    assert!(!left.contains("djcraft"), "{left}");
    // An entry is removed with the options it was made with.
    for options in [&[][..], &["--compact"], &["--allow-path", &ok]] {
        assert!(run(options), "{options:?}");
        assert!(run(&[options, &["--remove"]].concat()), "{options:?}");
        let left = std::fs::read_to_string(&file).expect("read");
        assert!(!left.contains("djcraft"), "{left}");
    }
}

#[test]
fn a_link_that_leads_to_another_link_does_not_lead_out() {
    let b = Bench::new("chain");
    std::fs::create_dir_all(b.base.join("ok/a")).expect("dir");
    std::fs::create_dir_all(b.base.join("ok/b")).expect("dir");
    link_folder(&b.base.join("ok/a/next"), &b.base.join("ok/b"));
    // Links may also go round in a circle.
    link_folder(&b.base.join("ok/b/back"), &b.base.join("ok/a"));
    let scan = [(
        "djcraft_crate_import",
        json!({"format": "engine", "path": b.at("ok/a")}),
    )];
    let answers = b.locked(&scan);
    assert!(!answers[0].1.contains("link"), "{answers:?}");
    link_folder(&b.base.join("ok/b/out"), &b.base.join("other"));
    b.refuses(&scan);
    b.refuses(&[("djcraft_crate_scan", json!({"folder": b.at("ok/a")}))]);
    for link in ["ok/a/next", "ok/b/back", "ok/b/out"] {
        unlink(&b.base.join(link));
    }
}

#[test]
fn a_path_that_is_missing_or_no_text_is_not_replaced_by_a_default() {
    let b = Bench::new("blank");
    // The server's own folder, `other`, would be taken as the library.
    std::fs::create_dir_all(b.base.join("other/Database2")).expect("dir");
    std::fs::write(b.base.join("other/Database2/m.db"), "x").expect("write");
    let mut calls = vec![("djcraft_crate_import", json!({"format": "engine"}))];
    for path in [json!(""), json!("  "), json!(7), json!(null), json!(["x"])] {
        calls.push((
            "djcraft_crate_import",
            json!({"format": "engine", "path": path}),
        ));
        calls.push(("djcraft_crate_scan", json!({"folder": path})));
        calls.push((
            "djcraft_setlist_export",
            json!({"format": "txt", "dest": path}),
        ));
    }
    b.refuses(&calls);
}

#[test]
fn a_blank_place_that_may_be_left_out_counts_as_left_out() {
    let b = Bench::new("optional");
    let _window = b.window();
    let answers = b.locked(&[
        (
            "djcraft_macro_record",
            json!({"action": "stop", "save_path": ""}),
        ),
        (
            "djcraft_set_playback",
            json!({"action": "status", "path": " "}),
        ),
    ]);
    assert!(answers.iter().all(|a| !a.0), "{answers:?}");
}

#[test]
fn a_track_that_is_no_file_here_does_not_block_its_crate() {
    let b = Bench::new("elsewhere");
    let id = b.crate_of(
        "Mixed",
        &[
            b.at("ok/a.wav"),
            "http://radio.example/stream.mp3".to_string(),
            b.at("other/gone~1.mp3"),
        ],
    );
    let answers = b.locked(&[("djcraft_crate_analyze", json!({"crate_id": id}))]);
    assert!(!answers[0].0, "{answers:?}");
    let far = b.crate_of("Far", &["//127.0.0.1/none/a.wav".to_string()]);
    b.refuses(&[("djcraft_crate_analyze", json!({"crate_id": far}))]);
}

#[test]
fn a_set_does_not_reach_out_through_default_folders_or_lists() {
    let b = Bench::new("setdefault");
    let asked = b.window();
    let set = |name: &str, step: Value| {
        let file = b.at(&format!("ok/{name}.json"));
        std::fs::write(&file, json!({"name": "s", "steps": [step]}).to_string()).expect("write");
        ("djcraft_run_set", json!({"path": file}))
    };
    // DJCraft puts the MIDI files next to the recording as the set spells it.
    std::fs::create_dir_all(b.base.join("ok/real")).expect("dir");
    std::fs::create_dir_all(b.base.join("ok/sub")).expect("dir");
    std::fs::write(b.base.join("ok/real/a.wav"), wav()).expect("write");
    link_folder(&b.base.join("ok/sub/music"), &b.base.join("ok/real"));
    link_folder(&b.base.join("ok/sub/dettato_out"), &b.base.join("other"));
    let transcribe = |audio: String| {
        json!({"at_ms": 0, "op": "command", "command":
            {"type": "analyze_track_dettato", "audio_path": audio}})
    };
    std::fs::write(b.base.join("ok/sub/a.wav"), wav()).expect("write");
    // Windows takes `..` out of the text first, so this is `sub/a.wav`. Elsewhere it is followed
    // from the target of the link, so there the recording itself is the link.
    #[cfg(windows)]
    let spelled = b.at("ok/sub/music").replace('\\', "/") + "/../a.wav";
    #[cfg(not(windows))]
    let spelled = {
        let link = b.base.join("ok/sub/linked.wav");
        std::os::unix::fs::symlink(b.base.join("ok/real/a.wav"), &link).expect("link");
        b.at("ok/sub/linked.wav")
    };
    // A playlist names further files, whatever it is called.
    let list = "#EXTM3U\n#EXTINF:1,\n../other/v.ts\n";
    std::fs::write(b.base.join("ok/list.m3u8"), list).expect("write");
    std::fs::write(b.base.join("ok/list.mp4"), list).expect("write");
    std::fs::write(b.base.join("ok/zero.m3u8"), format!("{list}#\0\n")).expect("write");
    // An XML playlist whose comment carries the marks of a film.
    let dash = "<MPD><BaseURL>../other/v.mp4</BaseURL></MPD>";
    std::fs::write(b.base.join("ok/box.mp4"), format!("<!--free-->{dash}")).expect("write");
    let marks = format!("<!--G{}G-->{dash}", "x".repeat(191));
    std::fs::write(b.base.join("ok/marks.ts"), marks).expect("write");
    let packet = [&[0x47, 0x40, 0x00, 0x10][..], &[0xff; 184]].concat();
    std::fs::write(b.base.join("ok/v.ts"), packet.repeat(3)).expect("write");
    std::fs::write(b.base.join("ok/raw.y4m"), "YUV4MPEG2 W2 H2 F25:1\nFRAME\n").expect("write");
    std::fs::write(b.base.join("ok/v.mp4"), b"\0\0\0\x18ftypmp42\0\0\0\0").expect("write");
    let video =
        |file: &str| json!({"at_ms": 0, "op": "load_video", "deck": "DeckA", "path": b.at(file)});
    b.refuses(&[
        set("direct", transcribe(b.at("ok/sub/a.wav"))),
        set("spelled", transcribe(spelled)),
        set("list", video("ok/list.m3u8")),
        set("renamed", video("ok/list.mp4")),
        set("zero", video("ok/zero.m3u8")),
        set("box", video("ok/box.mp4")),
        set("marks", video("ok/marks.ts")),
    ]);
    assert!(asked.lock().expect("lock").is_empty(), "{asked:?}");
    let answers = b.locked(&[
        set("film", video("ok/v.mp4")),
        set("raw", video("ok/raw.y4m")),
        set("stream", video("ok/v.ts")),
    ]);
    assert!(answers.iter().all(|a| !a.0), "{answers:?}");
    unlink(&b.base.join("ok/sub/music"));
    unlink(&b.base.join("ok/sub/dettato_out"));
}

#[test]
fn a_track_that_could_not_be_analysed_is_a_failure() {
    let b = Bench::new("analyse");
    std::fs::write(b.base.join("ok/broken.mp3"), "no music").expect("write");
    let good = b.crate_of("Good", &[b.at("ok/a.wav"), b.at("ok/gone.wav")]);
    let bad = b.crate_of("Bad", &[b.at("ok/a.wav"), b.at("ok/broken.mp3")]);
    let answers = b.talk(
        &[],
        &[
            ("djcraft_crate_analyze", json!({"crate_id": good})),
            ("djcraft_crate_analyze", json!({"crate_id": bad})),
        ],
    );
    assert!(!answers[0].0, "{answers:?}");
    assert!(
        answers[1].0 && answers[1].1.contains("\"failed\": 1"),
        "{answers:?}"
    );
}
