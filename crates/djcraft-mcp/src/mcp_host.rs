//! DJCraft MCP host built on `craft_biz::mcp` + `craft_mcp_connect::http`.
//!
//! Replaces the legacy hand-rolled JSON-RPC stdio loop with:
//! - Full MCP `2026-07-28`..`2024-11-05` negotiation, `instructions`, `ping`,
//!   bounded framing, BOM guard, and `notifications/cancelled`.
//! - Real MCP tool `annotations` on all 50 tools.
//! - Compact Core mode (`--compact`: 12 tools = 4 meta-tools + 8 core tools)
//!   vs Full mode (default / `--all-tools`: exact 50-tool manifest parity, with
//!   `find_commands`, `describe_command`, `call_command`, and `batch` callable by name).
//! - `resources/list` (SEP-1865 `ui://djcraft/dashboard.html`, `djcraft://status`),
//!   `resources/templates/list` (`djcraft://crate/{name}`), `resources/subscribe`
//!   + revision tracking, DJ workflow `prompts`, and `completion/complete`.
//! - Loopback Streamable HTTP (`--http`) via `craft_mcp_connect::http::spawn_http`.
//! - Preserves `djcraft-core::ipc` (`%LOCALAPPDATA%\djcraft\live.port`) untouched.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use craft_biz::confine::Confinement;
use craft_biz::mcp::{
    annotate_tool, CompletionRef, ParamCheck, Server, ServerOptions, ToolEffect, ToolHost,
    ToolMode, ToolOutput,
};
use craft_mcp_connect::http::{resolve_token, spawn_http, HttpConfig};
use djcraft_core::{Command, CrateQuery, CrateStore, DjOrchestrator};
use serde_json::{json, Value};

use crate::{dispatch, mcp_app, tools};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const CAMELOT_KEYS: &[&str] = &[
    "1A", "2A", "3A", "4A", "5A", "6A", "7A", "8A", "9A", "10A", "11A", "12A", "1B", "2B", "3B",
    "4B", "5B", "6B", "7B", "8B", "9B", "10B", "11B", "12B",
];

/// Runtime options for launching DJCraft's MCP server (stdio or Streamable HTTP).
#[derive(Debug, Clone, Default)]
pub struct McpRunConfig {
    pub compact: bool,
    pub all_tools: bool,
    pub structured: bool,
    pub param_check: ParamCheck,
    pub allow_paths: Vec<PathBuf>,
    pub require_allow_path: bool,
    pub http_bind: Option<String>,
    pub http_info_file: Option<PathBuf>,
    pub http_token_file: Option<PathBuf>,
}

/// DJCraft [`ToolHost`] implementation shared by stdio and Streamable HTTP transports.
pub struct DjCraftHost {
    orch: Mutex<DjOrchestrator>,
    confinement: Confinement,
    revision: u64,
}

impl DjCraftHost {
    pub fn new(confinement: Confinement) -> Self {
        Self {
            orch: Mutex::new(DjOrchestrator::new()),
            confinement,
            revision: 0,
        }
    }

    fn check_path_arg(&self, args: &Value, field: &str, write: bool) -> Result<(), String> {
        if self.confinement.0.is_none() {
            return Ok(());
        }
        let Some(raw) = args.get(field).and_then(Value::as_str) else {
            return Ok(());
        };
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
            || trimmed.starts_with("plex://")
        {
            return Ok(());
        }
        self.confinement.check(trimmed, write).map(|_| ())
    }

    /// Classify every DJCraft tool by its side-effect profile for MCP annotations.
    pub fn tool_effect(name: &str) -> ToolEffect {
        match name {
            mcp_app::TOOL_NAME
            | "djcraft_status"
            | "djcraft_plan_transition"
            | "djcraft_camelot_check"
            | "djcraft_commands"
            | "djcraft_mixxxxx_ping"
            | "djcraft_crates_list"
            | "djcraft_crate_smart_query"
            | "djcraft_crate_duplicates"
            | "djcraft_setlist_history"
            | "djcraft_analyze_audio"
            | "djcraft_stems_status"
            | "djcraft_models_status"
            | "djcraft_midi_led_ports"
            | "djcraft_audio_list"
            | "djcraft_config_show"
            | "djcraft_midi_list"
            | "djcraft_midi_rules"
            | "djcraft_crate_cues"
            | "djcraft_crate_id3_read"
            | "djcraft_dvs_probe"
            | "djcraft_link_probe"
            | "djcraft_live_status" => ToolEffect::ReadOnly,

            "djcraft_config_reset" => ToolEffect::Replaces,

            "djcraft_analyze_dettato"
            | "djcraft_mixxxxx_video"
            | "djcraft_crate_import"
            | "djcraft_crate_export"
            | "djcraft_setlist_export"
            | "djcraft_stems_separate"
            | "djcraft_midi_connect"
            | "djcraft_midi_import_xml"
            | "djcraft_crate_scan"
            | "djcraft_crate_id3_write"
            | "djcraft_crate_id3_batch_write"
            | "djcraft_dispatch"
            | "djcraft_load_file"
            | "djcraft_run_set"
            | "djcraft_room2"
            | "djcraft_lighting" => ToolEffect::Files,

            "djcraft_crate_analyze"
            | "djcraft_crate_id3_batch_read"
            | "djcraft_config_set"
            | "djcraft_midi_profile"
            | "djcraft_crate_create"
            | "djcraft_crate_set_cue"
            | "djcraft_deck_control"
            | "djcraft_mixer_control"
            | "djcraft_macro_record"
            | "djcraft_set_playback" => ToolEffect::Edits,

            _ => ToolEffect::Edits,
        }
    }

    fn run_tool(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        self.pre_call_check(name, args)?;
        let result = {
            let mut orch = self.orch.lock().unwrap_or_else(PoisonError::into_inner);
            dispatch::dispatch_tool(&mut orch, name, args)
        };
        let mutates = !matches!(Self::tool_effect(name), ToolEffect::ReadOnly)
            || (name == "djcraft_crate_id3_read"
                && args.get("import").and_then(Value::as_bool) == Some(true));
        if result.is_ok() && mutates {
            self.revision = self.revision.saturating_add(1);
        }
        result
    }
}

/// Complete annotated DJCraft 50-tool catalog in exact canonical order.
pub fn annotated_tools() -> Vec<Value> {
    tools::raw_tool_specs()
        .into_iter()
        .map(|def| {
            let eff = def["name"]
                .as_str()
                .map(DjCraftHost::tool_effect)
                .unwrap_or(ToolEffect::Edits);
            annotate_tool(def, eff)
        })
        .collect()
}

fn decode_uri_segment(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

impl ToolHost for DjCraftHost {
    fn server_name(&self) -> &str {
        "djcraft"
    }

    fn server_title(&self) -> Option<&str> {
        Some("DJCraft")
    }

    fn server_version(&self) -> &str {
        VERSION
    }

    fn instructions(&self) -> Option<String> {
        Some(
            "DJCraft 4-deck DJ workstation MCP server. Start with djcraft_status (headless \
             orchestrator), djcraft_live_status (running djcraft.exe GUI via live.port), or \
             djcraft_crates_list for SQLite crates. Meta-tools find_commands, describe_command, \
             call_command, and batch are callable by name in both full and --compact modes to \
             search, inspect, and pipeline all 50 tools. Read djcraft://status or \
             djcraft://crate/{name}, or open the interactive SEP-1865 console with \
             djcraft_dashboard."
                .into(),
        )
    }

    fn tools(&self) -> Vec<Value> {
        annotated_tools()
    }

    fn core_tool_names(&self) -> Vec<&str> {
        vec![
            "djcraft_status",
            "djcraft_live_status",
            mcp_app::TOOL_NAME,
            "djcraft_crates_list",
            "djcraft_deck_control",
            "djcraft_mixer_control",
            "djcraft_plan_transition",
            "djcraft_camelot_check",
        ]
    }

    fn pre_call_check(&self, name: &str, args: &Value) -> Result<(), String> {
        if self.confinement.0.is_none() {
            return Ok(());
        }
        match name {
            "djcraft_analyze_dettato" => {
                self.check_path_arg(args, "audio_path", false)?;
                self.check_path_arg(args, "output_dir", true)?;
                Ok(())
            }
            "djcraft_crate_import"
            | "djcraft_analyze_audio"
            | "djcraft_stems_separate"
            | "djcraft_stems_status"
            | "djcraft_midi_import_xml"
            | "djcraft_load_file"
            | "djcraft_run_set"
            | "djcraft_set_playback" => self.check_path_arg(args, "path", false),
            "djcraft_crate_export" | "djcraft_setlist_export" => {
                self.check_path_arg(args, "dest", true)
            }
            "djcraft_crate_scan" => self.check_path_arg(args, "folder", false),
            "djcraft_crate_cues" | "djcraft_crate_set_cue" | "djcraft_crate_id3_read" => {
                self.check_path_arg(args, "track_path", false)
            }
            "djcraft_crate_id3_write" => self.check_path_arg(args, "track_path", true),
            "djcraft_macro_record" => self.check_path_arg(args, "save_path", true),
            "djcraft_dispatch" => {
                if let Some(cmd) = args.get("command") {
                    if cmd.get("type").and_then(Value::as_str) == Some("analyze_track_dettato") {
                        self.check_path_arg(cmd, "audio_path", false)?;
                        self.check_path_arg(cmd, "output_dir", true)?;
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn is_local_only(&self, name: &str) -> bool {
        name == mcp_app::TOOL_NAME
    }

    fn is_dynamic_resource(&self, uri: &str) -> bool {
        !uri.starts_with("ui://")
    }

    fn call(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        if name == mcp_app::TOOL_NAME {
            let mut orch = self.orch.lock().unwrap_or_else(PoisonError::into_inner);
            return Ok(mcp_app::call_dashboard(&mut orch));
        }
        self.run_tool(name, args)
    }

    fn call_rich(&mut self, name: &str, args: &Value, opts: &ServerOptions) -> ToolOutput {
        if name == mcp_app::TOOL_NAME {
            let mut orch = self.orch.lock().unwrap_or_else(PoisonError::into_inner);
            let raw = mcp_app::call_dashboard(&mut orch);
            return ToolOutput {
                content: raw["content"].as_array().cloned().unwrap_or_default(),
                structured_content: raw.get("structuredContent").cloned(),
                is_error: false,
            };
        }
        match self.run_tool(name, args) {
            Ok(v) => ToolOutput::json_value(&v, opts.compact_json, opts.structured_content),
            Err(e) => ToolOutput::error_text(e),
        }
    }

    fn resources(&self) -> Vec<Value> {
        vec![
            mcp_app::resource_entry(),
            json!({
                "uri": "djcraft://status",
                "name": "DJCraft Console Status",
                "description": "Live DJCraft 4-deck orchestrator, transition plan, and crate summary snapshot (JSON).",
                "mimeType": "application/json"
            }),
        ]
    }

    fn resource_templates(&self) -> Vec<Value> {
        vec![json!({
            "uriTemplate": "djcraft://crate/{name}",
            "name": "DJCraft Crate Contents",
            "description": "Read-only JSON listing of a SQLite crate and its tracks by crate name or full path.",
            "mimeType": "application/json"
        })]
    }

    fn read_resource(&self, uri: &str) -> Result<Vec<Value>, String> {
        if uri == mcp_app::APP_URI {
            let res = mcp_app::resource_read(uri).map_err(|(_, msg)| msg)?;
            return Ok(res["contents"].as_array().cloned().unwrap_or_default());
        }
        if uri == "djcraft://status" {
            let (status, transition) = {
                let mut orch = self.orch.lock().unwrap_or_else(PoisonError::into_inner);
                let st = match orch.dispatch(Command::Status) {
                    Ok(out) => out.data,
                    Err(e) => json!({ "error": e.to_string() }),
                };
                let tr = match orch.dispatch(Command::PlanTransition) {
                    Ok(out) => out.data,
                    Err(e) => json!({ "error": e.to_string() }),
                };
                (st, tr)
            };
            let crates = CrateStore::open_default()
                .and_then(|s| s.list_crates())
                .map(|list| serde_json::to_value(list).unwrap_or_else(|_| json!([])))
                .unwrap_or_else(|_| json!([]));
            let payload = json!({
                "status": status,
                "transition": transition,
                "crate_count": crates.as_array().map(Vec::len).unwrap_or(0),
                "crates": crates
            });
            return Ok(vec![json!({
                "uri": uri,
                "mimeType": "application/json",
                "text": serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string())
            })]);
        }
        if let Some(raw_name) = uri.strip_prefix("djcraft://crate/") {
            let target = decode_uri_segment(raw_name);
            let trimmed = target.trim();
            if trimmed.is_empty() || trimmed.len() > 256 {
                return Err(format!("invalid crate resource name: {uri}"));
            }
            let store = CrateStore::open_default().map_err(|e| e.to_string())?;
            let crates = store.list_crates().map_err(|e| e.to_string())?;
            let lower = trimmed.to_ascii_lowercase();
            let node = crates
                .iter()
                .find(|c| c.full_path == trimmed || c.name == trimmed)
                .or_else(|| {
                    crates.iter().find(|c| {
                        c.full_path.to_ascii_lowercase() == lower
                            || c.name.to_ascii_lowercase() == lower
                    })
                })
                .ok_or_else(|| format!("unknown crate resource: {uri}"))?;
            let tracks = store
                .query_tracks(&CrateQuery {
                    crate_id: Some(node.id),
                    include_subcrates: false,
                    ..Default::default()
                })
                .map_err(|e| e.to_string())?;
            let payload = json!({
                "crate": node,
                "track_count": tracks.len(),
                "tracks": tracks
            });
            return Ok(vec![json!({
                "uri": uri,
                "mimeType": "application/json",
                "text": serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string())
            })]);
        }
        Err(format!("unknown resource: {uri}"))
    }

    fn revision(&self) -> u64 {
        self.revision
    }

    fn prompts(&self) -> Vec<Value> {
        vec![
            json!({
                "name": "plan-transition",
                "description": "Plan a harmonic and tempo-matched transition between two decks using Camelot compatibility and crate search.",
                "arguments": [
                    { "name": "key_a", "description": "Optional Camelot key for Deck A (e.g. 8A)", "required": false },
                    { "name": "key_b", "description": "Optional Camelot key for Deck B (e.g. 9A)", "required": false },
                    { "name": "target_bpm", "description": "Optional target BPM for the mix", "required": false }
                ]
            }),
            json!({
                "name": "prep-crate",
                "description": "Inspect a DJCraft crate, find duplicates, review cues, and prepare tracks for a live set.",
                "arguments": [
                    { "name": "crate", "description": "Crate name or path from djcraft_crates_list", "required": true }
                ]
            }),
            json!({
                "name": "live-set-check",
                "description": "Pre-gig readiness check across live GUI decks, audio devices, MIDI controllers, stem models, and lighting.",
                "arguments": [
                    { "name": "scope", "description": "Optional focus area: all, audio, midi, stems, or lighting", "required": false }
                ]
            }),
        ]
    }

    fn get_prompt(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        match name {
            "plan-transition" => {
                let key_a = args
                    .get("key_a")
                    .and_then(Value::as_str)
                    .unwrap_or("current Deck A");
                let key_b = args
                    .get("key_b")
                    .and_then(Value::as_str)
                    .unwrap_or("current Deck B");
                let bpm = args
                    .get("target_bpm")
                    .and_then(Value::as_str)
                    .unwrap_or("current deck tempo");
                Ok(json!({
                    "description": "Harmonic DJ transition planning workflow",
                    "messages": [{
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": format!(
                                "Plan a DJ transition (key_a: {key_a}, key_b: {key_b}, target_bpm: {bpm}). \
                                 Check djcraft_status or djcraft_live_status, call djcraft_plan_transition \
                                 and djcraft_camelot_check, and suggest compatible bridge tracks via \
                                 djcraft_crate_smart_query with phrase length and EQ swap cues."
                            )
                        }
                    }]
                }))
            }
            "prep-crate" => {
                let crate_name = args.get("crate").and_then(Value::as_str).unwrap_or("");
                Ok(json!({
                    "description": format!("Crate preparation workflow for {crate_name}"),
                    "messages": [{
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": format!(
                                "Prepare crate `{crate_name}` for a gig. Read djcraft://crate/{crate_name}, \
                                 check djcraft_crate_duplicates, inspect hot cues with djcraft_crate_cues, \
                                 and report any unanalyzed tracks that need djcraft_crate_analyze or \
                                 djcraft_crate_id3_read."
                            )
                        }
                    }]
                }))
            }
            "live-set-check" => {
                let scope = args.get("scope").and_then(Value::as_str).unwrap_or("all");
                Ok(json!({
                    "description": "Pre-gig live booth readiness checklist",
                    "messages": [{
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": format!(
                                "Run a DJCraft pre-gig readiness check (scope: {scope}). Use batch or \
                                 individual calls to inspect djcraft_live_status, djcraft_audio_list, \
                                 djcraft_midi_list, djcraft_models_status, and djcraft_lighting \
                                 (action='status'), then summarize any missing hardware or setup blockers."
                            )
                        }
                    }]
                }))
            }
            other => Err(format!("unknown prompt `{other}`")),
        }
    }

    fn complete(&mut self, reference: CompletionRef<'_>, arg: &str, value: &str) -> Vec<String> {
        let lower = value.to_ascii_lowercase();
        match (reference, arg) {
            (CompletionRef::Prompt("live-set-check"), "scope") => {
                ["all", "audio", "midi", "stems", "lighting"]
                    .into_iter()
                    .filter(|s| s.starts_with(&lower))
                    .map(str::to_string)
                    .collect()
            }
            (CompletionRef::Prompt("plan-transition"), "key_a" | "key_b") => {
                let upper = value.to_ascii_uppercase();
                CAMELOT_KEYS
                    .iter()
                    .copied()
                    .filter(|k| k.starts_with(&upper))
                    .map(str::to_string)
                    .collect()
            }
            (CompletionRef::Prompt("prep-crate"), "crate")
            | (CompletionRef::Resource("djcraft://crate/{name}"), "name") => {
                let Ok(store) = CrateStore::open_default() else {
                    return Vec::new();
                };
                let Ok(crates) = store.list_crates() else {
                    return Vec::new();
                };
                let mut names: Vec<String> = crates
                    .into_iter()
                    .map(|c| c.full_path)
                    .filter(|n| n.to_ascii_lowercase().starts_with(&lower))
                    .collect();
                names.sort();
                names.dedup();
                names
            }
            _ => Vec::new(),
        }
    }
}

fn env_truthy(var: &str) -> bool {
    std::env::var(var).ok().is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// Build the configured MCP [`Server`] and run either stdio or Streamable HTTP (`--http`).
pub fn run_mcp(cfg: McpRunConfig) -> Result<(), String> {
    let confinement = if cfg.require_allow_path {
        Confinement::roots_required(&cfg.allow_paths)?
    } else if !cfg.allow_paths.is_empty() {
        Confinement::roots(&cfg.allow_paths)?
    } else {
        Confinement::unrestricted()
    };

    let tool_mode = if cfg.all_tools {
        ToolMode::All
    } else if cfg.compact {
        ToolMode::Core
    } else if env_truthy("DJCRAFT_MCP_ALL_TOOLS") {
        ToolMode::All
    } else if env_truthy("DJCRAFT_MCP_COMPACT") {
        ToolMode::Core
    } else {
        ToolMode::All
    };

    let options = ServerOptions {
        param_check: cfg.param_check,
        tool_mode,
        structured_content: cfg.structured,
        compact_json: tool_mode == ToolMode::Core,
        expose_meta_tools: false,
        strict_request_ids: false,
    };

    let mut server = Server::new(DjCraftHost::new(confinement), options);

    if let Some(bind) = cfg.http_bind {
        let token = resolve_token(cfg.http_token_file.as_deref(), "DJCRAFT_MCP_TOKEN")?;
        let running = spawn_http(
            server,
            HttpConfig {
                bind,
                token,
                info_file: cfg.http_info_file,
            },
        )?;
        running.wait();
        Ok(())
    } else {
        eprintln!("[djcraft-mcp] Starting MCP stdio loop");
        server
            .serve_stdio()
            .map_err(|e| format!("MCP stdio error: {e}"))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn all_50_tools_annotated_and_compact_mode_reduces_listing() {
        let all = annotated_tools();
        assert_eq!(all.len(), 50, "exact 50-tool manifest parity");
        assert_eq!(all[0]["name"], mcp_app::TOOL_NAME);
        assert_eq!(all[1]["name"], "djcraft_status");
        assert_eq!(all[49]["name"], "djcraft_lighting");

        for t in &all {
            assert!(
                t["annotations"]["readOnlyHint"].is_boolean(),
                "missing readOnlyHint on {}",
                t["name"]
            );
            assert!(
                t["annotations"]["destructiveHint"].is_boolean(),
                "missing destructiveHint on {}",
                t["name"]
            );
            assert!(
                t["annotations"]["openWorldHint"].is_boolean(),
                "missing openWorldHint on {}",
                t["name"]
            );
        }

        let status = all.iter().find(|t| t["name"] == "djcraft_status").unwrap();
        assert_eq!(status["annotations"]["readOnlyHint"], true);
        assert_eq!(status["annotations"]["destructiveHint"], false);

        let deck_ctl = all
            .iter()
            .find(|t| t["name"] == "djcraft_deck_control")
            .unwrap();
        assert_eq!(deck_ctl["annotations"]["readOnlyHint"], false);
        assert_eq!(deck_ctl["annotations"]["destructiveHint"], false);

        let reset = all
            .iter()
            .find(|t| t["name"] == "djcraft_config_reset")
            .unwrap();
        assert_eq!(reset["annotations"]["readOnlyHint"], false);
        assert_eq!(reset["annotations"]["destructiveHint"], true);
        assert_eq!(reset["annotations"]["openWorldHint"], false);

        let export = all
            .iter()
            .find(|t| t["name"] == "djcraft_crate_export")
            .unwrap();
        assert_eq!(export["annotations"]["readOnlyHint"], false);
        assert_eq!(export["annotations"]["destructiveHint"], true);
        assert_eq!(export["annotations"]["openWorldHint"], true);

        let mut full_srv = Server::new(
            DjCraftHost::new(Confinement::unrestricted()),
            ServerOptions::default(),
        );
        let full_list = full_srv
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap();
        assert_eq!(full_list["result"]["tools"].as_array().unwrap().len(), 50);

        let mut compact_srv = Server::new(
            DjCraftHost::new(Confinement::unrestricted()),
            ServerOptions {
                tool_mode: ToolMode::Core,
                compact_json: true,
                ..ServerOptions::default()
            },
        );
        let compact_list = compact_srv
            .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
            .unwrap();
        let count = compact_list["result"]["tools"].as_array().unwrap().len();
        assert_eq!(count, 12, "4 meta-tools + 8 core tools");

        let found = compact_srv
            .handle_line(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"find_commands","arguments":{"query":"lighting dmx"}}}"#)
            .unwrap();
        assert!(found["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("djcraft_lighting"));
    }

    #[test]
    fn initialize_exposes_instructions_templates_prompts_and_completions() {
        let mut srv = Server::new(
            DjCraftHost::new(Confinement::unrestricted()),
            ServerOptions::default(),
        );
        let init = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#)
            .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(init["result"]["serverInfo"]["name"], "djcraft");
        assert!(init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("find_commands"));
        assert_eq!(
            init["result"]["capabilities"]["resources"]["subscribe"],
            true
        );
        assert!(init["result"]["capabilities"]["prompts"].is_object());
        assert!(init["result"]["capabilities"]["completions"].is_object());

        let res_list = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"resources/list"}"#)
            .unwrap();
        let uris: Vec<&str> = res_list["result"]["resources"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["uri"].as_str())
            .collect();
        assert!(uris.contains(&mcp_app::APP_URI));
        assert!(uris.contains(&"djcraft://status"));

        let tpls = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":3,"method":"resources/templates/list"}"#)
            .unwrap();
        assert_eq!(
            tpls["result"]["resourceTemplates"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            tpls["result"]["resourceTemplates"][0]["uriTemplate"],
            "djcraft://crate/{name}"
        );

        let status_read = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":4,"method":"resources/read","params":{"uri":"djcraft://status"}}"#)
            .unwrap();
        assert!(status_read["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("transition"));

        let ui_read = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"ui://djcraft/dashboard.html"}}"#)
            .unwrap();
        assert_eq!(
            ui_read["result"]["contents"][0]["mimeType"],
            mcp_app::APP_MIME
        );

        let prompts = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":6,"method":"prompts/list"}"#)
            .unwrap();
        assert_eq!(prompts["result"]["prompts"].as_array().unwrap().len(), 3);

        let pr = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":7,"method":"prompts/get","params":{"name":"prep-crate","arguments":{"crate":"Techno"}}}"#)
            .unwrap();
        assert!(pr["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("Techno"));

        let comp_scope = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":8,"method":"completion/complete","params":{"ref":{"type":"ref/prompt","name":"live-set-check"},"argument":{"name":"scope","value":"li"}}}"#)
            .unwrap();
        assert_eq!(
            comp_scope["result"]["completion"]["values"],
            json!(["lighting"])
        );

        let comp_key = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":9,"method":"completion/complete","params":{"ref":{"type":"ref/prompt","name":"plan-transition"},"argument":{"name":"key_a","value":"12"}}}"#)
            .unwrap();
        assert_eq!(
            comp_key["result"]["completion"]["values"],
            json!(["12A", "12B"])
        );
    }

    #[test]
    fn find_commands_batch_dry_run_and_strict_param_check_work() {
        let mut srv = Server::new(
            DjCraftHost::new(Confinement::unrestricted()),
            ServerOptions {
                param_check: ParamCheck::Strict,
                ..ServerOptions::default()
            },
        );

        let bad = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"djcraft_camelot_check","arguments":{"key_a":"8A","key_z":"9A"}}}"#)
            .unwrap();
        assert_eq!(bad["result"]["isError"], true);
        assert!(bad["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("did you mean"));

        let good = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"djcraft_camelot_check","arguments":{"key_a":"8A","key_b":"9A"}}}"#)
            .unwrap();
        assert_eq!(good["result"]["isError"], false);

        let dry = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"batch","arguments":{"commands":[{"command":"djcraft_status","params":{}},{"command":"djcraft_camelot_check","params":{"key_a":"8A","key_b":"9A"}}],"dry_run":true,"timings":true},"_meta":{"progressToken":"dj1"}}}"#)
            .unwrap();
        assert_eq!(dry["result"]["isError"], false);
        assert!(srv
            .drain_notifications()
            .iter()
            .any(|n| n["method"] == "notifications/progress"));
    }

    #[test]
    fn dashboard_sep1865_rich_output_and_local_only() {
        let host = DjCraftHost::new(Confinement::unrestricted());
        assert!(host.is_local_only(mcp_app::TOOL_NAME));
        assert!(!host.is_local_only("djcraft_status"));
        assert!(!host.is_dynamic_resource(mcp_app::APP_URI));
        assert!(host.is_dynamic_resource("djcraft://status"));
        assert!(host.is_dynamic_resource("djcraft://crate/Demo"));

        let mut srv = Server::new(host, ServerOptions::default());
        let resp = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"djcraft_dashboard","arguments":{}}}"#)
            .unwrap();
        assert_eq!(resp["result"]["isError"], false);
        assert!(resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("DJCraft console ready"));
        assert!(resp["result"]["structuredContent"]["status"].is_object());
        assert!(resp["result"]["structuredContent"]["transition"].is_object());
        assert!(resp["result"]["structuredContent"]["crates"].is_array());
    }

    #[test]
    fn confinement_blocks_paths_outside_allowed_roots() {
        let root = std::env::temp_dir();
        let conf = Confinement::roots(&[root]).unwrap();
        let mut srv = Server::new(DjCraftHost::new(conf), ServerOptions::default());

        // Non-path read-only tools still succeed under confinement.
        let ok = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"djcraft_status","arguments":{}}}"#)
            .unwrap();
        assert_eq!(ok["result"]["isError"], false);

        // Path traversal / outside-root write is rejected before dispatch.
        let blocked = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"djcraft_crate_export","arguments":{"format":"serato","crate_id":1,"dest":"../escape.crate"}}}"#)
            .unwrap();
        assert_eq!(blocked["result"]["isError"], true);
    }

    #[test]
    fn revision_stays_unchanged_on_read_only_and_bumps_on_edits() {
        let mut host = DjCraftHost::new(Confinement::unrestricted());
        assert_eq!(host.revision(), 0);
        assert!(host.call("djcraft_status", &json!({})).is_ok());
        assert_eq!(host.revision(), 0);
        assert!(host
            .call(
                "djcraft_midi_profile",
                &json!({ "profile": "reloop-ready" })
            )
            .is_ok());
        assert_eq!(host.revision(), 1);
    }
}
