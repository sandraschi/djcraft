//! Canonical 50-tool MCP catalog for DJCraft.
//!
//! Order is preserved verbatim for `mcpb/manifest.json` and legacy client parity.

use crate::mcp_app;
use serde_json::{json, Value};

/// Unannotated 50-tool catalog in exact canonical order.
pub fn raw_tool_specs() -> Vec<Value> {
    vec![
        mcp_app::tool_spec(),
        json!({
            "name": "djcraft_status",
            "description": "Inspect 4-deck states, loaded tracks, crossfader, and dettato sidecar readiness.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "djcraft_plan_transition",
            "description": "Plan harmonic transition between Deck A and Deck B (BPM delta, Camelot compatibility, bars, EQ strategy).",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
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
        }),
        json!({
            "name": "djcraft_commands",
            "description": "List all commands registered on the DJCraft L1 Command::dispatch bus.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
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
        }),
        json!({
            "name": "djcraft_mixxxxx_ping",
            "description": "Ping the Mixxxxx video-extended Mixxx OSC bridge on UDP 11119 and report local mixxx.exe presence.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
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
        }),
        json!({
            "name": "djcraft_crates_list",
            "description": "List all persistent SQLite crates and subcrates in DJCraft.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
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
        }),
        json!({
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
        }),
        json!({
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
        }),
        json!({
            "name": "djcraft_crate_duplicates",
            "description": "Find duplicate tracks in the DJCraft SQLite library sharing the same normalized artist and title.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "djcraft_setlist_history",
            "description": "List tracks played during live DJ sessions from the SQLite set_history log.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" },
                    "limit": { "type": "integer" }
                }
            }
        }),
        json!({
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
        }),
        json!({
            "name": "djcraft_crate_analyze",
            "description": "Analyze all local audio files in a crate (or full library when crate_id is omitted) in parallel across CPU cores for BPM and Krumhansl-Schmuckler Camelot Key.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "crate_id": { "type": "integer" }
                }
            }
        }),
        json!({
            "name": "djcraft_analyze_audio",
            "description": "Run native Rust audio analysis on a local audio file: BPM, downbeat, Camelot key, 8-bar phrase structure (Intro/Buildup/Drop/Breakdown/Outro), and LUFS auto-gain.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                },
                "required": ["path"]
            }
        }),
        json!({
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
        }),
        json!({
            "name": "djcraft_stems_status",
            "description": "Stem cache state of a local audio file: content hash, cache path, complete or partial, model used.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                },
                "required": ["path"]
            }
        }),
        json!({
            "name": "djcraft_models_status",
            "description": "Where the stem separation models are looked for, whether they are installed, and the files present.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "djcraft_midi_led_ports",
            "description": "List connected MIDI output ports available for bidirectional controller LED feedback.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "djcraft_audio_list",
            "description": "List available audio output devices and DVS input devices.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "djcraft_config_show",
            "description": "Show all persisted DJCraft settings from ui.json.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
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
        }),
        json!({
            "name": "djcraft_config_reset",
            "description": "Reset all DJCraft configuration keys in ui.json to defaults.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "djcraft_midi_list",
            "description": "List connected USB MIDI controller input ports and auto-detected profiles.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "djcraft_midi_connect",
            "description": "Connect to a MIDI controller input port by index or name substring (e.g. 'reloop').",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "djcraft_midi_profile",
            "description": "Set active built-in MIDI controller profile (reloop-ready, rane-12, rane-72, ddj-flx4, hercules, denon, numark, xone-k2, custom).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "profile": { "type": "string" }
                },
                "required": ["profile"]
            }
        }),
        json!({
            "name": "djcraft_midi_import_xml",
            "description": "Import a VirtualDJ or Mixxx MIDI XML mapper into midi_learn.json.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                },
                "required": ["path"]
            }
        }),
        json!({
            "name": "djcraft_midi_rules",
            "description": "List active MIDI mapping rules.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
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
        }),
        json!({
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
        }),
        json!({
            "name": "djcraft_crate_cues",
            "description": "Show autosaved hot cues (slots 0..3) for a track path.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "track_path": { "type": "string" }
                },
                "required": ["track_path"]
            }
        }),
        json!({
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
        }),
        json!({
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
        }),
        json!({
            "name": "djcraft_crate_id3_write",
            "description": "Write DJCraft's saved hot cues and labels for a track into its Serato Markers2 ID3v2 GEOB tag (MP3/AIFF/WAV).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "track_path": { "type": "string" }
                },
                "required": ["track_path"]
            }
        }),
        json!({
            "name": "djcraft_crate_id3_batch_read",
            "description": "Batch-read ID3v2 metadata and Serato Markers2 cue points for all tracks in a crate.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "crate_id": { "type": "integer" }
                },
                "required": ["crate_id"]
            }
        }),
        json!({
            "name": "djcraft_crate_id3_batch_write",
            "description": "Batch-write DJCraft's saved hot cues and labels into Serato Markers2 ID3v2 tags for all tracks in a crate.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "crate_id": { "type": "integer" }
                },
                "required": ["crate_id"]
            }
        }),
        json!({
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
        }),
        json!({
            "name": "djcraft_link_probe",
            "description": "Probe UDP multicast Link peers (224.76.78.75:20808).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "bpm": { "type": "number" },
                    "ms": { "type": "integer", "minimum": 100, "maximum": 5000 }
                }
            }
        }),
        json!({
            "name": "djcraft_live_status",
            "description": "Query live 4-deck, mixer, audio, MIDI, DVS, and Link state from the running djcraft.exe GUI.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "djcraft_dispatch",
            "description": "Dispatch any serialized L1 Command JSON object to the running djcraft.exe GUI (full remote control).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "command": { "type": "object" }
                },
                "required": ["command"]
            }
        }),
        json!({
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
        }),
        json!({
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
        }),
        json!({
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
        }),
        json!({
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
        }),
        json!({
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
        }),
        json!({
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
        }),
        json!({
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
        }),
        json!({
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
        }),
    ]
}
