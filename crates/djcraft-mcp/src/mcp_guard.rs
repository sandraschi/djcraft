//! What an MCP client may touch, and what counts as a failure.
//!
//! - [`lock`]: the folder lock (`--allow-path`). Every argument that names a file or folder is
//!   checked and handed on in its resolved form, so what was checked is what gets opened, also by
//!   the DJCraft window, which runs in another folder. Files named inside a set file, tracks of a
//!   crate and places a tool would pick by itself are checked too.
//! - [`failed`]: whether a result that came back as JSON is a failure.
//!
//! The lock is about files the caller names or reaches. DJCraft's own library, settings and stem
//! cache stay in use, and it does not limit devices or network addresses. A hard link is a second
//! name of the same file and cannot be told from the first, so whoever may create one inside an
//! allowed folder decides what it shows. An import says whether the files it lists exist.

use craft_biz::confine::{lexical_safety_check, Confinement};
use djcraft_core::ipc::{IpcRequest, SetScript};
use djcraft_core::{is_plex_track, Command, CrateQuery, CrateStore};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn shown(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A path that may not exist yet: its nearest existing folder decides.
fn check_target(lock: &Confinement, path: &Path) -> Result<PathBuf, String> {
    let whole = shown(path);
    lexical_safety_check(&whole)?;
    if path.file_name().is_none() {
        return lock.check(&whole, false);
    }
    let mut missing = Vec::new();
    let mut at = path.to_path_buf();
    loop {
        let parent = match at.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        if parent.exists() {
            break;
        }
        // A `..` below a folder that does not exist cannot be resolved, so it is not guessed.
        let Some(Component::Normal(name)) = at.components().next_back() else {
            return Err(format!("refused: {whole} cannot be resolved"));
        };
        missing.push(name.to_os_string());
        at = parent;
    }
    if at.file_name().is_none() {
        return Err(format!("refused: {whole} cannot be resolved"));
    }
    let mut resolved = lock.check(&shown(&at), true)?;
    for name in missing.iter().rev() {
        resolved.push(name);
    }
    Ok(resolved)
}

/// Check one call against the folder lock. Returns the arguments with their paths resolved.
///
/// # Errors
/// When a path leaves the allowed folders, an argument is not in the tool's schema, or the call
/// would reach files outside them through a set file, a crate or a link.
pub fn lock(
    lock: &Confinement,
    tool: &str,
    args: &Value,
    schema: Option<&Value>,
) -> Result<Value, String> {
    if lock.0.is_none() {
        return Ok(args.clone());
    }
    let known = schema.and_then(|s| s["properties"].as_object());
    for key in args.as_object().into_iter().flat_map(|o| o.keys()) {
        if !known.is_some_and(|k| k.contains_key(key)) {
            return Err(format!(
                "{tool} has no argument `{key}`; while this server is locked to folders, unknown arguments are refused"
            ));
        }
    }

    let args = &check_given(tool, args, schema)?;

    let mut out = args.clone();
    if let Some(raw) = text(args, "path") {
        // A track on the user's Plex server is no file; the core takes only its exact form.
        let on_server = tool == "djcraft_load_file" && is_plex_track(raw);
        out["path"] = json!(if on_server {
            raw.to_string()
        } else {
            shown(&lock.check(raw, false)?)
        });
    }
    // The library knows a track by the spelling it was added with, so that is kept.
    if let Some(raw) = text(args, "track_path") {
        let only_looked_up = matches!(tool, "djcraft_crate_cues" | "djcraft_crate_set_cue")
            && (is_plex_track(raw) || raw.starts_with("demo://"));
        if !only_looked_up {
            lock.check(raw, tool == "djcraft_crate_id3_write")?;
        }
        out["track_path"] = json!(raw);
    }
    if let Some(raw) = text(args, "folder") {
        lock.check(raw, false)?;
        check_links(lock, Path::new(raw))?;
        out["folder"] = json!(raw);
    }
    for key in ["dest", "save_path"] {
        if let Some(raw) = text(args, key) {
            out[key] = json!(shown(&check_target(lock, Path::new(raw))?));
        }
    }

    match tool {
        "djcraft_analyze_dettato" => {
            if let Some(audio) = text(args, "audio_path") {
                let (audio, folder) = check_dettato(lock, audio, text(args, "output_dir"))?;
                out["audio_path"] = json!(audio);
                out["output_dir"] = json!(folder);
            }
        }
        "djcraft_dispatch" => {
            // Not a command DJCraft knows: the call itself says so.
            if let Ok(command) = serde_json::from_value(args["command"].clone()) {
                out["command"] = json!(check_command(lock, command)?);
            }
        }
        "djcraft_run_set" | "djcraft_set_playback" => {
            if let Some(file) = text(&out, "path") {
                check_set(lock, Path::new(file))?;
            }
        }
        "djcraft_crate_import" => {
            if let Some(place) = text(&out, "path").map(PathBuf::from) {
                check_links(lock, &place)?;
                if text(args, "format") == Some("rekordbox-usb") {
                    // The analysis files are looked up from the device root, above this place.
                    if let Some(device) = djcraft_core::rekordbox_export_root(&place) {
                        lock.check(&shown(&device), false)?;
                        check_links(lock, &device)?;
                    }
                }
            }
        }
        // The same defaults as the calls themselves: the whole library, or crate 0.
        "djcraft_crate_analyze" => {
            check_crate(lock, args.get("crate_id").and_then(Value::as_i64), false)?;
        }
        "djcraft_crate_id3_batch_read" | "djcraft_crate_id3_batch_write" => {
            let id = args.get("crate_id").and_then(Value::as_i64).unwrap_or(0);
            check_crate(lock, Some(id), false)?;
        }
        "djcraft_room2" => {
            if let Some(id) = args.get("crate_id").and_then(Value::as_i64) {
                check_crate(lock, Some(id), true)?;
            }
        }
        _ => {}
    }
    Ok(out)
}

/// Arguments that name a file or folder.
const PLACES: [&str; 7] = [
    "path",
    "track_path",
    "folder",
    "dest",
    "save_path",
    "audio_path",
    "output_dir",
];

/// A place that is missing, blank or no text would be replaced by one the tool picks itself,
/// often the folder the server happens to run in. A blank one that may be left out is left out.
fn check_given(tool: &str, args: &Value, schema: Option<&Value>) -> Result<Value, String> {
    let mut out = args.clone();
    let required = schema.and_then(|s| s["required"].as_array());
    for key in PLACES {
        let needed = required.is_some_and(|all| all.iter().any(|k| k == key));
        let left_out = args
            .get(key)
            .is_none_or(|v| v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty()));
        if (left_out && needed) || (!left_out && text(args, key).is_none()) {
            return Err(format!(
                "refused: {tool} needs `{key}` as text while this server is locked to folders"
            ));
        }
        if left_out {
            if let Some(given) = out.as_object_mut() {
                given.remove(key);
            }
        }
    }
    Ok(out)
}

/// The recording and the folder for its MIDI files. The folder is named even when the caller
/// left it out: otherwise it would be picked next to the recording, unchecked.
fn check_dettato(
    lock: &Confinement,
    audio: &str,
    folder: Option<&str>,
) -> Result<(String, String), String> {
    let audio = lock.check(audio, false)?;
    let folder = match folder {
        Some(folder) => PathBuf::from(folder),
        None => audio
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("dettato_out"),
    };
    let folder = check_target(lock, &folder)?;
    check_links(lock, &folder)?;
    Ok((shown(&audio), shown(&folder)))
}

/// The one command that names files; the others work on decks and settings.
fn check_command(lock: &Confinement, command: Command) -> Result<Command, String> {
    match command {
        Command::AnalyzeTrackDettato {
            audio_path,
            output_dir,
            device,
        } => {
            let folder = output_dir.as_deref().map(str::trim);
            let (audio, folder) =
                check_dettato(lock, audio_path.trim(), folder.filter(|s| !s.is_empty()))?;
            Ok(Command::AnalyzeTrackDettato {
                audio_path: audio,
                output_dir: Some(folder),
                device,
            })
        }
        other => Ok(other),
    }
}

/// The files a set file names. They are opened by the DJCraft window as they are written there,
/// so a path that depends on the folder the window runs in is refused.
fn check_set(lock: &Confinement, file: &Path) -> Result<(), String> {
    let raw = std::fs::read_to_string(file).map_err(|e| format!("Read set script failed: {e}"))?;
    let set: SetScript =
        serde_json::from_str(&raw).map_err(|e| format!("Parse set script failed: {e}"))?;
    let whole = |path: &str| {
        if Path::new(path).is_absolute() {
            return Ok(());
        }
        Err(format!(
            "refused: `{path}` in the set is not a full path, and this server is locked to folders"
        ))
    };
    for step in set.steps {
        match step.request {
            IpcRequest::LoadFile { path, .. } if is_plex_track(&path) => {}
            IpcRequest::LoadFile { path, .. } => {
                whole(&path)?;
                lock.check(&path, false)?;
            }
            IpcRequest::LoadVideo { path, .. } => {
                whole(&path)?;
                check_film(&lock.check(&path, false)?)?;
            }
            IpcRequest::MacroControl {
                save_path: Some(path),
                ..
            } => {
                whole(&path)?;
                check_target(lock, Path::new(&path))?;
            }
            IpcRequest::SetPlayback { path: Some(_), .. } => {
                return Err(
                    "refused: a set that starts another set file, while this server is locked to folders"
                        .to_string(),
                );
            }
            IpcRequest::Command {
                command:
                    Command::AnalyzeTrackDettato {
                        audio_path,
                        output_dir,
                        ..
                    },
            } => {
                whole(&audio_path)?;
                if let Some(folder) = &output_dir {
                    whole(folder)?;
                }
                // Without a folder the window takes the one next to the recording as it is
                // spelled here, which is another one when the recording is a link.
                let beside = Path::new(&audio_path)
                    .parent()
                    .map(|p| shown(&p.join("dettato_out")));
                check_dettato(
                    lock,
                    &audio_path,
                    output_dir.as_deref().or(beside.as_deref()),
                )?;
            }
            IpcRequest::Room2Control {
                crate_id: Some(id), ..
            } => check_crate(lock, Some(id), true)?,
            _ => {}
        }
    }
    Ok(())
}

/// The player goes by the content of a file and also opens playlists, which name further files.
/// So the file has to start like one of the usual films.
fn check_film(file: &Path) -> Result<(), String> {
    let mut start = Vec::new();
    std::fs::File::open(file)
        .and_then(|f| f.take(200).read_to_end(&mut start))
        .map_err(|e| format!("{}: {e}", file.display()))?;
    let at = |place: usize, sign: &[u8]| start.get(place..).is_some_and(|s| s.starts_with(sign));
    let signs: [&[u8]; 9] = [
        b"\x1a\x45\xdf\xa3", // mkv, webm
        b"\x30\x26\xb2\x75", // wmv
        b"\x00\x00\x01\xba", // mpg
        b"\x00\x00\x01\xb3", // mpg, picture only
        b"FLV\x01",
        b"OggS",
        b"GIF87a",
        b"GIF89a",
        b"YUV4MPEG2 ",
    ];
    let boxes: [&[u8]; 6] = [b"ftyp", b"moov", b"mdat", b"wide", b"free", b"skip"];
    // A playlist in XML can carry these marks in a comment, but no zero byte before its text.
    let zero = start.iter().take(16).any(|byte| *byte == 0);
    if signs.iter().any(|sign| at(0, sign))
        || (at(0, b"\0") && boxes.iter().any(|name| at(4, name)))
        || (at(0, b"RIFF") && at(8, b"AVI "))
        // Transport streams repeat their mark, with or without a time in front (m2ts).
        || (zero && at(0, b"G") && at(188, b"G"))
        || (zero && at(4, b"G") && at(196, b"G"))
    {
        return Ok(());
    }
    Err(format!(
        "refused: {} is not a film; it could name files outside the allowed folders",
        file.display()
    ))
}

/// The tracks of a crate (of the whole library without one) that would be opened. `elsewhere`:
/// by the DJCraft window, which runs in another folder.
fn check_crate(lock: &Confinement, crate_id: Option<i64>, elsewhere: bool) -> Result<(), String> {
    let tracks = CrateStore::open_default()
        .and_then(|store| {
            store.query_tracks(&CrateQuery {
                crate_id,
                ..CrateQuery::default()
            })
        })
        .map_err(|e| e.to_string())?;
    let outside = |path: &str| {
        let file = Path::new(path);
        if is_plex_track(path) || path.starts_with("demo://") {
            return false;
        }
        if elsewhere && !file.is_absolute() {
            return true;
        }
        // A network path is not even looked for. Another track that is not there, such as a web
        // address, is skipped by the tools.
        let slash = |c: char| matches!(c, '/' | '\\');
        let network = path.starts_with(slash) && path[1..].starts_with(slash);
        network || (file.is_file() && lock.check(path, false).is_err())
    };
    let count = tracks.iter().filter(|t| outside(&t.path)).count();
    if count == 0 {
        return Ok(());
    }
    Err(format!(
        "refused: {count} of {} tracks are outside the allowed folders",
        tracks.len()
    ))
}

/// Most entries looked at in one folder tree before giving up.
const MAX_ENTRIES: usize = 200_000;

/// Refuse a folder tree with a link that leads out of the allowed folders.
fn check_links(lock: &Confinement, folder: &Path) -> Result<(), String> {
    let mut open = vec![folder.to_path_buf()];
    let mut followed = HashSet::new();
    let mut seen = 0_usize;
    while let Some(dir) = open.pop() {
        // Not a folder, not there yet, or not readable: then nothing can be reached through it.
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                return Err(format!(
                    "refused: {} holds too many files to check for links; name a smaller folder",
                    folder.display()
                ));
            }
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if is_link(&meta) {
                // A link to nowhere is refused too: writing through it would create its target.
                let target = lock
                    .check(&shown(&path), false)
                    .map_err(|e| format!("{} is a link: {e}", path.display()))?;
                // There may be further links behind it, also back to where it came from.
                if target.is_dir() && followed.insert(target.clone()) {
                    open.push(target);
                }
            } else if meta.is_dir() {
                open.push(path);
            }
        }
    }
    Ok(())
}

fn is_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Junctions are reparse points, not symlinks. Files kept in the cloud are too; they
        // resolve to themselves and pass.
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

/// Whether a result means the call did not do what it was asked.
#[must_use]
pub fn failed(tool: &str, value: &Value) -> bool {
    match tool {
        // One entry for each request sent to the window.
        "djcraft_deck_control" | "djcraft_mixer_control" => value["results"]
            .as_array()
            .is_some_and(|all| all.iter().any(|r| r.get("error").is_some())),
        "djcraft_dispatch" => value["ok"] == false,
        "djcraft_crate_analyze"
        | "djcraft_crate_id3_batch_read"
        | "djcraft_crate_id3_batch_write" => value["failed"].as_u64().is_some_and(|n| n > 0),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_with_details_is_a_failure() {
        let deck = |results: Value| failed("djcraft_deck_control", &json!({"results": results}));
        assert!(deck(json!([{"ok": true}, {"error": "not running"}])));
        // The window can refuse without a reason.
        assert!(deck(json!([{"error": null}])));
        assert!(!deck(json!([{"ok": true}])));
        assert!(failed(
            "djcraft_crate_id3_batch_write",
            &json!({"tracks_updated": 3, "failed": 1})
        ));
        assert!(!failed(
            "djcraft_crate_id3_batch_write",
            &json!({"tracks_updated": 3, "failed": 0})
        ));
        assert!(failed("djcraft_dispatch", &json!({"ok": false})));
        assert!(!failed("djcraft_dispatch", &json!({"ok": true})));
        assert!(!failed("djcraft_mixxxxx_ping", &json!({"ok": false})));
    }
}
