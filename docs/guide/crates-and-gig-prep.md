# Crates, harmonic prep and library import

Use **CRATES & GIG PREP** (`View -> Workspace -> CRATES & GIG PREP`) to organize tracks ahead of a set, or **BOOTH + CRATE** to browse crates alongside live decks.

![DJCraft 2-pane Crates and Gig Prep workspace](../images/djcraft-crates.png)

## Your SQLite library (`crates.db`)

DJCraft stores crates, track metadata, gig ordering and hot cues in a local SQLite database at `%LOCALAPPDATA%\djcraft\crates.db`.

- **Nested crates & Gig Order (`#`)**: build crates and subcrates, then drag rows by the `[::]` handle to lock in a persistent set order.
- **Drag-and-drop & folder scanning**: drag folders or audio files onto the window, or scan a directory into a crate.
- **Back up before a gig**: copy `%LOCALAPPDATA%\djcraft\crates.db` when moving to a backup laptop.

## Parallel BPM and Camelot Key analysis

Run crate analysis before your gig so every track has accurate BPM and Camelot key tags ready:

- **24-thread parallel analyzer**: analyzes whole crates quickly in the background.
- **Harmonic filtering**: filter your active crate by Camelot key to see tracks that mix cleanly with the currently playing deck (same key, +/-1 hour, or relative major/minor).
- **Smart Crates & Duplicate Detector**: build rule-based smart crates and flag duplicate audio files across your library.

## Autosaved hot cues, Auto-DJ and Live Setlist History

- **Per-file hot cues (slots 1-4)**: whenever you set a hot cue on a deck, DJCraft saves it per file path in `crates.db` (`track_cues`) and restores it automatically the next time that track loads on any deck.
- **Auto-DJ Automix**: enable **Commands -> Enable/Disable Auto-DJ Automix** to automatically load the next track from the active crate onto the idle deck and crossfade smoothly near the outro. Set fade duration in **Settings -> Auto-DJ & Recording**.
- **Live Setlist History**: tracks played during a session are logged automatically and can be exported as `.txt`, `.cue` or `.csv`.

## Importing libraries from other DJ apps

DJCraft can import and export crates and libraries without locking you into one ecosystem:

- **Serato**: `.crate` files and ID3 metadata (import/export; `database V2` is partial, fixture-tested).
- **VirtualDJ**: `.vdjfolder` and library database (with tempo, key and cues).
- **AlphaTheta Rekordbox**: Rekordbox XML import/export and device exports.
- **Traktor Pro 4**: NML import/export.
- **Mixxx**: whole-library database import with tempo, key and cues.
- **Playlists**: standard `.m3u8` import/export.

## Plex Media Server and Music Sources

Open **File -> Music Sources...** (or `Setup -> Music -> Plex`) to inspect every configured music source:

- Connect a Plex server, choose which music libraries to include, and import tracks, tags, ratings, play counts and audio playlists as crates under `Imported/Plex`.
- If the audio files live on another machine, configure path mapping or enable **Play from the server** (`plex-import --from-server`), which caches streamed tracks locally (default 10 GB, oldest-first eviction). Manage or clear the cache from **File -> Music Sources...**.
- Commercial streaming services (Beatport, TIDAL, SoundCloud, Spotify, Apple Music) require written partner agreements and are not available in DJCraft.
