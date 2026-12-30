# Working headless (CLI and MCP)

DJCraft's GUI (`djcraft.exe`), CLI (`djcraft-cli.exe`) and MCP server (`djcraft-mcp.exe`) all share the same L1 `Command::dispatch` engine. Everything you can click in the booth can be scripted from a terminal or driven by an AI assistant.

## GUI startup flags (`djcraft.exe`)

Launch directly into a specific view, skin or verification mode:

```powershell
djcraft.exe --smoke
djcraft.exe --home
djcraft.exe --welcome
djcraft.exe --booth-crate
djcraft.exe --crates
djcraft.exe --settings
djcraft.exe --four-deck --skin battle
```

Skin values include `battle`, `club`, `midnight`, `carbon`, `pink`, `daylight`, `warm-vintage`, `warm-vintage-3d`, `warm-vintage-painted`, or a path to a custom `.json` skin file.

## Command-line tool (`djcraft-cli`)

Every `djcraft-cli` command outputs structured JSON, making it straightforward to pipe into PowerShell, `jq` or Python scripts.

### Library and gig prep

```powershell
djcraft-cli crate-list
djcraft-cli crate-create "Friday Warmup"
djcraft-cli crate-scan "C:\Music\House" --crate-id 1
djcraft-cli crate-analyze --crate-id 1
djcraft-cli analyze-audio "C:\Music\House\track01.flac"
djcraft-cli camelot 8A 9A
```

### Library import, export and Plex

```powershell
djcraft-cli crate-import-rekordbox "C:\Exports\rekordbox.xml"
djcraft-cli crate-export-rekordbox "C:\Exports\out.xml" --crate-id 1
djcraft-cli crate-import-serato "C:\Serato\Subcrates\house.crate"
djcraft-cli crate-import-vdj "C:\VDJ\house.vdjfolder"
djcraft-cli music-sources
djcraft-cli plex-check
djcraft-cli plex-import --from-server
```

### Live booth control (IPC to running `djcraft.exe`)

```powershell
djcraft-cli live-status
djcraft-cli load a "C:\Music\House\track01.flac"
djcraft-cli play a
djcraft-cli sync
djcraft-cli crossfader 0.0
djcraft-cli volume a 0.85
djcraft-cli pfl b
djcraft-cli stop-all
```

### Audio, MIDI, DVS and config

```powershell
djcraft-cli audio-list
djcraft-cli midi-list
djcraft-cli midi-connect
djcraft-cli dvs-probe --carrier 1k --ms 1000
djcraft-cli link-probe --bpm 124 --ms 1000
djcraft-cli config-show
djcraft-cli config-set skin daylight
```

For the full flag-by-flag reference, see [docs/CLI_AND_MCP.md](../CLI_AND_MCP.md).

## MCP server for AI assistants (`djcraft-mcp`)

`djcraft-mcp.exe` runs over stdio JSON-RPC 2.0 and exposes the full DJCraft toolset (crate management, harmonic transition planning, parallel analysis, MIDI/DVS probes, live deck/mixer control, setlist export and SynthCraft/lighting hooks) to Claude, Cursor, Antigravity or OpenCode.

Add it to your MCP client config pointing at `djcraft-mcp.exe` with no arguments (stdio transport). For tool schemas and examples, see [docs/AI_FLEET_AND_MCP.md](../AI_FLEET_AND_MCP.md) and [docs/CLI_AND_MCP.md](../CLI_AND_MCP.md).
