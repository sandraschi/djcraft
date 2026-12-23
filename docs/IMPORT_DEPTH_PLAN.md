# Import Depth Plan (2026-12-23)

Status (2026-12-23): phases 0-4 and the wiring of phase 6 are done. Phases 1 and 2 were checked against real libraries; phases 3 and 4 have fixture tests only. Phase 5 is done with an own reader (decision below), checked against public sample exports; its cue reading has fixture tests only. Phase 7 is done as far as it can be without hands on a controller (note in its section). Closes `docs/gaps.md` item 8 when complete.

## Goal

A DJ who arrives from another application gets the whole library, not only playlists: every
track with its BPM, key, rating, hot cues and beatgrid anchor, plus the playlist and crate
tree. Today DJCraft reads Serato `.crate` files, VirtualDJ `.vdjfolder` and M3U, rekordbox XML
and Traktor NML. Missing: the Mixxx database, VirtualDJ `database.xml`, Serato `database V2`,
Engine DJ, rekordbox device exports, and the script half of Mixxx controller mappings.

## What was found on this machine (read-only, 2026-12-23)

| Source | Where | Content | Use |
|---|---|---|---|
| Mixxx | `%LOCALAPPDATA%\Mixxx\mixxxdb.sqlite` | 12,909 tracks; 232 with BPM, 3 with key; no user playlists or crates; 4 cue rows (intro, outro, main cue), no hot cues | Real-data test for scale; too thin for cues and playlists |
| VirtualDJ | `E:\VirtualDJ\database.xml` | 3 songs, one with scan data and 5 points (4 automix, 1 beatgrid) | Real-data test for format quirks |
| VirtualDJ | `%LOCALAPPDATA%\VirtualDJ` | no `database.xml`; folders only | Shows the database is per drive |
| Serato, Engine DJ, rekordbox | not present | - | Fixtures only |

Facts taken from these files, not from memory:

- VirtualDJ stores tempo as seconds per beat (`Bpm="0.404229"` is 148.4 BPM) and keeps one
  `database.xml` per drive, in `<drive>:\VirtualDJ\`.
- Mixxx cue positions are in stereo samples: seconds = `position / (samplerate * 2)`.
- Mixxx hides its internal playlists (`hidden` is 1 or 2); only `hidden = 0` are the user's.

## Limits of the current library that the importers hit

1. `CrateStore::upsert_track` reads the ID3 tag of every file it touches. Fine for a crate,
   minutes for 12,909 tracks.
2. Hot cues: storage and API accept 4 slots; other applications have 8.
3. No columns for album, year, comment, play count or colour.
4. An incoming BPM or key overwrites the one DJCraft analysed itself.
5. The database is not in WAL mode, so a long import on a worker thread can make the UI wait.

## Phase 0 - shared import layer

New module `djcraft-core/src/library_import/` (one file per source, none above 600 lines).

- `ImportedTrack { path, title, artist, album, genre, year, comment, bpm, key, duration,
  rating, play_count, grid_anchor_sec, cues: Vec<ImportedCue> }`,
  `ImportedCue { slot, position_sec, label, color }`,
  `ImportedPlaylist { path: "Folder/Sub/Name", tracks: Vec<path> }`,
  `ImportedLibrary { source, tracks, playlists, warnings }`.
- Every source is a pure function `read_*(...) -> ImportedLibrary`. Reading never writes to
  the source: SQLite sources are opened read-only, files are only read.
- `CrateStore::apply_import(&ImportedLibrary, ImportOptions) -> ImportOutcome` writes
  everything in one transaction, without per-track tag reads.
- Merge rule: an imported value fills an empty field and never replaces one DJCraft analysed
  or the user set. Imported cues are written only for tracks that have no cues yet. Running
  the same import twice changes nothing.
- Schema, by `ALTER TABLE ... ADD COLUMN` when missing: `album`, `year`, `comment`,
  `play_count`, `imported_from`. Cue storage accepts slots 0..8; decks keep showing the first
  4 until the pad UI is widened (separate work, noted in `gaps.md`).
- Key normalisation to Camelot in one place (musical notation, Open Key, Traktor and
  rekordbox numbering), reusing `tonality_to_camelot` and `traktor_key_to_camelot`.
- `ImportOutcome { tracks_new, tracks_updated, playlists, cues, missing_files, warnings }`.
  `missing_files` counts tracks whose file is not on disk; they are imported anyway and
  counted, so a library on an unplugged drive is not silently dropped.
- `ImportOptions { dry_run }`: a dry run returns the outcome without writing. The wizard and
  CLI show it before the real import.
- WAL mode on open.
- Tracks that are in no playlist land in the crate `Imported/<App>/All Tracks`; playlists and
  crates land under `Imported/<App>/...` with their folder tree.

Tests: merge rule, repeat import, dry run, cue slots, schema migration on an old database.

## Phase 1 - Mixxx database

- Tables: `library` joined to `track_locations`, skipping `mixxx_deleted = 1` and
  `fs_deleted = 1`; `Playlists` with `hidden = 0` and `PlaylistTracks` in `position` order;
  `crates` and `crate_tracks`; `cues` with `type = 1` (hot cue) and `hotcue` 0..7.
- Fields: artist, title, album, genre, year, comment, duration, bpm, key text, rating (0..5),
  times played, cue label and colour.
- Beatgrid: the `beats` blob is a protobuf; phase 1 takes BPM only and leaves the anchor to
  DJCraft's own analysis. Stated as partial.
- Verify: unit tests on a database built in the test with the real schema; then a dry run and
  a real import of the 12,909-track library on this machine into a copy of `crates.db`, with
  counts and elapsed time reported.

## Phase 2 - VirtualDJ `database.xml`

- Discovery: `%LOCALAPPDATA%\VirtualDJ`, `Documents\VirtualDJ`, and `<drive>:\VirtualDJ` on
  every drive.
- `Song FilePath`; `Tags` (Author, Title, Album, Genre, Year, Stars); `Infos` (SongLength,
  PlayCount); `Comment`; `Scan` (`Bpm` as seconds per beat, `Phase` as grid anchor, `Key`);
  `Poi Type="cue"` with `Num`, `Name`, `Pos` as hot cues. Loops, automix and remix points are
  counted and skipped.
- The existing `.vdjfolder` and M3U import stays; the wizard runs the database first so the
  playlists refer to tracks that already carry their data.
- Verify: fixture tests, including a hot-cue fixture (the real file has none); then the real
  `E:\VirtualDJ\database.xml`, checking the 148.4 BPM track.

## Phase 3 - Serato `database V2`

- Same tag-length-value container as `.crate`, reusing that reader: `otrk` records with
  `pfil` (path), `ttyp`, `tsng`, `tart`, `talb`, `tgen`, `tlen`, `tbpm`, `tkey`, `tcom`.
- Paths are stored without a drive; the drive is the one the `_Serato_` folder is on.
- Serato hot cues live in the audio files' tags, which DJCraft already reads
  (`Serato Markers2`). After the import, a background job reads them for the imported tracks
  only.
- Verify: fixture tests written against the documented layout. No Serato library exists on
  this machine, so this phase ships marked "not tested against a real library".

## Phase 4 - Engine DJ

- `Engine Library/Database2/m.db` (Engine DJ 2 and later): `Track` (path relative to the
  library folder, title, artist, album, genre, bpmAnalyzed, key index, rating, length);
  `Playlist` with parent links and `PlaylistEntity` as a linked list for order;
  `PerformanceData.quickCues` and `beatData` blobs (4-byte length plus zlib).
- Adds `flate2` as a direct dependency (already in the lock file through another crate).
- Discovery: `Music\Engine Library` and `<drive>:\Engine Library`.
- Out: Engine Prime 1.x (`m.db` and `p.db` side by side).
- Verify: fixture database built in the test. Marked "not tested against a real library".

## Phase 5 - rekordbox device export

- `<drive>:\PIONEER\rekordbox\export.pdb` for tracks, artists, albums, genres, keys and the
  playlist tree; `PIONEER\USBANLZ\...\ANLZ0000.DAT` and `.EXT` for hot cues, memory cues and
  the beatgrid.
- Step 1 is a decision recorded in this file: use the `rekordcrate` crate (MPL-2.0, a file
  level copyleft dependency in an MIT/Apache project) or write a reader for the tables listed
  above from the public format description. Recommendation: own reader, tracks and playlists
  first, cues and grid second; no licence question and no large dependency.
- Out, on purpose: the encrypted `master.db` of rekordbox 6 and 7. Reading it means using a
  key extracted from the application. The supported route stays the XML export.
- Verify: fixture built in the test; a public sample export for a local check, not committed.
  Marked "not tested with a real USB stick" until one is tried.
- Decision (2026-12-23): own reader, `library_import/rekordbox_pdb.rs` and `rekordbox_anlz.rs`,
  written from the public format description of the Deep Symmetry crate-digger project; no
  `rekordcrate` dependency. Memory cues take the pads the hot cues leave free; loops become a
  cue at the loop start. Checked against the sample exports in the rekordcrate repository
  (2 demo tracks; a 3,886-track library with 94 playlists), which contain no cue points.

## Phase 6 - wiring, in the same commit as each source

- Setup wizard: each detected library gets a "Preview" line (dry-run counts) and "Import".
  Mixxx and Engine DJ move from "not importable" to importable.
- Crates & Gig Prep: one "Import library..." menu listing every source.
- `djcraft-cli crate-import --format mixxx | vdj-db | serato-db | engine | rekordbox-usb`
  with `--dry-run`; the same formats in the MCP tool `djcraft_crate_import`.
- Docs after each phase: `gaps.md` item 8, README feature matrix (Implemented / Partial),
  `docs/CRATES_AND_GIG_PREP.md`, `CHANGELOG.md`.

## Phase 7 - Mixxx controller scripts (largest, own block)

Today a Mixxx `.midi.xml` imports its plain bindings; jog wheels, shift layers and LEDs are
in the JavaScript file next to it and are ignored.

- Embed a JavaScript engine (`boa_engine`, pure Rust) behind a cargo feature.
- Implement the part of Mixxx's script interface that mappings use: `engine.getValue`,
  `setValue`, `getParameter`, `setParameter`, `makeConnection`, `beginTimer`, `stopTimer`,
  `scratchEnable`, `scratchTick`, `scratchDisable`, `softTakeover`; `midi.sendShortMsg`,
  `sendSysexMsg`; `init` and `shutdown`.
- Map Mixxx control names (`[Channel1] play`, `rate`, `hotcue_1_activate`, ...) to DJCraft
  commands: a table of the 60 to 80 controls real mappings use, unknown ones logged once.
- Mixxx's helper scripts (`common-controller-scripts.js`, `midi-components-0.0.js`) are GPL.
  They are loaded from the user's own Mixxx installation at run time and never bundled.
- Verify: unit tests with small scripts; then the Reloop Ready mapping that ships with the
  Mixxx installed here, on the Reloop Ready that is connected. That last check needs hands on
  the controller.

Done 2026-12-23 (`controller_script` module, guide in `CONTROLLER_MAPPINGS.md`). Differences
from the plan above:

- Mixxx 2.5.6 ships no Reloop Ready mapping, so the planned check was not possible. Instead
  `djcraft-cli controller-check` ran all 142 shipped MIDI mappings without hardware: all run
  to the end, 118 without any error, 24 report errors (listed in the guide).
- The engine runs on its own thread with a large stack. A test showed that a script calling
  itself without end overflows a 1 MB main-thread stack, which would end the application.
- Also implemented: the mapping's own settings (`engine.getSetting`), `connectControl`,
  `trigger`, `ColorMapper`, pitch bend and 14-bit bindings, and the XML LED outputs.
- Open: no physical controller was tried; the new row in the MIDI dock was compiled but not
  looked at; per-deck gain (`pregain`), manual loop points and effect units have no
  counterpart; the browse knob has no highlighted row in the library list.

## Order, size and commits

| # | Phase | New files | Real-data check here | Size |
|---|---|---|---|---|
| 0 | Shared layer | 3 | - | medium |
| 1 | Mixxx database | 1 | yes, 12,909 tracks | small |
| 2 | VirtualDJ database | 1 | yes, small | small |
| 3 | Serato database V2 | 1 | no | small |
| 4 | Engine DJ | 1 | no | medium |
| 5 | rekordbox device export | 2 | no | large |
| 7 | Mixxx controller scripts | 3 to 4 | yes, with the controller | very large |

One commit per phase on `master`, at most 10 files each, `xtask ci` green before each, a
session-log entry after each. Phases 0 to 4 fit one work block; 5 and 7 are a block each.

## Decisions built into this plan

1. Imported data never overwrites DJCraft's own analysis or the user's cues.
2. Eight cue slots are stored; decks show four until the pad UI is widened.
3. rekordbox's encrypted database stays out; XML export and device export are the routes.
4. Own rekordbox reader instead of an MPL dependency.
5. Controller scripts come last and behind a feature flag.
