#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]
#![recursion_limit = "256"]
//! DJCraft MCP Server (`craft_biz::mcp` + `craft_mcp_connect::http`).
//!
//! Launches directly as an MCP stdio server with zero arguments (preserving
//! `mcpb/manifest.json` `"args": []`), or with `--mcp`, `mcp`, `--compact`,
//! `--http`, and `mcp setup`.

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use craft_biz::confine::Confinement;
use craft_biz::mcp::ParamCheck;
use craft_biz::mcp_setup::{run_setup, ClientKind, ServerEntry, SetupAction, SetupOptions};
use serde_json::json;

mod dispatch;
mod mcp_app;
mod mcp_guard;
mod mcp_host;
mod tools;

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Parser, Debug)]
#[command(name = "djcraft-mcp")]
#[command(
    about = "DJCraft: 4-Deck Workstation MCP Server (stdio + loopback Streamable HTTP)",
    version = VERSION
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
    /// Run as MCP stdio server (default when invoked with no arguments)
    #[arg(long)]
    mcp: bool,
    /// Compact Core tool mode (12 tools: 4 meta-tools + 8 core tools; cuts token cost)
    #[arg(long, global = true)]
    compact: bool,
    /// List all 50 tools explicitly (overrides DJCRAFT_MCP_COMPACT)
    #[arg(long, global = true)]
    all_tools: bool,
    /// Include structuredContent on every tool reply (for programmatic clients)
    #[arg(long, global = true)]
    structured: bool,
    /// Argument validation level: off (default), warn, or strict
    #[arg(long, global = true, default_value = "off")]
    param_check: String,
    /// Allow MCP file tools to reach DIR (repeatable)
    #[arg(long = "allow-path", global = true)]
    allow_paths: Vec<PathBuf>,
    /// Fail at startup if no usable --allow-path is given
    #[arg(long, global = true)]
    require_allow_path: bool,
    /// Serve MCP Streamable HTTP on loopback HOST:PORT (e.g. 127.0.0.1:8765)
    #[arg(long, global = true)]
    http: Option<String>,
    /// Write Streamable HTTP {url, token, pid} metadata JSON to PATH (required for generated tokens)
    #[arg(long, global = true)]
    http_info_file: Option<PathBuf>,
    /// Read explicit Streamable HTTP Bearer token from PATH (or set DJCRAFT_MCP_TOKEN)
    #[arg(long, global = true)]
    http_token_file: Option<PathBuf>,
}

#[derive(Subcommand, Debug)]
enum McpAction {
    /// Atomically configure installed AI clients (Antigravity, Claude, Cursor, OpenCode, Codex, ...)
    Setup {
        /// Preview changes without writing any client config file
        #[arg(long)]
        dry_run: bool,
        /// Target only one client (antigravity, claude-desktop, claude-code, cursor, opencode, codex, gemini, windsurf, vscode, copilot, zed)
        #[arg(long)]
        client: Option<String>,
        /// Overwrite existing custom entries
        #[arg(long)]
        force: bool,
        /// Remove managed DJCraft entries instead of adding them
        #[arg(long)]
        remove: bool,
    },
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Run MCP server (stdio or --http) or `mcp setup` to configure AI clients
    Mcp {
        #[command(subcommand)]
        action: Option<McpAction>,
    },
}

fn build_mcp_config(cli: &Cli) -> Result<mcp_host::McpRunConfig, String> {
    let param_check = ParamCheck::parse(&cli.param_check)?;
    Ok(mcp_host::McpRunConfig {
        compact: cli.compact,
        all_tools: cli.all_tools,
        structured: cli.structured,
        param_check,
        allow_paths: cli.allow_paths.clone(),
        require_allow_path: cli.require_allow_path,
        http_bind: cli.http.clone(),
        http_info_file: cli.http_info_file.clone(),
        http_token_file: cli.http_token_file.clone(),
    })
}

/// The start options a client is registered with: the same ones `mcp setup` was given, so a
/// folder lock is not lost on the way.
fn client_args(cli: &Cli) -> Result<Vec<String>, String> {
    ParamCheck::parse(&cli.param_check)?;
    let mut args = Vec::new();
    for (on, flag) in [
        (cli.compact, "--compact"),
        (cli.all_tools, "--all-tools"),
        (cli.structured, "--structured"),
        (cli.require_allow_path, "--require-allow-path"),
    ] {
        if on {
            args.push(flag.to_string());
        }
    }
    if cli.param_check != "off" {
        args.push("--param-check".to_string());
        args.push(cli.param_check.clone());
    }
    // Checked here, so a wrong folder is noticed now and not when the client starts.
    let lock = if cli.require_allow_path {
        Confinement::roots_required(&cli.allow_paths)?
    } else {
        Confinement::roots(&cli.allow_paths)?
    };
    for root in lock.0.unwrap_or_default() {
        args.push("--allow-path".to_string());
        args.push(root.display().to_string());
    }
    Ok(args)
}

fn run_mcp_setup(
    dry_run: bool,
    client: Option<String>,
    force: bool,
    remove: bool,
    args: Vec<String>,
) -> Result<(), String> {
    let filter = match client {
        Some(ref c) => Some(ClientKind::parse(c)?),
        None => None,
    };
    let exe = std::env::current_exe()
        .map(|p| craft_biz::confine::plain(p).display().to_string())
        .unwrap_or_else(|_| "djcraft-mcp".to_string());
    let entry = ServerEntry {
        server_name: "djcraft".to_string(),
        command: exe,
        args,
    };
    let opts = SetupOptions {
        dry_run,
        force,
        remove,
    };
    let mut report = Vec::new();
    let mut left = Vec::new();
    for res in run_setup(&entry, filter, &opts) {
        match res {
            Ok(out) => {
                if matches!(
                    out.action,
                    SetupAction::SkippedCustom | SetupAction::SkippedUnparseable
                ) {
                    left.push(out.client.to_string());
                }
                report.push(json!({
                    "server": entry.server_name,
                    "client": out.client,
                    "config_path": out.config_path,
                    "action": out.action,
                    "detail": out.detail,
                }));
            }
            Err(err) => {
                left.push(err.clone());
                report.push(json!({
                    "server": entry.server_name,
                    "error": err,
                }));
            }
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({ "dry_run": dry_run, "results": report }))
            .unwrap_or_default()
    );
    if left.is_empty() {
        return Ok(());
    }
    Err(format!(
        "left as they were: {}. An entry with other options (such as another folder lock) is only replaced or removed with --force.",
        left.join(", ")
    ))
}

fn main() {
    let cli = Cli::parse();

    match &cli.command {
        Some(Commands::Mcp {
            action:
                Some(McpAction::Setup {
                    dry_run,
                    client,
                    force,
                    remove,
                }),
        }) => {
            if cli.mcp || cli.http.is_some() {
                eprintln!("--mcp and --http cannot be combined with `djcraft-mcp mcp setup`");
                std::process::exit(2);
            }
            // Removing needs no valid folders: the locked one may be gone by now.
            let args = if *remove {
                Ok(client_args(&cli).unwrap_or_default())
            } else {
                client_args(&cli)
            };
            let done = args
                .and_then(|args| run_mcp_setup(*dry_run, client.clone(), *force, *remove, args));
            if let Err(e) = done {
                eprintln!("mcp setup error: {e}");
                std::process::exit(1);
            }
        }
        None | Some(Commands::Mcp { action: None }) => {
            if let Err(e) = build_mcp_config(&cli).and_then(mcp_host::run_mcp) {
                eprintln!("djcraft-mcp error: {e}");
                std::process::exit(1);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn cli_accepts_bare_zero_arg_and_mcp_aliases() {
        let bare = Cli::try_parse_from(["djcraft-mcp"]).unwrap();
        assert!(bare.command.is_none());
        assert!(!bare.mcp);
        assert!(!bare.compact);
        assert!(bare.http.is_none());

        let flag = Cli::try_parse_from(["djcraft-mcp", "--mcp", "--compact"]).unwrap();
        assert!(flag.mcp);
        assert!(flag.compact);

        let sub = Cli::try_parse_from([
            "djcraft-mcp",
            "mcp",
            "--structured",
            "--param-check",
            "strict",
            "--http",
            "127.0.0.1:0",
            "--http-info-file",
            "info.json",
        ])
        .unwrap();
        assert!(matches!(sub.command, Some(Commands::Mcp { action: None })));
        let cfg = build_mcp_config(&sub).unwrap();
        assert!(cfg.structured);
        assert_eq!(cfg.param_check, ParamCheck::Strict);
        assert_eq!(cfg.http_bind.as_deref(), Some("127.0.0.1:0"));
    }

    #[test]
    fn mcp_setup_uses_bare_args_unless_options_are_given() {
        let args = |given: &[&str]| {
            let all = ["djcraft-mcp", "mcp", "setup", "--dry-run"];
            client_args(&Cli::try_parse_from(all.iter().chain(given)).unwrap())
        };
        assert!(args(&[]).unwrap().is_empty());
        assert_eq!(args(&["--compact"]).unwrap(), ["--compact"]);
        assert!(args(&["--param-check", "sometimes"]).is_err());
    }
}
