//! Execution dispatch for all non-dashboard DJCraft MCP tools.
//!
//! Routes local tools through `DjOrchestrator::dispatch`, `CrateStore`, `AppConfig`,
//! `MidiControllerManager`, `djcraft-audio`, and `djcraft-stems`, and routes live GUI
//! remote-control tools through `djcraft-core::ipc` (`%LOCALAPPDATA%\djcraft\live.port`).

use std::path::Path;
use std::time::Duration;

use djcraft_audio::output::AudioOutput;
use djcraft_audio::{list_input_devices, DeckId, DvsCarrier, DvsInputStream};
use djcraft_core::{
    ipc::{parse_deck, run_set_script, send_ipc_request, IpcRequest, SetScript},
    AppConfig, Command, ControllerProfileId, CrateStore, DjOrchestrator, LinkEngine,
    MidiControllerManager, MixxxxxVideoControls,
};
use serde_json::{json, Value};

fn ipc_call(req: &IpcRequest) -> Result<Value, String> {
    match send_ipc_request(req) {
        Ok(r) if r.ok => Ok(r.data),
        Ok(r) => Err(r.error.unwrap_or_else(|| "IPC error".to_string())),
        Err(e) => Err(e),
    }
}

fn ipc_push(results: &mut Vec<Value>, req: &IpcRequest) {
    match send_ipc_request(req) {
        Ok(r) if r.ok => results.push(r.data),
        Ok(r) => results.push(json!({ "error": r.error })),
        Err(e) => results.push(json!({ "error": e })),
    }
}

/// Execute one DJCraft MCP tool (excluding `djcraft_dashboard`, handled by `mcp_app`).
pub fn dispatch_tool(orch: &mut DjOrchestrator, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "djcraft_status" => orch
            .dispatch(Command::Status)
            .map(|out| out.data)
            .map_err(|e| e.to_string()),
        "djcraft_plan_transition" => orch
            .dispatch(Command::PlanTransition)
            .map(|out| out.data)
            .map_err(|e| e.to_string()),
        "djcraft_camelot_check" => {
            let key_a = args.get("key_a").and_then(Value::as_str).unwrap_or("");
            let key_b = args.get("key_b").and_then(Value::as_str).unwrap_or("");
            if key_a.trim().is_empty() || key_b.trim().is_empty() {
                return Err("key_a and key_b are required".into());
            }
            orch.dispatch(Command::CheckCamelot {
                key_a: key_a.to_string(),
                key_b: key_b.to_string(),
            })
            .map(|out| out.data)
            .map_err(|e| e.to_string())
        }
        "djcraft_commands" => {
            Ok(serde_json::to_value(Command::catalog()).unwrap_or_else(|_| json!([])))
        }
        "djcraft_analyze_dettato" => {
            let audio_path = args.get("audio_path").and_then(Value::as_str).unwrap_or("");
            if audio_path.trim().is_empty() {
                return Err("audio_path is required".into());
            }
            let output_dir = args
                .get("output_dir")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let device = args
                .get("device")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            orch.dispatch(Command::AnalyzeTrackDettato {
                audio_path: audio_path.to_string(),
                output_dir,
                device,
            })
            .map(|out| out.data)
            .map_err(|e| e.to_string())
        }
        "djcraft_mixxxxx_ping" => orch
            .dispatch(Command::MixxxxxPing {
                timeout_ms: Some(250),
            })
            .map(|out| out.data)
            .map_err(|e| e.to_string()),
        "djcraft_mixxxxx_video" => dispatch_mixxxxx_video(orch, args),
        "djcraft_crates_list" => {
            let store = CrateStore::open_default().map_err(|e| e.to_string())?;
            let _ = store.seed_demo_if_empty();
            let list = store.list_crates().map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(list).unwrap_or_else(|_| json!([])))
        }
        "djcraft_crate_import" => dispatch_crate_import(args),
        "djcraft_crate_export" => dispatch_crate_export(args),
        "djcraft_crate_analyze" => {
            let crate_id = args.get("crate_id").and_then(Value::as_i64);
            let store = CrateStore::open_default().map_err(|e| e.to_string())?;
            let rep = store
                .analyze_crate_parallel(crate_id)
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(rep).unwrap_or_else(|_| json!({})))
        }
        "djcraft_analyze_audio" => {
            let path = args.get("path").and_then(Value::as_str).unwrap_or("");
            let decoded = djcraft_audio::dsp::decode_audio_file(Path::new(path))?;
            let analysis = djcraft_audio::analyze_track_full(&decoded);
            Ok(serde_json::to_value(analysis).unwrap_or_else(|_| json!({})))
        }
        "djcraft_stems_separate" => {
            let path = args.get("path").and_then(Value::as_str).unwrap_or("");
            let quality = args
                .get("quality")
                .and_then(Value::as_str)
                .unwrap_or("high");
            let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
            if path.trim().is_empty() {
                return Err("path is required".into());
            }
            djcraft_stems::ops::parse_quality(quality)
                .and_then(|q| {
                    djcraft_stems::ops::separate_file(Path::new(path), q, force, &mut |_| true)
                })
                .map_err(|e| format!("{e:#}"))
        }
        "djcraft_stems_status" => {
            let path = args.get("path").and_then(Value::as_str).unwrap_or("");
            djcraft_stems::ops::stems_status(Path::new(path)).map_err(|e| format!("{e:#}"))
        }
        "djcraft_models_status" => Ok(djcraft_stems::ops::models_status()),
        "djcraft_midi_led_ports" => {
            let ports = djcraft_core::list_midi_output_ports();
            Ok(json!({ "output_ports": ports, "count": ports.len() }))
        }
        "djcraft_crate_smart_query" => dispatch_crate_smart_query(args),
        "djcraft_crate_duplicates" => {
            let store = CrateStore::open_default().map_err(|e| e.to_string())?;
            let groups = store.find_duplicates().map_err(|e| e.to_string())?;
            Ok(json!({ "duplicate_groups": groups.len(), "groups": groups }))
        }
        "djcraft_setlist_history" => {
            let sid = args.get("session_id").and_then(Value::as_str);
            let limit = usize::try_from(args.get("limit").and_then(Value::as_u64).unwrap_or(200))
                .unwrap_or(200);
            let store = CrateStore::open_default().map_err(|e| e.to_string())?;
            let entries = store
                .list_set_history(sid, limit)
                .map_err(|e| e.to_string())?;
            Ok(json!({ "count": entries.len(), "entries": entries }))
        }
        "djcraft_setlist_export" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("txt");
            let dest = args.get("dest").and_then(Value::as_str).unwrap_or("");
            let title = args
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("DJCraft Live Set");
            let sid = args.get("session_id").and_then(Value::as_str);
            let store = CrateStore::open_default().map_err(|e| e.to_string())?;
            let entries = store
                .list_set_history(sid, 500)
                .map_err(|e| e.to_string())?;
            let n = djcraft_core::export_setlist_file(&entries, fmt, title, Path::new(dest))
                .map_err(|e| e.to_string())?;
            Ok(json!({ "format": fmt, "dest": dest, "exported_entries": n }))
        }
        "djcraft_audio_list" => Ok(json!({
            "outputs": AudioOutput::list_output_devices(),
            "inputs": list_input_devices()
        })),
        "djcraft_config_show" => {
            Ok(serde_json::to_value(AppConfig::load()).unwrap_or_else(|_| json!({})))
        }
        "djcraft_config_set" => {
            let key = args.get("key").and_then(Value::as_str).unwrap_or("");
            let value = args.get("value").and_then(Value::as_str).unwrap_or("");
            let mut cfg = AppConfig::load();
            let msg = cfg.set_key(key, value)?;
            let path = cfg.save()?;
            Ok(json!({ "updated": msg, "path": path }))
        }
        "djcraft_config_reset" => {
            let cfg = AppConfig::default();
            let path = cfg.save()?;
            Ok(json!({ "reset": true, "path": path }))
        }
        "djcraft_midi_list" => {
            let ports = MidiControllerManager::list_input_ports();
            let items: Vec<_> = ports
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let prof = ControllerProfileId::auto_detect_from_port_name(p);
                    json!({
                        "index": i,
                        "port": p,
                        "detected_profile": prof.label()
                    })
                })
                .collect();
            Ok(json!(items))
        }
        "djcraft_midi_connect" => dispatch_midi_connect(args),
        "djcraft_midi_profile" => dispatch_midi_profile(args),
        "djcraft_midi_import_xml" => {
            let path = args.get("path").and_then(Value::as_str).unwrap_or("");
            let mut mgr = MidiControllerManager::new();
            let count = mgr
                .import_xml_mapper_file(Path::new(path))
                .map_err(|e| e.to_string())?;
            Ok(json!({
                "imported_rules": count,
                "profile": mgr.active_profile.label()
            }))
        }
        "djcraft_midi_rules" => {
            let mgr = MidiControllerManager::new();
            Ok(serde_json::to_value(&mgr.rules).unwrap_or_else(|_| json!([])))
        }
        "djcraft_crate_create" => {
            let name = args.get("name").and_then(Value::as_str).unwrap_or("");
            let parent_id = args.get("parent_id").and_then(Value::as_i64);
            let store = CrateStore::open_default().map_err(|e| e.to_string())?;
            let crate_id = store
                .create_subcrate(parent_id, name)
                .map_err(|e| e.to_string())?;
            Ok(json!({
                "crate_id": crate_id,
                "name": name,
                "parent_id": parent_id
            }))
        }
        "djcraft_crate_scan" => {
            let folder = args.get("folder").and_then(Value::as_str).unwrap_or("");
            let crate_id = args.get("crate_id").and_then(Value::as_i64);
            let store = CrateStore::open_default().map_err(|e| e.to_string())?;
            let cid = match crate_id {
                Some(id) => id,
                None => store.ensure_crate_path(folder).map_err(|e| e.to_string())?,
            };
            let cnt = store
                .scan_audio_folder(cid, Path::new(folder))
                .map_err(|e| e.to_string())?;
            Ok(json!({
                "crate_id": cid,
                "folder": folder,
                "imported_tracks": cnt
            }))
        }
        "djcraft_crate_cues" => {
            let track_path = args.get("track_path").and_then(Value::as_str).unwrap_or("");
            let store = CrateStore::open_default().map_err(|e| e.to_string())?;
            let cues = store
                .get_track_hot_cues(track_path)
                .map_err(|e| e.to_string())?;
            Ok(json!({
                "track_path": track_path,
                "hot_cues": cues
            }))
        }
        "djcraft_crate_set_cue" => dispatch_crate_set_cue(args),
        "djcraft_crate_id3_read" => dispatch_crate_id3_read(args),
        "djcraft_crate_id3_write" => dispatch_crate_id3_write(args),
        "djcraft_crate_id3_batch_read" => {
            let crate_id = args.get("crate_id").and_then(Value::as_i64).unwrap_or(0);
            let store = CrateStore::open_default().map_err(|e| e.to_string())?;
            let summary = store
                .batch_read_id3_cues_for_crate(crate_id)
                .map_err(|e| e.to_string())?;
            Ok(json!(summary))
        }
        "djcraft_crate_id3_batch_write" => {
            let crate_id = args.get("crate_id").and_then(Value::as_i64).unwrap_or(0);
            let store = CrateStore::open_default().map_err(|e| e.to_string())?;
            let summary = store
                .batch_write_id3_cues_for_crate(crate_id)
                .map_err(|e| e.to_string())?;
            Ok(json!(summary))
        }
        "djcraft_dvs_probe" => {
            let device = args.get("device").and_then(Value::as_str);
            let carrier = args.get("carrier").and_then(Value::as_str).unwrap_or("1k");
            let ms = args.get("ms").and_then(Value::as_u64).unwrap_or(400);
            let c = if carrier.trim().eq_ignore_ascii_case("2k") {
                DvsCarrier::Control2kHz
            } else {
                DvsCarrier::Control1kHz
            };
            let stream = DvsInputStream::start(device, c)?;
            std::thread::sleep(Duration::from_millis(ms.clamp(50, 5000)));
            let tel = stream.telemetry();
            Ok(serde_json::to_value(tel).unwrap_or_else(|_| json!({})))
        }
        "djcraft_link_probe" => {
            let bpm = args.get("bpm").and_then(Value::as_f64).unwrap_or(126.0);
            let ms = args.get("ms").and_then(Value::as_u64).unwrap_or(600);
            let mut link = LinkEngine::new(bpm);
            link.set_enabled(true);
            let steps = (ms.clamp(100, 5000) / 50).max(1);
            for _ in 0..steps {
                let _ = link.tick(0.05);
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(json!({
                "bpm": link.bpm,
                "beat_phase": link.beat_phase,
                "peers": link.peer_count()
            }))
        }
        "djcraft_live_status" => ipc_call(&IpcRequest::LiveStatus),
        "djcraft_dispatch" => {
            let cmd_val = args.get("command").cloned().unwrap_or(Value::Null);
            let command = serde_json::from_value::<Command>(cmd_val)
                .map_err(|e| format!("Invalid Command JSON: {e}"))?;
            ipc_call(&IpcRequest::Command { command })
        }
        "djcraft_load_file" => {
            let deck_str = args.get("deck").and_then(Value::as_str).unwrap_or("");
            let path = args.get("path").and_then(Value::as_str).unwrap_or("");
            let deck = parse_deck(deck_str)?;
            ipc_call(&IpcRequest::LoadFile {
                deck,
                path: path.to_string(),
            })
        }
        "djcraft_deck_control" => dispatch_deck_control(args),
        "djcraft_mixer_control" => dispatch_mixer_control(args),
        "djcraft_run_set" => {
            let path = args.get("path").and_then(Value::as_str).unwrap_or("");
            let speed = args.get("speed").and_then(Value::as_f64).unwrap_or(1.0);
            let raw = std::fs::read_to_string(path)
                .map_err(|e| format!("Read set script failed: {e}"))?;
            let script = serde_json::from_str::<SetScript>(&raw)
                .map_err(|e| format!("Parse set script failed: {e}"))?;
            run_set_script(&script, speed)
        }
        "djcraft_macro_record" => {
            let action = args
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("status")
                .to_string();
            let save_path = args
                .get("save_path")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            ipc_call(&IpcRequest::MacroControl { action, save_path })
        }
        "djcraft_set_playback" => {
            let action = args
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("status")
                .to_string();
            let path = args
                .get("path")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let speed = args.get("speed").and_then(Value::as_f64);
            ipc_call(&IpcRequest::SetPlayback {
                action,
                path,
                speed,
            })
        }
        "djcraft_room2" => {
            let action = args
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("status")
                .to_string();
            let device = args
                .get("device")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let crate_id = args.get("crate_id").and_then(Value::as_i64);
            let volume = args.get("volume").and_then(Value::as_f64).map(|v| v as f32);
            let shuffle = args.get("shuffle").and_then(Value::as_bool);
            ipc_call(&IpcRequest::Room2Control {
                action,
                device,
                crate_id,
                volume,
                shuffle,
            })
        }
        "djcraft_lighting" => dispatch_lighting(args),
        _ => Err(format!("Unknown tool: {name}")),
    }
}

fn dispatch_mixxxxx_video(orch: &mut DjOrchestrator, args: &Value) -> Result<Value, String> {
    let deck_num = args.get("deck").and_then(Value::as_u64).unwrap_or(1);
    let deck = match deck_num {
        1 => DeckId::DeckA,
        2 => DeckId::DeckB,
        3 => DeckId::DeckC,
        4 => DeckId::DeckD,
        _ => return Err(format!("Invalid deck {deck_num}; expected 1..=4")),
    };
    let controls = MixxxxxVideoControls {
        enabled: args.get("enabled").and_then(Value::as_bool),
        fullscreen: args.get("fullscreen").and_then(Value::as_bool),
        brightness: args
            .get("brightness")
            .and_then(Value::as_f64)
            .map(|v| v as f32),
        contrast: args
            .get("contrast")
            .and_then(Value::as_f64)
            .map(|v| v as f32),
        saturation: args
            .get("saturation")
            .and_then(Value::as_f64)
            .map(|v| v as f32),
    };
    orch.dispatch(Command::MixxxxxVideo { deck, controls })
        .map(|out| out.data)
        .map_err(|e| e.to_string())
}

fn dispatch_crate_import(args: &Value) -> Result<Value, String> {
    let fmt = args.get("format").and_then(Value::as_str).unwrap_or("");
    let path = args.get("path").and_then(Value::as_str).unwrap_or("");
    let dry_run = args
        .get("dry_run")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let store = CrateStore::open_default().map_err(|e| e.to_string())?;
    if djcraft_core::LIBRARY_FORMATS.contains(&fmt) {
        let library =
            djcraft_core::read_library(fmt, Path::new(path)).map_err(|e| e.to_string())?;
        let outcome = store
            .apply_import(&library, djcraft_core::ImportOptions { dry_run })
            .map_err(|e| e.to_string())?;
        return Ok(json!({
            "summary": outcome.summary(),
            "outcome": outcome,
        }));
    }
    let res = match fmt {
        "serato" => store.import_serato_crate(Path::new(path)),
        "vdj" => store.import_vdj_file(Path::new(path)),
        "rekordbox" => djcraft_core::import_rekordbox_xml_file(&store, Path::new(path)),
        "traktor" => djcraft_core::import_traktor_nml_file(&store, Path::new(path)),
        _ => Err(djcraft_core::DjError::Deck(format!(
            "Unsupported format '{fmt}'. Expected serato, vdj, rekordbox, traktor, mixxx, vdj-db, serato-db, engine or rekordbox-usb."
        ))),
    };
    let sum = res.map_err(|e| e.to_string())?;
    Ok(serde_json::to_value(sum).unwrap_or_else(|_| json!({})))
}

fn dispatch_crate_export(args: &Value) -> Result<Value, String> {
    let fmt = args.get("format").and_then(Value::as_str).unwrap_or("");
    let crate_id = args.get("crate_id").and_then(Value::as_i64).unwrap_or(0);
    let dest = args.get("dest").and_then(Value::as_str).unwrap_or("");
    let store = CrateStore::open_default().map_err(|e| e.to_string())?;
    let res = match fmt {
        "serato" => store.export_serato_crate(crate_id, Path::new(dest)),
        "vdj" => store.export_vdj_file(crate_id, Path::new(dest)),
        "rekordbox" => djcraft_core::export_rekordbox_xml_file(
            &store,
            if crate_id > 0 { Some(crate_id) } else { None },
            Path::new(dest),
        ),
        "traktor" => djcraft_core::export_traktor_nml_file(
            &store,
            if crate_id > 0 { Some(crate_id) } else { None },
            "DJCraft Export",
            Path::new(dest),
        ),
        _ => Err(djcraft_core::DjError::Deck(format!(
            "Unsupported format '{fmt}'. Expected serato, vdj, rekordbox, or traktor."
        ))),
    };
    let cnt = res.map_err(|e| e.to_string())?;
    Ok(json!({
        "format": fmt,
        "crate_id": crate_id,
        "dest": dest,
        "exported_tracks": cnt
    }))
}

fn dispatch_crate_smart_query(args: &Value) -> Result<Value, String> {
    let rule = djcraft_core::SmartCrateRule {
        name: "MCP Smart Query".into(),
        min_bpm: args.get("min_bpm").and_then(Value::as_f64),
        max_bpm: args.get("max_bpm").and_then(Value::as_f64),
        camelot_key: args
            .get("camelot_key")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        harmonic_compatible: args
            .get("harmonic_compatible")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        genre_contains: args
            .get("genre_contains")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        min_rating: args.get("min_rating").and_then(Value::as_i64),
        text_contains: None,
    };
    let store = CrateStore::open_default().map_err(|e| e.to_string())?;
    let tracks = store.query_smart_crate(&rule).map_err(|e| e.to_string())?;
    Ok(json!({ "count": tracks.len(), "tracks": tracks }))
}

fn dispatch_midi_connect(args: &Value) -> Result<Value, String> {
    let ports = MidiControllerManager::list_input_ports();
    if ports.is_empty() {
        return Err("No MIDI input ports detected".into());
    }
    let idx = if let Some(q) = args.get("query").and_then(Value::as_str) {
        if let Ok(n) = q.trim().parse::<usize>() {
            if n < ports.len() {
                n
            } else {
                return Err(format!(
                    "MIDI port index {n} out of range (0..{})",
                    ports.len()
                ));
            }
        } else {
            let ql = q.to_lowercase();
            ports
                .iter()
                .position(|p| p.to_lowercase().contains(&ql))
                .ok_or_else(|| format!("No MIDI port matching '{q}' (available: {ports:?})"))?
        }
    } else {
        0
    };
    let mut mgr = MidiControllerManager::new();
    let port_name = mgr.connect_port(idx).map_err(|e| e.to_string())?;
    Ok(json!({
        "connected": true,
        "index": idx,
        "port": port_name,
        "profile": mgr.active_profile.label(),
        "rules_count": mgr.rules.len()
    }))
}

fn dispatch_midi_profile(args: &Value) -> Result<Value, String> {
    let profile = args.get("profile").and_then(Value::as_str).unwrap_or("");
    let id = match profile.trim().to_lowercase().as_str() {
        "reloop" | "reloop-ready" | "ready" => ControllerProfileId::ReloopReady,
        "rane-12" | "rane12" | "twelve" => ControllerProfileId::RaneTwelveMk2,
        "rane-72" | "rane72" | "seventy-two" => ControllerProfileId::RaneSeventyTwoMk2,
        "pioneer" | "ddj-flx4" | "flx4" => ControllerProfileId::PioneerDdjFlx4,
        "hercules" | "djcontrol" => ControllerProfileId::HerculesDjControl,
        "denon" | "sc6000" => ControllerProfileId::DenonSc6000,
        "numark" | "mixtrack" => ControllerProfileId::NumarkMixtrackProFx,
        "xone" | "xone-k2" | "k2" => ControllerProfileId::AllenHeathXoneK2,
        "custom" => ControllerProfileId::CustomLearn,
        other => {
            return Err(format!(
                "Unknown profile '{other}' (expected: reloop-ready, rane-12, rane-72, ddj-flx4, hercules, denon, numark, xone-k2, custom)"
            ));
        }
    };
    let mut mgr = MidiControllerManager::new();
    mgr.set_profile(id);
    Ok(json!({
        "profile": mgr.active_profile.label(),
        "rules_count": mgr.rules.len()
    }))
}

fn dispatch_crate_set_cue(args: &Value) -> Result<Value, String> {
    let track_path = args.get("track_path").and_then(Value::as_str).unwrap_or("");
    let raw_slot = args.get("slot").and_then(Value::as_u64).unwrap_or(0);
    let slot = usize::try_from(raw_slot).map_err(|_| format!("slot {raw_slot} out of range"))?;
    let value = args.get("value").and_then(Value::as_str).unwrap_or("");
    let pos: Option<f64> = if value.trim().eq_ignore_ascii_case("clear") {
        None
    } else {
        Some(
            value
                .trim()
                .parse::<f64>()
                .map_err(|_| format!("Invalid seconds '{value}' (or 'clear')"))?,
        )
    };
    let store = CrateStore::open_default().map_err(|e| e.to_string())?;
    store
        .set_track_hot_cue(track_path, slot, pos)
        .map_err(|e| e.to_string())?;
    let cues = store
        .get_track_hot_cues(track_path)
        .map_err(|e| e.to_string())?;
    Ok(json!({
        "track_path": track_path,
        "hot_cues": cues
    }))
}

fn dispatch_crate_id3_read(args: &Value) -> Result<Value, String> {
    let track_path = args.get("track_path").and_then(Value::as_str).unwrap_or("");
    let import = args.get("import").and_then(Value::as_bool).unwrap_or(false);
    let info =
        djcraft_core::read_id3_track_info(Path::new(track_path)).map_err(|e| e.to_string())?;
    let imported = if import {
        CrateStore::open_default()
            .and_then(|s| s.import_id3_into_track(track_path))
            .unwrap_or(0)
    } else {
        0
    };
    Ok(json!({
        "track_path": track_path,
        "title": info.title,
        "artist": info.artist,
        "genre": info.genre,
        "bpm": info.bpm,
        "musical_key": info.musical_key,
        "cue_count": info.cue_count,
        "cues": info.cues,
        "cue_metas": info.cue_metas,
        "imported_to_sqlite": imported
    }))
}

fn dispatch_crate_id3_write(args: &Value) -> Result<Value, String> {
    let track_path = args.get("track_path").and_then(Value::as_str).unwrap_or("");
    let store = CrateStore::open_default().map_err(|e| e.to_string())?;
    let cues = store
        .get_track_hot_cues(track_path)
        .map_err(|e| e.to_string())?;
    let metas = store
        .get_track_hot_cue_metas(track_path)
        .map_err(|e| e.to_string())?;
    let written = djcraft_core::write_id3_hot_cues(Path::new(track_path), &cues, &metas)
        .map_err(|e| e.to_string())?;
    Ok(json!({
        "track_path": track_path,
        "cues_written": written
    }))
}

fn dispatch_deck_control(args: &Value) -> Result<Value, String> {
    let deck_str = args.get("deck").and_then(Value::as_str).unwrap_or("");
    let deck = parse_deck(deck_str)?;
    let mut results = Vec::new();
    if let Some(action) = args.get("action").and_then(Value::as_str) {
        let cmd = match action {
            "play_pause" => Some(Command::PlayPause { deck }),
            "cue_return" => Some(Command::CueReturn { deck }),
            "stop_all" => Some(Command::StopAllDecks),
            "sync" => Some(Command::PhaseSyncBeatgrid),
            "pfl" => Some(Command::TogglePflCue { deck }),
            "keylock" => Some(Command::ToggleKeylock { deck }),
            "slip" => Some(Command::ToggleSlipMode { deck }),
            _ => None,
        };
        if let Some(command) = cmd {
            ipc_push(&mut results, &IpcRequest::Command { command });
        } else {
            results.push(json!({ "error": format!("Unknown action '{action}'") }));
        }
    }
    if let Some(vol) = args.get("volume").and_then(Value::as_f64) {
        ipc_push(
            &mut results,
            &IpcRequest::Command {
                command: Command::SetDeckVolume { deck, volume: vol },
            },
        );
    }
    if let Some(pct) = args.get("pitch_bend").and_then(Value::as_f64) {
        ipc_push(
            &mut results,
            &IpcRequest::Command {
                command: Command::SetPitchBend { deck, pct },
            },
        );
    }
    Ok(json!({ "results": results }))
}

fn dispatch_mixer_control(args: &Value) -> Result<Value, String> {
    let mut results = Vec::new();
    if let Some(xf) = args.get("crossfader").and_then(Value::as_f64) {
        ipc_push(
            &mut results,
            &IpcRequest::Command {
                command: Command::SetCrossfader { value: xf },
            },
        );
    }
    if let Some(mv) = args.get("master_volume").and_then(Value::as_f64) {
        ipc_push(
            &mut results,
            &IpcRequest::Command {
                command: Command::SetMasterVolume { volume: mv },
            },
        );
    }
    if args.get("mute").and_then(Value::as_bool) == Some(true) {
        ipc_push(
            &mut results,
            &IpcRequest::Command {
                command: Command::ToggleMasterMute,
            },
        );
    }
    Ok(json!({ "results": results }))
}

fn dispatch_lighting(args: &Value) -> Result<Value, String> {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("status")
        .to_string();
    let enabled = args.get("enabled").and_then(Value::as_bool);
    let protocol = args
        .get("protocol")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let target_ip = args
        .get("target_ip")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let universe = match args.get("universe") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let raw = v
                .as_u64()
                .ok_or_else(|| "universe must be an integer 0..=255".to_string())?;
            let u = u16::try_from(raw)
                .ok()
                .filter(|&u| u <= 255)
                .ok_or_else(|| format!("universe {raw} out of range 0..=255"))?;
            Some(u)
        }
    };
    let mode = args
        .get("mode")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let dimmer = args.get("dimmer").and_then(Value::as_f64).map(|v| v as f32);
    let strobe = args.get("strobe").and_then(Value::as_bool);
    ipc_call(&IpcRequest::LightingControl {
        action,
        enabled,
        protocol,
        target_ip,
        universe,
        mode,
        dimmer,
        strobe,
    })
}
