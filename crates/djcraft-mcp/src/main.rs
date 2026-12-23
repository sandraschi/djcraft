#![forbid(unsafe_code)]
#![recursion_limit = "256"]
//! DJCraft MCP Server (stdio, MCP 2026-07-28).
//!
//! Line-delimited JSON-RPC: stdout is 100% pure JSON-RPC, every diagnostic
//! goes to stderr. All tools dispatch through `DjOrchestrator::dispatch`.

use std::io::{BufRead, Write};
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

mod mcp_app;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Newest MCP revision this server speaks.
const PROTOCOL_VERSION: &str = "2026-07-28";
/// Revisions this server can answer in. On `initialize` the client's requested version is
/// echoed when listed, else [`PROTOCOL_VERSION`] (MCP version negotiation, as in devcraft).
/// Claude Code rejected a fixed 2026-07-28 reply ("protocol version is not supported"), BUG-098.
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &[
    PROTOCOL_VERSION,
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];

fn negotiate_protocol(params: Option<&serde_json::Value>) -> &'static str {
    let asked = params
        .and_then(|p| p.get("protocolVersion"))
        .and_then(serde_json::Value::as_str);
    SUPPORTED_PROTOCOL_VERSIONS
        .iter()
        .copied()
        .find(|v| Some(*v) == asked)
        .unwrap_or(PROTOCOL_VERSION)
}

fn main() {
    eprintln!("[djcraft-mcp] Starting MCP stdio loop");
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut orch = DjOrchestrator::new();

    for line in stdin.lock().lines() {
        let raw = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }

        let parsed: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {e}") }
                });
                let _ = writeln!(stdout, "{err_resp}");
                let _ = stdout.flush();
                continue;
            }
        };

        if parsed.get("id").is_none() {
            continue;
        }

        let id = parsed.get("id").cloned().unwrap_or(Value::Null);
        let method = parsed.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let params = parsed.get("params").cloned().unwrap_or_else(|| json!({}));

        let response = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": negotiate_protocol(parsed.get("params")),
                    "capabilities": {
                        "tools": {},
                        "resources": { "listChanged": false }
                    },
                    "serverInfo": { "name": "djcraft", "version": VERSION }
                }
            }),
            "resources/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": mcp_app::resources_list()
            }),
            "resources/read" => {
                let uri = params.get("uri").and_then(|u| u.as_str()).unwrap_or("");
                match mcp_app::resource_read(uri) {
                    Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                    Err((code, message)) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": code, "message": message }
                    }),
                }
            }
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "tools": [
                        mcp_app::tool_spec(),
                        {
                            "name": "djcraft_status",
                            "description": "Inspect 4-deck states, loaded tracks, crossfader, and dettato sidecar readiness.",
                            "inputSchema": { "type": "object", "properties": {} }
                        },
                        {
                            "name": "djcraft_plan_transition",
                            "description": "Plan harmonic transition between Deck A and Deck B (BPM delta, Camelot compatibility, bars, EQ strategy).",
                            "inputSchema": { "type": "object", "properties": {} }
                        },
                        {
                            "name": "djcraft_camelot_check",
                            "description": "Query Camelot wheel harmonic compatibility between two musical keys (e.g. 8A, 9A).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "key_a": { "type": "string" },
                                    "key_b": { "type": "string" }
                                },
                                "required": ["key_a", "key_b"]
                            }
                        },
                        {
                            "name": "djcraft_commands",
                            "description": "List all commands registered on the DJCraft L1 Command::dispatch bus.",
                            "inputSchema": { "type": "object", "properties": {} }
                        },
                        {
                            "name": "djcraft_analyze_dettato",
                            "description": "Run local dettato audio-to-MIDI offline track analysis (tuning_cents, instrument tracks, drum hits).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "audio_path": { "type": "string" },
                                    "output_dir": { "type": "string" },
                                    "device": { "type": "string", "enum": ["auto", "cuda", "cpu"] }
                                },
                                "required": ["audio_path"]
                            }
                        },
                        {
                            "name": "djcraft_mixxxxx_ping",
                            "description": "Ping the Mixxxxx video-extended Mixxx OSC bridge on UDP 11119 and report local mixxx.exe presence.",
                            "inputSchema": { "type": "object", "properties": {} }
                        },
                        {
                            "name": "djcraft_mixxxxx_video",
                            "description": "Send video OSC controls (/deck/[N]/video_*) to Mixxxxx for deck 1-4.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "deck": { "type": "integer", "minimum": 1, "maximum": 4 },
                                    "enabled": { "type": "boolean" },
                                    "fullscreen": { "type": "boolean" },
                                    "brightness": { "type": "number" },
                                    "contrast": { "type": "number" },
                                    "saturation": { "type": "number" }
                                },
                                "required": ["deck"]
                            }
                        },
                        {
                            "name": "djcraft_crates_list",
                            "description": "List all persistent SQLite crates and subcrates in DJCraft.",
                            "inputSchema": { "type": "object", "properties": {} }
                        },
                        {
                            "name": "djcraft_crate_import",
                            "description": "Import into DJCraft. Playlist files: Serato DJ (.crate), VirtualDJ (.vdjfolder / .m3u / .m3u8), Rekordbox XML (rekordbox.xml), Traktor Pro 4 (collection.nml). Whole libraries with tempo, key and cues: mixxx (mixxxdb.sqlite), vdj-db (database.xml), serato-db (database V2), engine (the Engine Library folder), rekordbox-usb (a drive prepared for club players, or its PIONEER/rekordbox/export.pdb). dry_run reports what a whole-library import would do without writing.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "format": { "type": "string", "enum": ["serato", "vdj", "rekordbox", "traktor", "mixxx", "vdj-db", "serato-db", "engine", "rekordbox-usb"] },
                                    "path": { "type": "string" },
                                    "dry_run": { "type": "boolean" }
                                },
                                "required": ["format", "path"]
                            }
                        },
                        {
                            "name": "djcraft_crate_export",
                            "description": "Export a DJCraft crate by id to Serato DJ (.crate), VirtualDJ (.vdjfolder / .m3u8), Rekordbox XML (rekordbox.xml), or Traktor Pro 4 (collection.nml).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "format": { "type": "string", "enum": ["serato", "vdj", "rekordbox", "traktor"] },
                                    "crate_id": { "type": "integer" },
                                    "dest": { "type": "string" }
                                },
                                "required": ["format", "crate_id", "dest"]
                            }
                        },
                        {
                            "name": "djcraft_crate_smart_query",
                            "description": "Dynamically evaluate a Smart Crate rule (BPM range, Camelot key + harmonic compatibility, genre substring, minimum rating) across the track library.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "min_bpm": { "type": "number" },
                                    "max_bpm": { "type": "number" },
                                    "camelot_key": { "type": "string" },
                                    "harmonic_compatible": { "type": "boolean" },
                                    "genre_contains": { "type": "string" },
                                    "min_rating": { "type": "integer" }
                                }
                            }
                        },
                        {
                            "name": "djcraft_crate_duplicates",
                            "description": "Find duplicate tracks in the DJCraft SQLite library sharing the same normalized artist and title.",
                            "inputSchema": { "type": "object", "properties": {} }
                        },
                        {
                            "name": "djcraft_setlist_history",
                            "description": "List tracks played during live DJ sessions from the SQLite set_history log.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "session_id": { "type": "string" },
                                    "limit": { "type": "integer" }
                                }
                            }
                        },
                        {
                            "name": "djcraft_setlist_export",
                            "description": "Export live setlist history to a Mixcloud/YouTube timestamped .txt, CD/DAW .cue sheet, or .csv file.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "format": { "type": "string", "enum": ["txt", "cue", "csv"] },
                                    "dest": { "type": "string" },
                                    "title": { "type": "string" },
                                    "session_id": { "type": "string" }
                                },
                                "required": ["format", "dest"]
                            }
                        },
                        {
                            "name": "djcraft_crate_analyze",
                            "description": "Analyze all local audio files in a crate (or full library when crate_id is omitted) in parallel across CPU cores for BPM and Krumhansl-Schmuckler Camelot Key.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "crate_id": { "type": "integer" }
                                }
                            }
                        },
                        {
                            "name": "djcraft_analyze_audio",
                            "description": "Run native Rust audio analysis on a local audio file: BPM, downbeat, Camelot key, 8-bar phrase structure (Intro/Buildup/Drop/Breakdown/Outro), and LUFS auto-gain.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" }
                                },
                                "required": ["path"]
                            }
                        },
                        {
                            "name": "djcraft_stems_separate",
                            "description": "Separate a local audio file into 4 stems (drums, bass, melody, vocals) natively with HTDemucs / Mel-Band RoFormer (no Python) and cache them for the decks. Blocking: on the CPU backend a full track takes minutes (fast ~2x realtime). Reuses a complete cache unless force=true.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" },
                                    "quality": { "type": "string", "enum": ["fast", "high", "ultra", "best"], "default": "high" },
                                    "force": { "type": "boolean", "default": false }
                                },
                                "required": ["path"]
                            }
                        },
                        {
                            "name": "djcraft_stems_status",
                            "description": "Stem cache state of a local audio file: content hash, cache path, complete or partial, model used.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" }
                                },
                                "required": ["path"]
                            }
                        },
                        {
                            "name": "djcraft_models_status",
                            "description": "Where the stem separation models are looked for, whether they are installed, and the files present.",
                            "inputSchema": { "type": "object", "properties": {} }
                        },
                        {
                            "name": "djcraft_midi_led_ports",
                            "description": "List connected MIDI output ports available for bidirectional controller LED feedback.",
                            "inputSchema": { "type": "object", "properties": {} }
                        },
                        {
                            "name": "djcraft_audio_list",
                            "description": "List available audio output devices and DVS input devices.",
                            "inputSchema": { "type": "object", "properties": {} }
                        },
                        {
                            "name": "djcraft_config_show",
                            "description": "Show all persisted DJCraft settings from ui.json.",
                            "inputSchema": { "type": "object", "properties": {} }
                        },
                        {
                            "name": "djcraft_config_set",
                            "description": "Set any DJCraft configuration key in ui.json (e.g. skin, backdrop, locale, workspace, headphone-device, split-cue, recording-format, dvs-device, dvs-carrier, pitch-range, quantize, ai-endpoint, ai-model).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "key": { "type": "string" },
                                    "value": { "type": "string" }
                                },
                                "required": ["key", "value"]
                            }
                        },
                        {
                            "name": "djcraft_config_reset",
                            "description": "Reset all DJCraft configuration keys in ui.json to defaults.",
                            "inputSchema": { "type": "object", "properties": {} }
                        },
                        {
                            "name": "djcraft_midi_list",
                            "description": "List connected USB MIDI controller input ports and auto-detected profiles.",
                            "inputSchema": { "type": "object", "properties": {} }
                        },
                        {
                            "name": "djcraft_midi_connect",
                            "description": "Connect to a MIDI controller input port by index or name substring (e.g. 'reloop').",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "query": { "type": "string" }
                                }
                            }
                        },
                        {
                            "name": "djcraft_midi_profile",
                            "description": "Set active built-in MIDI controller profile (reloop-ready, rane-12, rane-72, ddj-flx4, hercules, denon, numark, xone-k2, custom).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "profile": { "type": "string" }
                                },
                                "required": ["profile"]
                            }
                        },
                        {
                            "name": "djcraft_midi_import_xml",
                            "description": "Import a VirtualDJ or Mixxx MIDI XML mapper into midi_learn.json.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" }
                                },
                                "required": ["path"]
                            }
                        },
                        {
                            "name": "djcraft_midi_rules",
                            "description": "List active MIDI mapping rules.",
                            "inputSchema": { "type": "object", "properties": {} }
                        },
                        {
                            "name": "djcraft_crate_create",
                            "description": "Create a persistent crate or subcrate in SQLite.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "name": { "type": "string" },
                                    "parent_id": { "type": "integer" }
                                },
                                "required": ["name"]
                            }
                        },
                        {
                            "name": "djcraft_crate_scan",
                            "description": "Scan a local audio folder into SQLite crates.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "folder": { "type": "string" },
                                    "crate_id": { "type": "integer" }
                                },
                                "required": ["folder"]
                            }
                        },
                        {
                            "name": "djcraft_crate_cues",
                            "description": "Show autosaved hot cues (slots 0..3) for a track path.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "track_path": { "type": "string" }
                                },
                                "required": ["track_path"]
                            }
                        },
                        {
                            "name": "djcraft_crate_set_cue",
                            "description": "Set or clear an autosaved hot cue (slot 0..3, value = seconds or 'clear').",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "track_path": { "type": "string" },
                                    "slot": { "type": "integer", "minimum": 0, "maximum": 3 },
                                    "value": { "type": "string" }
                                },
                                "required": ["track_path", "slot", "value"]
                            }
                        },
                        {
                            "name": "djcraft_crate_id3_read",
                            "description": "Read ID3v2 metadata (title, artist, genre, BPM, key) and Serato Markers2 GEOB cue points from an audio file; optionally import into SQLite.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "track_path": { "type": "string" },
                                    "import": { "type": "boolean" }
                                },
                                "required": ["track_path"]
                            }
                        },
                        {
                            "name": "djcraft_crate_id3_write",
                            "description": "Write DJCraft's saved hot cues and labels for a track into its Serato Markers2 ID3v2 GEOB tag (MP3/AIFF/WAV).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "track_path": { "type": "string" }
                                },
                                "required": ["track_path"]
                            }
                        },
                        {
                            "name": "djcraft_crate_id3_batch_read",
                            "description": "Batch-read ID3v2 metadata and Serato Markers2 cue points for all tracks in a crate.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "crate_id": { "type": "integer" }
                                },
                                "required": ["crate_id"]
                            }
                        },
                        {
                            "name": "djcraft_crate_id3_batch_write",
                            "description": "Batch-write DJCraft's saved hot cues and labels into Serato Markers2 ID3v2 tags for all tracks in a crate.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "crate_id": { "type": "integer" }
                                },
                                "required": ["crate_id"]
                            }
                        },
                        {
                            "name": "djcraft_dvs_probe",
                            "description": "Probe live DVS timecode vinyl input signal.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "device": { "type": "string" },
                                    "carrier": { "type": "string", "enum": ["1k", "2k"] },
                                    "ms": { "type": "integer", "minimum": 50, "maximum": 5000 }
                                }
                            }
                        },
                        {
                            "name": "djcraft_link_probe",
                            "description": "Probe UDP multicast Link peers (224.76.78.75:20808).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "bpm": { "type": "number" },
                                    "ms": { "type": "integer", "minimum": 100, "maximum": 5000 }
                                }
                            }
                        },
                        {
                            "name": "djcraft_live_status",
                            "description": "Query live 4-deck, mixer, audio, MIDI, DVS, and Link state from the running djcraft.exe GUI.",
                            "inputSchema": { "type": "object", "properties": {} }
                        },
                        {
                            "name": "djcraft_dispatch",
                            "description": "Dispatch any serialized L1 Command JSON object to the running djcraft.exe GUI (full remote control).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "command": { "type": "object" }
                                },
                                "required": ["command"]
                            }
                        },
                        {
                            "name": "djcraft_load_file",
                            "description": "Decode and load a local audio file onto a deck (a/b/c/d) in the running djcraft.exe GUI.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "deck": { "type": "string", "enum": ["a", "b", "c", "d"] },
                                    "path": { "type": "string" }
                                },
                                "required": ["deck", "path"]
                            }
                        },
                        {
                            "name": "djcraft_deck_control",
                            "description": "Control deck transport/pitch/PFL/sync in the running djcraft.exe GUI.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "deck": { "type": "string", "enum": ["a", "b", "c", "d"] },
                                    "action": { "type": "string", "enum": ["play_pause", "cue_return", "stop_all", "sync", "pfl", "keylock", "slip"] },
                                    "volume": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                                    "pitch_bend": { "type": "number" }
                                },
                                "required": ["deck"]
                            }
                        },
                        {
                            "name": "djcraft_mixer_control",
                            "description": "Control crossfader, master volume, or master mute in the running djcraft.exe GUI.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "crossfader": { "type": "number", "minimum": -1.0, "maximum": 1.0 },
                                    "master_volume": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                                    "mute": { "type": "boolean" }
                                }
                            }
                        },
                        {
                            "name": "djcraft_run_set",
                            "description": "Play back a timed .djset.json set script (tracks, FX, transitions, video) in the running djcraft.exe GUI.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" },
                                    "speed": { "type": "number" }
                                },
                                "required": ["path"]
                            }
                        },
                        {
                            "name": "djcraft_macro_record",
                            "description": "Control live macro recording in djcraft.exe (start, stop with optional save_path, or status).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "action": { "type": "string", "enum": ["start", "stop", "status"] },
                                    "save_path": { "type": "string" }
                                },
                                "required": ["action"]
                            }
                        },
                        {
                            "name": "djcraft_set_playback",
                            "description": "Control the in-app Set Player in djcraft.exe (start with optional path/speed, stop, or status).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "action": { "type": "string", "enum": ["start", "stop", "status"] },
                                    "path": { "type": "string" },
                                    "speed": { "type": "number" }
                                },
                                "required": ["action"]
                            }
                        },
                        {
                            "name": "djcraft_room2",
                            "description": "Control Two-Room Setup Room 2 prepared autoplay (status, configure, play, pause, stop, next) with independent output device and crate.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "action": { "type": "string", "enum": ["status", "configure", "play", "pause", "stop", "next"] },
                                    "device": { "type": "string" },
                                    "crate_id": { "type": "integer" },
                                    "volume": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                                    "shuffle": { "type": "boolean" }
                                },
                                "required": ["action"]
                            }
                        },
                        {
                            "name": "djcraft_lighting",
                            "description": "Control AI Lighting Assistant (Art-Net 4 / sACN E1.31 DMX512) in djcraft.exe: status, configure, on, off, blackout.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "action": { "type": "string", "enum": ["status", "configure", "on", "off", "blackout"] },
                                    "enabled": { "type": "boolean" },
                                    "protocol": { "type": "string", "enum": ["artnet", "sacn"] },
                                    "target_ip": { "type": "string" },
                                    "universe": { "type": "integer", "minimum": 0, "maximum": 255 },
                                    "mode": { "type": "string", "enum": ["auto", "chill", "techno", "laser", "blackout"] },
                                    "dimmer": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                                    "strobe": { "type": "boolean" }
                                },
                                "required": ["action"]
                            }
                        }
                    ]
                }
            }),
            "tools/call" => {
                let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
                if name == mcp_app::TOOL_NAME {
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": mcp_app::call_dashboard(&mut orch)
                    })
                } else {
                    let args = params
                        .get("arguments")
                        .cloned()
                        .unwrap_or_else(|| json!({}));
                    let tool_output = match name {
                        "djcraft_status" => match orch.dispatch(Command::Status) {
                            Ok(out) => out.data,
                            Err(e) => json!({ "error": e.to_string() }),
                        },
                        "djcraft_plan_transition" => match orch.dispatch(Command::PlanTransition) {
                            Ok(out) => out.data,
                            Err(e) => json!({ "error": e.to_string() }),
                        },
                        "djcraft_camelot_check" => {
                            let key_a = args.get("key_a").and_then(|k| k.as_str()).unwrap_or("");
                            let key_b = args.get("key_b").and_then(|k| k.as_str()).unwrap_or("");
                            if key_a.trim().is_empty() || key_b.trim().is_empty() {
                                json!({ "error": "key_a and key_b are required" })
                            } else {
                                match orch.dispatch(Command::CheckCamelot {
                                    key_a: key_a.to_string(),
                                    key_b: key_b.to_string(),
                                }) {
                                    Ok(out) => out.data,
                                    Err(e) => json!({ "error": e.to_string() }),
                                }
                            }
                        }
                        "djcraft_commands" => {
                            serde_json::to_value(Command::catalog()).unwrap_or_else(|_| json!([]))
                        }
                        "djcraft_analyze_dettato" => {
                            let audio_path = args
                                .get("audio_path")
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            if audio_path.trim().is_empty() {
                                json!({ "error": "audio_path is required" })
                            } else {
                                let output_dir = args
                                    .get("output_dir")
                                    .and_then(|v| v.as_str())
                                    .map(ToString::to_string);
                                let device = args
                                    .get("device")
                                    .and_then(|v| v.as_str())
                                    .map(ToString::to_string);
                                match orch.dispatch(Command::AnalyzeTrackDettato {
                                    audio_path: audio_path.to_string(),
                                    output_dir,
                                    device,
                                }) {
                                    Ok(out) => out.data,
                                    Err(e) => json!({ "error": e.to_string() }),
                                }
                            }
                        }
                        "djcraft_mixxxxx_ping" => match orch.dispatch(Command::MixxxxxPing {
                            timeout_ms: Some(250),
                        }) {
                            Ok(out) => out.data,
                            Err(e) => json!({ "error": e.to_string() }),
                        },
                        "djcraft_mixxxxx_video" => {
                            let deck_num = args.get("deck").and_then(|v| v.as_u64()).unwrap_or(1);
                            let deck = match deck_num {
                                1 => DeckId::DeckA,
                                2 => DeckId::DeckB,
                                3 => DeckId::DeckC,
                                4 => DeckId::DeckD,
                                _ => {
                                    let err = json!({ "error": format!("Invalid deck {deck_num}; expected 1..=4") });
                                    let resp = json!({
                                        "jsonrpc": "2.0",
                                        "id": id,
                                        "result": { "content": [{ "type": "text", "text": err.to_string() }] }
                                    });
                                    let _ = writeln!(stdout, "{resp}");
                                    let _ = stdout.flush();
                                    continue;
                                }
                            };
                            let controls = MixxxxxVideoControls {
                                enabled: args.get("enabled").and_then(|v| v.as_bool()),
                                fullscreen: args.get("fullscreen").and_then(|v| v.as_bool()),
                                brightness: args
                                    .get("brightness")
                                    .and_then(|v| v.as_f64())
                                    .map(|v| v as f32),
                                contrast: args
                                    .get("contrast")
                                    .and_then(|v| v.as_f64())
                                    .map(|v| v as f32),
                                saturation: args
                                    .get("saturation")
                                    .and_then(|v| v.as_f64())
                                    .map(|v| v as f32),
                            };
                            match orch.dispatch(Command::MixxxxxVideo { deck, controls }) {
                                Ok(out) => out.data,
                                Err(e) => json!({ "error": e.to_string() }),
                            }
                        }
                        "djcraft_crates_list" => match CrateStore::open_default() {
                            Ok(store) => {
                                let _ = store.seed_demo_if_empty();
                                match store.list_crates() {
                                    Ok(list) => {
                                        serde_json::to_value(list).unwrap_or_else(|_| json!([]))
                                    }
                                    Err(e) => json!({ "error": e.to_string() }),
                                }
                            }
                            Err(e) => json!({ "error": e.to_string() }),
                        },
                        "djcraft_crate_import" => {
                            let fmt = args.get("format").and_then(|v| v.as_str()).unwrap_or("");
                            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                            let dry_run = args
                                .get("dry_run")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                            if djcraft_core::LIBRARY_FORMATS.contains(&fmt) {
                                // Whole-library databases: every track with tempo, key and cues.
                                match CrateStore::open_default().and_then(|store| {
                                    let library = djcraft_core::read_library(fmt, Path::new(path))?;
                                    store.apply_import(
                                        &library,
                                        djcraft_core::ImportOptions { dry_run },
                                    )
                                }) {
                                    Ok(outcome) => json!({
                                        "summary": outcome.summary(),
                                        "outcome": outcome,
                                    }),
                                    Err(e) => json!({ "error": e.to_string() }),
                                }
                            } else {
                                match CrateStore::open_default() {
                                    Ok(store) => {
                                        let res = match fmt {
                                    "serato" => store.import_serato_crate(Path::new(path)),
                                    "vdj" => store.import_vdj_file(Path::new(path)),
                                    "rekordbox" => {
                                        djcraft_core::import_rekordbox_xml_file(&store, Path::new(path))
                                    }
                                    "traktor" => {
                                        djcraft_core::import_traktor_nml_file(&store, Path::new(path))
                                    }
                                    _ => Err(djcraft_core::DjError::Deck(format!(
                                        "Unsupported format '{fmt}'. Expected serato, vdj, rekordbox, traktor, mixxx, vdj-db, serato-db, engine or rekordbox-usb."
                                    ))),
                                };
                                        match res {
                                            Ok(sum) => serde_json::to_value(sum)
                                                .unwrap_or_else(|_| json!({})),
                                            Err(e) => json!({ "error": e.to_string() }),
                                        }
                                    }
                                    Err(e) => json!({ "error": e.to_string() }),
                                }
                            }
                        }
                        "djcraft_crate_export" => {
                            let fmt = args.get("format").and_then(|v| v.as_str()).unwrap_or("");
                            let crate_id =
                                args.get("crate_id").and_then(|v| v.as_i64()).unwrap_or(0);
                            let dest = args.get("dest").and_then(|v| v.as_str()).unwrap_or("");
                            match CrateStore::open_default() {
                                Ok(store) => {
                                    let res = match fmt {
                                    "serato" => {
                                        store.export_serato_crate(crate_id, Path::new(dest))
                                    }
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
                                    match res {
                                        Ok(cnt) => json!({
                                            "format": fmt,
                                            "crate_id": crate_id,
                                            "dest": dest,
                                            "exported_tracks": cnt
                                        }),
                                        Err(e) => json!({ "error": e.to_string() }),
                                    }
                                }
                                Err(e) => json!({ "error": e.to_string() }),
                            }
                        }
                        "djcraft_crate_analyze" => {
                            let crate_id = args.get("crate_id").and_then(|v| v.as_i64());
                            match CrateStore::open_default() {
                                Ok(store) => match store.analyze_crate_parallel(crate_id) {
                                    Ok(rep) => {
                                        serde_json::to_value(rep).unwrap_or_else(|_| json!({}))
                                    }
                                    Err(e) => json!({ "error": e.to_string() }),
                                },
                                Err(e) => json!({ "error": e.to_string() }),
                            }
                        }
                        "djcraft_analyze_audio" => {
                            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                            match djcraft_audio::dsp::decode_audio_file(Path::new(path)) {
                                Ok(decoded) => {
                                    let analysis = djcraft_audio::analyze_track_full(&decoded);
                                    serde_json::to_value(analysis).unwrap_or_else(|_| json!({}))
                                }
                                Err(e) => json!({ "error": e }),
                            }
                        }
                        "djcraft_stems_separate" => {
                            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                            let quality = args
                                .get("quality")
                                .and_then(|v| v.as_str())
                                .unwrap_or("high");
                            let force =
                                args.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
                            if path.trim().is_empty() {
                                json!({ "error": "path is required" })
                            } else {
                                match djcraft_stems::ops::parse_quality(quality).and_then(|q| {
                                    djcraft_stems::ops::separate_file(
                                        Path::new(path),
                                        q,
                                        force,
                                        &mut |_| true,
                                    )
                                }) {
                                    Ok(v) => v,
                                    Err(e) => json!({ "error": format!("{e:#}") }),
                                }
                            }
                        }
                        "djcraft_stems_status" => {
                            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                            match djcraft_stems::ops::stems_status(Path::new(path)) {
                                Ok(v) => v,
                                Err(e) => json!({ "error": format!("{e:#}") }),
                            }
                        }
                        "djcraft_models_status" => djcraft_stems::ops::models_status(),
                        "djcraft_midi_led_ports" => {
                            let ports = djcraft_core::list_midi_output_ports();
                            json!({ "output_ports": ports, "count": ports.len() })
                        }
                        "djcraft_crate_smart_query" => {
                            let rule = djcraft_core::SmartCrateRule {
                                name: "MCP Smart Query".into(),
                                min_bpm: args.get("min_bpm").and_then(|v| v.as_f64()),
                                max_bpm: args.get("max_bpm").and_then(|v| v.as_f64()),
                                camelot_key: args
                                    .get("camelot_key")
                                    .and_then(|v| v.as_str())
                                    .map(ToString::to_string),
                                harmonic_compatible: args
                                    .get("harmonic_compatible")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(false),
                                genre_contains: args
                                    .get("genre_contains")
                                    .and_then(|v| v.as_str())
                                    .map(ToString::to_string),
                                min_rating: args.get("min_rating").and_then(|v| v.as_i64()),
                                text_contains: None,
                            };
                            match CrateStore::open_default() {
                                Ok(store) => match store.query_smart_crate(&rule) {
                                    Ok(tracks) => {
                                        json!({ "count": tracks.len(), "tracks": tracks })
                                    }
                                    Err(e) => json!({ "error": e.to_string() }),
                                },
                                Err(e) => json!({ "error": e.to_string() }),
                            }
                        }
                        "djcraft_crate_duplicates" => match CrateStore::open_default() {
                            Ok(store) => match store.find_duplicates() {
                                Ok(groups) => {
                                    json!({ "duplicate_groups": groups.len(), "groups": groups })
                                }
                                Err(e) => json!({ "error": e.to_string() }),
                            },
                            Err(e) => json!({ "error": e.to_string() }),
                        },
                        "djcraft_setlist_history" => {
                            let sid = args.get("session_id").and_then(|v| v.as_str());
                            let limit =
                                args.get("limit").and_then(|v| v.as_u64()).unwrap_or(200) as usize;
                            match CrateStore::open_default() {
                                Ok(store) => match store.list_set_history(sid, limit) {
                                    Ok(entries) => {
                                        json!({ "count": entries.len(), "entries": entries })
                                    }
                                    Err(e) => json!({ "error": e.to_string() }),
                                },
                                Err(e) => json!({ "error": e.to_string() }),
                            }
                        }
                        "djcraft_setlist_export" => {
                            let fmt = args.get("format").and_then(|v| v.as_str()).unwrap_or("txt");
                            let dest = args.get("dest").and_then(|v| v.as_str()).unwrap_or("");
                            let title = args
                                .get("title")
                                .and_then(|v| v.as_str())
                                .unwrap_or("DJCraft Live Set");
                            let sid = args.get("session_id").and_then(|v| v.as_str());
                            match CrateStore::open_default() {
                                Ok(store) => match store.list_set_history(sid, 500) {
                                    Ok(entries) => match djcraft_core::export_setlist_file(
                                        &entries,
                                        fmt,
                                        title,
                                        Path::new(dest),
                                    ) {
                                        Ok(n) => {
                                            json!({ "format": fmt, "dest": dest, "exported_entries": n })
                                        }
                                        Err(e) => json!({ "error": e.to_string() }),
                                    },
                                    Err(e) => json!({ "error": e.to_string() }),
                                },
                                Err(e) => json!({ "error": e.to_string() }),
                            }
                        }
                        "djcraft_audio_list" => json!({
                            "outputs": AudioOutput::list_output_devices(),
                            "inputs": list_input_devices()
                        }),
                        "djcraft_config_show" => {
                            serde_json::to_value(AppConfig::load()).unwrap_or_else(|_| json!({}))
                        }
                        "djcraft_config_set" => {
                            let key = args.get("key").and_then(|v| v.as_str()).unwrap_or("");
                            let value = args.get("value").and_then(|v| v.as_str()).unwrap_or("");
                            let mut cfg = AppConfig::load();
                            match cfg
                                .set_key(key, value)
                                .and_then(|msg| cfg.save().map(|p| (msg, p)))
                            {
                                Ok((msg, path)) => json!({ "updated": msg, "path": path }),
                                Err(e) => json!({ "error": e }),
                            }
                        }
                        "djcraft_config_reset" => {
                            let cfg = AppConfig::default();
                            match cfg.save() {
                                Ok(path) => json!({ "reset": true, "path": path }),
                                Err(e) => json!({ "error": e }),
                            }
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
                            json!(items)
                        }
                        "djcraft_midi_connect" => {
                            let ports = MidiControllerManager::list_input_ports();
                            if ports.is_empty() {
                                json!({ "error": "No MIDI input ports detected" })
                            } else {
                                let query = args.get("query").and_then(|v| v.as_str());
                                let idx_res: Result<usize, String> = if let Some(q) = query {
                                    if let Ok(n) = q.trim().parse::<usize>() {
                                        if n < ports.len() {
                                            Ok(n)
                                        } else {
                                            Err(format!(
                                                "MIDI port index {n} out of range (0..{})",
                                                ports.len()
                                            ))
                                        }
                                    } else {
                                        let ql = q.to_lowercase();
                                        ports
                                            .iter()
                                            .position(|p| p.to_lowercase().contains(&ql))
                                            .ok_or_else(|| {
                                                format!(
                                                "No MIDI port matching '{q}' (available: {ports:?})"
                                            )
                                            })
                                    }
                                } else {
                                    Ok(0)
                                };
                                match idx_res {
                                    Ok(idx) => {
                                        let mut mgr = MidiControllerManager::new();
                                        match mgr.connect_port(idx) {
                                            Ok(port_name) => json!({
                                                "connected": true,
                                                "index": idx,
                                                "port": port_name,
                                                "profile": mgr.active_profile.label(),
                                                "rules_count": mgr.rules.len()
                                            }),
                                            Err(e) => json!({ "error": e.to_string() }),
                                        }
                                    }
                                    Err(e) => json!({ "error": e }),
                                }
                            }
                        }
                        "djcraft_midi_profile" => {
                            let profile =
                                args.get("profile").and_then(|v| v.as_str()).unwrap_or("");
                            let id_res = match profile.trim().to_lowercase().as_str() {
                            "reloop" | "reloop-ready" | "ready" => {
                                Ok(ControllerProfileId::ReloopReady)
                            }
                            "rane-12" | "rane12" | "twelve" => {
                                Ok(ControllerProfileId::RaneTwelveMk2)
                            }
                            "rane-72" | "rane72" | "seventy-two" => {
                                Ok(ControllerProfileId::RaneSeventyTwoMk2)
                            }
                            "pioneer" | "ddj-flx4" | "flx4" => {
                                Ok(ControllerProfileId::PioneerDdjFlx4)
                            }
                            "hercules" | "djcontrol" => {
                                Ok(ControllerProfileId::HerculesDjControl)
                            }
                            "denon" | "sc6000" => Ok(ControllerProfileId::DenonSc6000),
                            "numark" | "mixtrack" => Ok(ControllerProfileId::NumarkMixtrackProFx),
                            "xone" | "xone-k2" | "k2" => {
                                Ok(ControllerProfileId::AllenHeathXoneK2)
                            }
                            "custom" => Ok(ControllerProfileId::CustomLearn),
                            other => Err(format!(
                                "Unknown profile '{other}' (expected: reloop-ready, rane-12, rane-72, ddj-flx4, hercules, denon, numark, xone-k2, custom)"
                            )),
                        };
                            match id_res {
                                Ok(id) => {
                                    let mut mgr = MidiControllerManager::new();
                                    mgr.set_profile(id);
                                    json!({
                                        "profile": mgr.active_profile.label(),
                                        "rules_count": mgr.rules.len()
                                    })
                                }
                                Err(e) => json!({ "error": e }),
                            }
                        }
                        "djcraft_midi_import_xml" => {
                            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                            let mut mgr = MidiControllerManager::new();
                            match mgr.import_xml_mapper_file(Path::new(path)) {
                                Ok(count) => json!({
                                    "imported_rules": count,
                                    "profile": mgr.active_profile.label()
                                }),
                                Err(e) => json!({ "error": e.to_string() }),
                            }
                        }
                        "djcraft_midi_rules" => {
                            let mgr = MidiControllerManager::new();
                            serde_json::to_value(&mgr.rules).unwrap_or_else(|_| json!([]))
                        }
                        "djcraft_crate_create" => {
                            let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
                            let parent_id = args.get("parent_id").and_then(|v| v.as_i64());
                            match CrateStore::open_default() {
                                Ok(store) => match store.create_subcrate(parent_id, name) {
                                    Ok(crate_id) => json!({
                                        "crate_id": crate_id,
                                        "name": name,
                                        "parent_id": parent_id
                                    }),
                                    Err(e) => json!({ "error": e.to_string() }),
                                },
                                Err(e) => json!({ "error": e.to_string() }),
                            }
                        }
                        "djcraft_crate_scan" => {
                            let folder = args.get("folder").and_then(|v| v.as_str()).unwrap_or("");
                            let crate_id = args.get("crate_id").and_then(|v| v.as_i64());
                            match CrateStore::open_default() {
                                Ok(store) => {
                                    let cid_res = match crate_id {
                                        Some(id) => Ok(id),
                                        None => store.ensure_crate_path(folder),
                                    };
                                    match cid_res.and_then(|cid| {
                                        store
                                            .scan_audio_folder(cid, Path::new(folder))
                                            .map(|cnt| (cid, cnt))
                                    }) {
                                        Ok((cid, cnt)) => json!({
                                            "crate_id": cid,
                                            "folder": folder,
                                            "imported_tracks": cnt
                                        }),
                                        Err(e) => json!({ "error": e.to_string() }),
                                    }
                                }
                                Err(e) => json!({ "error": e.to_string() }),
                            }
                        }
                        "djcraft_crate_cues" => {
                            let track_path = args
                                .get("track_path")
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            match CrateStore::open_default() {
                                Ok(store) => match store.get_track_hot_cues(track_path) {
                                    Ok(cues) => json!({
                                        "track_path": track_path,
                                        "hot_cues": cues
                                    }),
                                    Err(e) => json!({ "error": e.to_string() }),
                                },
                                Err(e) => json!({ "error": e.to_string() }),
                            }
                        }
                        "djcraft_crate_set_cue" => {
                            let track_path = args
                                .get("track_path")
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            let slot =
                                args.get("slot").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                            let value = args.get("value").and_then(|v| v.as_str()).unwrap_or("");
                            let pos_res: Result<Option<f64>, String> =
                                if value.trim().eq_ignore_ascii_case("clear") {
                                    Ok(None)
                                } else {
                                    value.trim().parse::<f64>().map(Some).map_err(|_| {
                                        format!("Invalid seconds '{value}' (or 'clear')")
                                    })
                                };
                            match pos_res {
                                Ok(pos) => match CrateStore::open_default() {
                                    Ok(store) => match store
                                        .set_track_hot_cue(track_path, slot, pos)
                                        .and_then(|()| store.get_track_hot_cues(track_path))
                                    {
                                        Ok(cues) => json!({
                                            "track_path": track_path,
                                            "hot_cues": cues
                                        }),
                                        Err(e) => json!({ "error": e.to_string() }),
                                    },
                                    Err(e) => json!({ "error": e.to_string() }),
                                },
                                Err(e) => json!({ "error": e }),
                            }
                        }
                        "djcraft_crate_id3_read" => {
                            let track_path = args
                                .get("track_path")
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            let import = args
                                .get("import")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                            match djcraft_core::read_id3_track_info(Path::new(track_path)) {
                                Ok(info) => {
                                    let imported = if import {
                                        CrateStore::open_default()
                                            .and_then(|s| s.import_id3_into_track(track_path))
                                            .unwrap_or(0)
                                    } else {
                                        0
                                    };
                                    json!({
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
                                    })
                                }
                                Err(e) => json!({ "error": e.to_string() }),
                            }
                        }
                        "djcraft_crate_id3_write" => {
                            let track_path = args
                                .get("track_path")
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            match CrateStore::open_default() {
                                Ok(store) => match store
                                    .get_track_hot_cues(track_path)
                                    .and_then(|cues| {
                                        store
                                            .get_track_hot_cue_metas(track_path)
                                            .map(|metas| (cues, metas))
                                    })
                                    .and_then(|(cues, metas)| {
                                        djcraft_core::write_id3_hot_cues(
                                            Path::new(track_path),
                                            &cues,
                                            &metas,
                                        )
                                    }) {
                                    Ok(written) => json!({
                                        "track_path": track_path,
                                        "cues_written": written
                                    }),
                                    Err(e) => json!({ "error": e.to_string() }),
                                },
                                Err(e) => json!({ "error": e.to_string() }),
                            }
                        }
                        "djcraft_crate_id3_batch_read" => {
                            let crate_id =
                                args.get("crate_id").and_then(|v| v.as_i64()).unwrap_or(0);
                            match CrateStore::open_default()
                                .and_then(|s| s.batch_read_id3_cues_for_crate(crate_id))
                            {
                                Ok(summary) => json!(summary),
                                Err(e) => json!({ "error": e.to_string() }),
                            }
                        }
                        "djcraft_crate_id3_batch_write" => {
                            let crate_id =
                                args.get("crate_id").and_then(|v| v.as_i64()).unwrap_or(0);
                            match CrateStore::open_default()
                                .and_then(|s| s.batch_write_id3_cues_for_crate(crate_id))
                            {
                                Ok(summary) => json!(summary),
                                Err(e) => json!({ "error": e.to_string() }),
                            }
                        }
                        "djcraft_dvs_probe" => {
                            let device = args.get("device").and_then(|v| v.as_str());
                            let carrier =
                                args.get("carrier").and_then(|v| v.as_str()).unwrap_or("1k");
                            let ms = args.get("ms").and_then(|v| v.as_u64()).unwrap_or(400);
                            let c = if carrier.trim().eq_ignore_ascii_case("2k") {
                                DvsCarrier::Control2kHz
                            } else {
                                DvsCarrier::Control1kHz
                            };
                            match DvsInputStream::start(device, c) {
                                Ok(stream) => {
                                    std::thread::sleep(Duration::from_millis(ms.clamp(50, 5000)));
                                    let tel = stream.telemetry();
                                    serde_json::to_value(tel).unwrap_or_else(|_| json!({}))
                                }
                                Err(e) => json!({ "error": e }),
                            }
                        }
                        "djcraft_link_probe" => {
                            let bpm = args.get("bpm").and_then(|v| v.as_f64()).unwrap_or(126.0);
                            let ms = args.get("ms").and_then(|v| v.as_u64()).unwrap_or(600);
                            let mut link = LinkEngine::new(bpm);
                            link.set_enabled(true);
                            let steps = (ms.clamp(100, 5000) / 50).max(1);
                            for _ in 0..steps {
                                let _ = link.tick(0.05);
                                std::thread::sleep(Duration::from_millis(50));
                            }
                            json!({
                                "bpm": link.bpm,
                                "beat_phase": link.beat_phase,
                                "peers": link.peer_count()
                            })
                        }
                        "djcraft_live_status" => match send_ipc_request(&IpcRequest::LiveStatus) {
                            Ok(r) if r.ok => r.data,
                            Ok(r) => {
                                json!({ "error": r.error.unwrap_or_else(|| "IPC error".to_string()) })
                            }
                            Err(e) => json!({ "error": e }),
                        },
                        "djcraft_dispatch" => {
                            let cmd_val = args.get("command").cloned().unwrap_or(Value::Null);
                            match serde_json::from_value::<Command>(cmd_val) {
                                Ok(command) => {
                                    match send_ipc_request(&IpcRequest::Command { command }) {
                                        Ok(r) if r.ok => r.data,
                                        Ok(r) => {
                                            json!({ "error": r.error.unwrap_or_else(|| "IPC error".to_string()) })
                                        }
                                        Err(e) => json!({ "error": e }),
                                    }
                                }
                                Err(e) => json!({ "error": format!("Invalid Command JSON: {e}") }),
                            }
                        }
                        "djcraft_load_file" => {
                            let deck_str = args.get("deck").and_then(|v| v.as_str()).unwrap_or("");
                            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                            match parse_deck(deck_str) {
                                Ok(deck) => match send_ipc_request(&IpcRequest::LoadFile {
                                    deck,
                                    path: path.to_string(),
                                }) {
                                    Ok(r) if r.ok => r.data,
                                    Ok(r) => {
                                        json!({ "error": r.error.unwrap_or_else(|| "IPC error".to_string()) })
                                    }
                                    Err(e) => json!({ "error": e }),
                                },
                                Err(e) => json!({ "error": e }),
                            }
                        }
                        "djcraft_deck_control" => {
                            let deck_str = args.get("deck").and_then(|v| v.as_str()).unwrap_or("");
                            match parse_deck(deck_str) {
                                Ok(deck) => {
                                    let mut results = Vec::new();
                                    if let Some(action) =
                                        args.get("action").and_then(|v| v.as_str())
                                    {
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
                                            match send_ipc_request(&IpcRequest::Command { command })
                                            {
                                                Ok(r) if r.ok => results.push(r.data),
                                                Ok(r) => results.push(json!({ "error": r.error })),
                                                Err(e) => results.push(json!({ "error": e })),
                                            }
                                        } else {
                                            results.push(json!({ "error": format!("Unknown action '{action}'") }));
                                        }
                                    }
                                    if let Some(vol) = args.get("volume").and_then(|v| v.as_f64()) {
                                        match send_ipc_request(&IpcRequest::Command {
                                            command: Command::SetDeckVolume { deck, volume: vol },
                                        }) {
                                            Ok(r) if r.ok => results.push(r.data),
                                            Ok(r) => results.push(json!({ "error": r.error })),
                                            Err(e) => results.push(json!({ "error": e })),
                                        }
                                    }
                                    if let Some(pct) =
                                        args.get("pitch_bend").and_then(|v| v.as_f64())
                                    {
                                        match send_ipc_request(&IpcRequest::Command {
                                            command: Command::SetPitchBend { deck, pct },
                                        }) {
                                            Ok(r) if r.ok => results.push(r.data),
                                            Ok(r) => results.push(json!({ "error": r.error })),
                                            Err(e) => results.push(json!({ "error": e })),
                                        }
                                    }
                                    json!({ "results": results })
                                }
                                Err(e) => json!({ "error": e }),
                            }
                        }
                        "djcraft_mixer_control" => {
                            let mut results = Vec::new();
                            if let Some(xf) = args.get("crossfader").and_then(|v| v.as_f64()) {
                                match send_ipc_request(&IpcRequest::Command {
                                    command: Command::SetCrossfader { value: xf },
                                }) {
                                    Ok(r) if r.ok => results.push(r.data),
                                    Ok(r) => results.push(json!({ "error": r.error })),
                                    Err(e) => results.push(json!({ "error": e })),
                                }
                            }
                            if let Some(mv) = args.get("master_volume").and_then(|v| v.as_f64()) {
                                match send_ipc_request(&IpcRequest::Command {
                                    command: Command::SetMasterVolume { volume: mv },
                                }) {
                                    Ok(r) if r.ok => results.push(r.data),
                                    Ok(r) => results.push(json!({ "error": r.error })),
                                    Err(e) => results.push(json!({ "error": e })),
                                }
                            }
                            if args.get("mute").and_then(|v| v.as_bool()) == Some(true) {
                                match send_ipc_request(&IpcRequest::Command {
                                    command: Command::ToggleMasterMute,
                                }) {
                                    Ok(r) if r.ok => results.push(r.data),
                                    Ok(r) => results.push(json!({ "error": r.error })),
                                    Err(e) => results.push(json!({ "error": e })),
                                }
                            }
                            json!({ "results": results })
                        }
                        "djcraft_run_set" => {
                            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                            let speed = args.get("speed").and_then(|v| v.as_f64()).unwrap_or(1.0);
                            match std::fs::read_to_string(path)
                                .map_err(|e| format!("Read set script failed: {e}"))
                                .and_then(|raw| {
                                    serde_json::from_str::<SetScript>(&raw)
                                        .map_err(|e| format!("Parse set script failed: {e}"))
                                })
                                .and_then(|script| run_set_script(&script, speed))
                            {
                                Ok(v) => v,
                                Err(e) => json!({ "error": e }),
                            }
                        }
                        "djcraft_macro_record" => {
                            let action = args
                                .get("action")
                                .and_then(|v| v.as_str())
                                .unwrap_or("status")
                                .to_string();
                            let save_path = args
                                .get("save_path")
                                .and_then(|v| v.as_str())
                                .map(ToString::to_string);
                            match send_ipc_request(&IpcRequest::MacroControl { action, save_path })
                            {
                                Ok(r) if r.ok => r.data,
                                Ok(r) => {
                                    json!({ "error": r.error.unwrap_or_else(|| "IPC error".to_string()) })
                                }
                                Err(e) => json!({ "error": e }),
                            }
                        }
                        "djcraft_set_playback" => {
                            let action = args
                                .get("action")
                                .and_then(|v| v.as_str())
                                .unwrap_or("status")
                                .to_string();
                            let path = args
                                .get("path")
                                .and_then(|v| v.as_str())
                                .map(ToString::to_string);
                            let speed = args.get("speed").and_then(|v| v.as_f64());
                            match send_ipc_request(&IpcRequest::SetPlayback {
                                action,
                                path,
                                speed,
                            }) {
                                Ok(r) if r.ok => r.data,
                                Ok(r) => {
                                    json!({ "error": r.error.unwrap_or_else(|| "IPC error".to_string()) })
                                }
                                Err(e) => json!({ "error": e }),
                            }
                        }
                        "djcraft_room2" => {
                            let action = args
                                .get("action")
                                .and_then(|v| v.as_str())
                                .unwrap_or("status")
                                .to_string();
                            let device = args
                                .get("device")
                                .and_then(|v| v.as_str())
                                .map(ToString::to_string);
                            let crate_id = args.get("crate_id").and_then(|v| v.as_i64());
                            let volume = args
                                .get("volume")
                                .and_then(|v| v.as_f64())
                                .map(|v| v as f32);
                            let shuffle = args.get("shuffle").and_then(|v| v.as_bool());
                            match send_ipc_request(&IpcRequest::Room2Control {
                                action,
                                device,
                                crate_id,
                                volume,
                                shuffle,
                            }) {
                                Ok(r) if r.ok => r.data,
                                Ok(r) => {
                                    json!({ "error": r.error.unwrap_or_else(|| "IPC error".to_string()) })
                                }
                                Err(e) => json!({ "error": e }),
                            }
                        }
                        "djcraft_lighting" => {
                            let action = args
                                .get("action")
                                .and_then(|v| v.as_str())
                                .unwrap_or("status")
                                .to_string();
                            let enabled = args.get("enabled").and_then(|v| v.as_bool());
                            let protocol = args
                                .get("protocol")
                                .and_then(|v| v.as_str())
                                .map(ToString::to_string);
                            let target_ip = args
                                .get("target_ip")
                                .and_then(|v| v.as_str())
                                .map(ToString::to_string);
                            let universe = args
                                .get("universe")
                                .and_then(|v| v.as_u64())
                                .map(|v| v as u16);
                            let mode = args
                                .get("mode")
                                .and_then(|v| v.as_str())
                                .map(ToString::to_string);
                            let dimmer = args
                                .get("dimmer")
                                .and_then(|v| v.as_f64())
                                .map(|v| v as f32);
                            let strobe = args.get("strobe").and_then(|v| v.as_bool());
                            match send_ipc_request(&IpcRequest::LightingControl {
                                action,
                                enabled,
                                protocol,
                                target_ip,
                                universe,
                                mode,
                                dimmer,
                                strobe,
                            }) {
                                Ok(r) if r.ok => r.data,
                                Ok(r) => {
                                    json!({ "error": r.error.unwrap_or_else(|| "IPC error".to_string()) })
                                }
                                Err(e) => json!({ "error": e }),
                            }
                        }
                        _ => json!({ "error": format!("Unknown tool: {name}") }),
                    };

                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [
                                {
                                    "type": "text",
                                    "text": serde_json::to_string_pretty(&tool_output).unwrap_or_else(|_| tool_output.to_string())
                                }
                            ]
                        }
                    })
                }
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("Method not found: {method}") }
            }),
        };

        let _ = writeln!(stdout, "{response}");
        let _ = stdout.flush();
    }
}

#[cfg(test)]
mod bug098_negotiate_tests {
    use super::*;

    #[test]
    fn initialize_echoes_a_supported_client_version() {
        let p = |v: &str| serde_json::json!({ "protocolVersion": v });
        assert_eq!(negotiate_protocol(Some(&p("2024-11-05"))), "2024-11-05");
        assert_eq!(negotiate_protocol(Some(&p("2025-06-18"))), "2025-06-18");
        assert_eq!(negotiate_protocol(Some(&p("1999-01-01"))), PROTOCOL_VERSION);
        assert_eq!(negotiate_protocol(None), PROTOCOL_VERSION);
    }
}
