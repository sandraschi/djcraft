# DJCraft User Guide

Welcome to DJCraft, a local-first 4-deck audio and video DJ workstation written in pure Rust. This guide is written for DJs: it shows you where things are and how to get work done, one task at a time. You do not need to read it in order.

![DJCraft Live Console in Battle Dark skin](../images/djcraft-battle.png)

## Start here

1. [Getting started](getting-started.md): install DJCraft, check your sound output, mix two tracks and record a short set.
2. [The workspace](workspace.md): menus, workspaces, booth layouts, skins, Settings and the command palette (`Ctrl+K`).

## Performing and preparing sets

3. [Mixing, decks, stems and recording](mixing-and-decks.md): 4 decks, 3-band RGB waveforms, vinyl scratching, Keylock, stems, FX, sampler, headphone PFL and WAV/FLAC recording.
4. [Crates, harmonic prep and library import](crates-and-gig-prep.md): 2-pane Crates workspace, BPM and Camelot analysis, smart crates, hot cues, Auto-DJ, Plex and importing from Serato, Rekordbox, VirtualDJ, Traktor and Mixxx.
5. [MIDI controllers, DVS and live bridges](midi-dvs-and-bridges.md): hardware MIDI profiles, MIDI Learn, DVS timecode vinyl, UDP Link sync, iPad Touch Remote, SynthCraft bridge, AI Lighting and Booth Chat.

## Automation and help

6. [Working headless (CLI and MCP)](working-headless.md): startup flags, `djcraft-cli` batch commands and the `djcraft-mcp` server for AI assistants.
7. [Troubleshooting, FAQ and shortcuts](troubleshooting-and-faq.md): quick fixes for sound, PFL, FFmpeg, stems, backups and the full keyboard shortcut reference.

## About this guide

- Every chapter here focuses on practical user tasks. Developer plans and technical references stay in the parent `docs/` folder (such as [CLI_AND_MCP.md](../CLI_AND_MCP.md) and [LIGHTING_AND_LASER_GUIDE.md](../LIGHTING_AND_LASER_GUIDE.md)).
- The same chapters also build the offline PDF and EPUB 3 Owner's Manual in `docs/booklet/`.
- On Windows, shortcuts use `Ctrl` and `Alt`. Press `F1` inside DJCraft at any time to view the keyboard shortcuts, or `Ctrl+K` to search every command.
