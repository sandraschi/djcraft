#![forbid(unsafe_code)]
//! Reads the music libraries and audio playlists of a Plex Media Server.
//!
//! Plex knows the files, their tags, ratings and play counts, and the user's playlists. It has
//! no tempo, key or cues; those come from DJCraft's own analysis after the import. Tracks are
//! imported by the file path the server reports, so the files must be reachable from this
//! computer: directly when the server runs here, or through a path mapping when the music is
//! on a share.
//!
//! The access token is sent in a request header only. It is never put into an address, an
//! error message or a log line.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{ImportedLibrary, ImportedPlaylist, ImportedTrack};
use crate::DjError;

/// Address of a Plex server on this computer.
pub const PLEX_LOCAL_URL: &str = "http://127.0.0.1:32400";
/// Environment variable that carries the token for command line and MCP use.
pub const PLEX_TOKEN_ENV: &str = "PLEX_TOKEN";
const PAGE: usize = 500;

/// How DJCraft reaches a Plex server. Kept in `plex.json` next to the library database, apart
/// from the general settings, so that printing the settings never shows the token.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlexSettings {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub token: String,
    /// Start of the file paths as the server reports them, e.g. `/volume1/music`.
    #[serde(default)]
    pub path_from: String,
    /// What to put in its place on this computer, e.g. `Z:\Music`.
    #[serde(default)]
    pub path_to: String,
    /// Music libraries to import, by title or key. Empty means all of them.
    #[serde(default)]
    pub libraries: Vec<String>,
    /// Import tracks as server tracks (`plex:...`) that are fetched into a cache when loaded,
    /// for music whose files this computer cannot reach.
    #[serde(default)]
    pub from_server: bool,
    /// Size limit of that cache in GB; 0 means [`PLEX_CACHE_DEFAULT_GB`].
    #[serde(default)]
    pub cache_gb: u32,
}

impl std::fmt::Debug for PlexSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlexSettings")
            .field("url", &self.url)
            .field("token", &if self.token.is_empty() { "" } else { "(set)" })
            .field("path_from", &self.path_from)
            .field("path_to", &self.path_to)
            .field("libraries", &self.libraries)
            .field("from_server", &self.from_server)
            .field("cache_gb", &self.cache_gb)
            .finish()
    }
}

impl PlexSettings {
    pub fn file() -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("XDG_DATA_HOME"))
            .map(PathBuf::from)?;
        Some(base.join("djcraft").join("plex.json"))
    }

    /// The saved settings. A token in the `PLEX_TOKEN` environment variable wins over the
    /// saved one; without a saved address the local server is assumed.
    pub fn load() -> Self {
        let mut settings: Self = Self::file()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if let Ok(token) = std::env::var(PLEX_TOKEN_ENV) {
            if !token.trim().is_empty() {
                settings.token = token.trim().to_string();
            }
        }
        if settings.url.trim().is_empty() {
            settings.url = PLEX_LOCAL_URL.to_string();
        }
        settings
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        let path = Self::file().ok_or("No folder for application data")?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        // A token that came from the environment stays there.
        let mut stored = self.clone();
        if std::env::var(PLEX_TOKEN_ENV).is_ok_and(|token| token.trim() == stored.token.trim()) {
            stored.token.clear();
        }
        let text = serde_json::to_string_pretty(&stored).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn has_token(&self) -> bool {
        !self.token.trim().is_empty()
    }

    /// The server address without a trailing slash; an error unless it is http or https.
    fn base(&self) -> Result<String, DjError> {
        let url = self.url.trim().trim_end_matches('/');
        let lower = url.to_ascii_lowercase();
        if !(lower.starts_with("http://") || lower.starts_with("https://")) {
            return Err(DjError::Deck(format!(
                "Plex address '{url}' must start with http:// or https://"
            )));
        }
        if url.contains(['?', '#', ' ']) {
            return Err(DjError::Deck(
                "Plex address must be the server only, e.g. http://127.0.0.1:32400".to_string(),
            ));
        }
        Ok(url.to_string())
    }

    /// The path of a file on this computer for a path the server reported.
    pub fn local_path(&self, server_path: &str) -> String {
        let from = self.path_from.trim();
        if !from.is_empty() && !self.path_to.trim().is_empty() {
            if let Some(rest) = server_path.strip_prefix(from) {
                let to = self.path_to.trim().trim_end_matches(['/', '\\']);
                let rest = rest.trim_start_matches(['/', '\\']);
                let joined = format!("{to}/{rest}");
                // A Windows target gets Windows separators.
                return if to.contains('\\') || to.chars().nth(1) == Some(':') {
                    joined.replace('/', "\\")
                } else {
                    joined
                };
            }
        }
        server_path.to_string()
    }

    fn get(&self, path_and_query: &str) -> Result<Value, DjError> {
        let what = path_and_query.split('?').next().unwrap_or("");
        self.request(path_and_query, Duration::from_secs(60))?
            .into_json::<Value>()
            .map_err(|e| DjError::Deck(format!("Plex answered {what} with unreadable data: {e}")))
    }

    fn request(&self, path_and_query: &str, timeout: Duration) -> Result<ureq::Response, DjError> {
        let url = format!("{}{path_and_query}", self.base()?);
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(4))
            .timeout(timeout)
            .build();
        let mut request = agent.get(&url).set("Accept", "application/json");
        if self.has_token() {
            request = request.set("X-Plex-Token", self.token.trim());
        }
        // Errors name the server and the path, never the token.
        let what = path_and_query.split('?').next().unwrap_or("");
        match request.call() {
            Ok(response) => Ok(response),
            Err(ureq::Error::Status(401, _)) => Err(DjError::Deck(if self.has_token() {
                "Plex refused the token. Enter the current token of this server.".to_string()
            } else {
                format!(
                    "Plex needs a token. Enter it in Setup -> Music, or set the {PLEX_TOKEN_ENV} \
                     environment variable."
                )
            })),
            Err(ureq::Error::Status(code, _)) => Err(DjError::Deck(format!(
                "Plex answered {what} with HTTP {code}"
            ))),
            Err(ureq::Error::Transport(transport)) => Err(DjError::Deck(format!(
                "No Plex server reachable at {}: {}",
                self.base()?,
                transport.kind()
            ))),
        }
    }

    /// Every item of a paged list.
    fn get_all(&self, path_and_query: &str) -> Result<Vec<Value>, DjError> {
        let joiner = if path_and_query.contains('?') {
            '&'
        } else {
            '?'
        };
        let mut items = Vec::new();
        loop {
            let page = self.get(&format!(
                "{path_and_query}{joiner}X-Plex-Container-Start={}&X-Plex-Container-Size={PAGE}",
                items.len()
            ))?;
            let container = &page["MediaContainer"];
            let batch = container["Metadata"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let total = number(container, "totalSize").map(|n| n as usize);
            let got = batch.len();
            items.extend(batch);
            if got == 0 || got < PAGE || total.is_some_and(|total| items.len() >= total) {
                return Ok(items);
            }
        }
    }
}

/// A music library of the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlexSection {
    pub key: String,
    pub title: String,
}

fn text(value: &Value, key: &str) -> String {
    match &value[key] {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Plex sends numbers as numbers or as text, depending on the field and the version.
fn number(value: &Value, key: &str) -> Option<f64> {
    match &value[key] {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// The version of the server at `url`. Needs no token, so it tells whether a server is there.
pub fn plex_server_version(url: &str) -> Result<String, DjError> {
    let settings = PlexSettings {
        url: url.to_string(),
        ..PlexSettings::default()
    };
    let identity = settings.get("/identity")?;
    let version = text(&identity["MediaContainer"], "version");
    if version.is_empty() {
        return Err(DjError::Deck(format!("{url} is not a Plex server")));
    }
    Ok(version)
}

/// The music libraries of the server.
pub fn plex_music_sections(settings: &PlexSettings) -> Result<Vec<PlexSection>, DjError> {
    let sections = settings.get("/library/sections")?;
    Ok(sections["MediaContainer"]["Directory"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter(|section| text(section, "type") == "artist")
                .map(|section| PlexSection {
                    key: text(section, "key"),
                    title: text(section, "title"),
                })
                .filter(|section| !section.key.is_empty())
                .collect()
        })
        .unwrap_or_default())
}

/// The library path of a track: its file on this computer, or with `from_server` the
/// `plex:` address of its file on the server.
fn track_path(settings: &PlexSettings, item: &Value) -> Option<String> {
    item["Media"].as_array()?.iter().find_map(|media| {
        media["Part"].as_array()?.iter().find_map(|part| {
            if settings.from_server {
                let key = text(part, "key");
                parse_part_key(&key).map(|_| format!("{PLEX_TRACK_PREFIX}{key}"))
            } else {
                let file = text(part, "file");
                (!file.is_empty()).then(|| settings.local_path(&file))
            }
        })
    })
}

fn track(settings: &PlexSettings, item: &Value) -> Option<ImportedTrack> {
    let path = track_path(settings, item)?;
    let track_artist = text(item, "originalTitle");
    let genre = item["Genre"]
        .as_array()
        .and_then(|genres| genres.first())
        .map(|genre| text(genre, "tag"))
        .unwrap_or_default();
    Some(ImportedTrack {
        path,
        title: text(item, "title"),
        artist: if track_artist.is_empty() {
            text(item, "grandparentTitle")
        } else {
            track_artist
        },
        album: text(item, "parentTitle"),
        genre,
        year: number(item, "year")
            .or_else(|| number(item, "parentYear"))
            .unwrap_or(0.0) as i32,
        duration_sec: number(item, "duration").unwrap_or(0.0) / 1000.0,
        // Plex rates 0 to 10, half stars included.
        rating: (number(item, "userRating").unwrap_or(0.0) / 2.0)
            .round()
            .clamp(0.0, 5.0) as i32,
        play_count: number(item, "viewCount").unwrap_or(0.0).max(0.0) as i64,
        ..ImportedTrack::default()
    })
}

/// Reads all music libraries and audio playlists of the server.
pub fn read_plex_library(settings: &PlexSettings) -> Result<ImportedLibrary, DjError> {
    let mut library = ImportedLibrary {
        source: "Plex".to_string(),
        ..ImportedLibrary::default()
    };
    let all = plex_music_sections(settings)?;
    if all.is_empty() {
        library
            .warnings
            .push("This Plex server has no music library.".to_string());
    }
    let wanted: Vec<&str> = settings
        .libraries
        .iter()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .collect();
    for name in &wanted {
        if !all
            .iter()
            .any(|s| s.key == *name || s.title.eq_ignore_ascii_case(name))
        {
            return Err(DjError::Deck(format!(
                "Plex has no music library '{name}'. It has: {}",
                all.iter()
                    .map(|s| s.title.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
    }
    let sections: Vec<PlexSection> = all
        .into_iter()
        .filter(|s| {
            wanted.is_empty()
                || wanted
                    .iter()
                    .any(|name| s.key == *name || s.title.eq_ignore_ascii_case(name))
        })
        .collect();
    let mut without_file = 0usize;
    for section in &sections {
        let items = settings.get_all(&format!("/library/sections/{}/all?type=10", section.key))?;
        let mut in_section = Vec::new();
        for item in &items {
            match track(settings, item) {
                Some(track) => {
                    in_section.push(track.path.clone());
                    library.tracks.push(track);
                }
                None => without_file += 1,
            }
        }
        // With several music libraries each becomes a crate of its own.
        if sections.len() > 1 {
            library.playlists.push(ImportedPlaylist {
                path: format!("Libraries/{}", section.title.replace('/', "-")),
                tracks: in_section,
            });
        }
    }
    let imported: std::collections::HashSet<String> = library
        .tracks
        .iter()
        .map(|track| track.path.clone())
        .collect();
    let playlists = settings.get_all("/playlists?playlistType=audio")?;
    for playlist in &playlists {
        let key = text(playlist, "ratingKey");
        let title = text(playlist, "title");
        if key.is_empty() || title.is_empty() {
            continue;
        }
        let items = settings.get_all(&format!("/playlists/{key}/items"))?;
        // A playlist keeps only tracks of the imported libraries.
        let tracks: Vec<String> = items
            .iter()
            .filter_map(|item| track_path(settings, item))
            .filter(|path| imported.contains(path))
            .collect();
        if tracks.is_empty() {
            continue;
        }
        library.playlists.push(ImportedPlaylist {
            path: title.replace('/', "-"),
            tracks,
        });
    }
    if without_file > 0 {
        library.warnings.push(format!(
            "{without_file} track(s) have no file on the server and were skipped."
        ));
    }
    library.warnings.push(
        "Plex has no tempo, key or cues; analyse the imported tracks in DJCraft.".to_string(),
    );
    if settings.from_server {
        library.warnings.push(format!(
            "Tracks are fetched from the Plex server when they are loaded or analysed and kept \
             in a cache of up to {} GB.",
            settings.cache_limit_gb()
        ));
    } else if let Some(first) = library.tracks.first() {
        if !Path::new(&first.path).is_file() {
            library.warnings.push(format!(
                "The first file is not reachable from this computer: {}. If the music is on \
                 another machine, set a path mapping from the server's folder to the share.",
                first.path
            ));
        }
    }
    Ok(library)
}

/// Start of the library path of a track that lives on the server: `plex:/library/parts/...`.
pub const PLEX_TRACK_PREFIX: &str = "plex:";
/// Size limit of the cache of fetched tracks when the settings name none.
pub const PLEX_CACHE_DEFAULT_GB: u32 = 10;

/// True for the library path of a track that is fetched from a Plex server.
pub fn is_plex_track(path: &str) -> bool {
    path.starts_with(PLEX_TRACK_PREFIX)
}

impl PlexSettings {
    pub fn cache_limit_gb(&self) -> u32 {
        if self.cache_gb == 0 {
            PLEX_CACHE_DEFAULT_GB
        } else {
            self.cache_gb
        }
    }
}

/// Splits `/library/parts/<id>/<stamp>/<name>` into id, stamp and name. Anything else is
/// refused, so a library path can never make DJCraft ask the server for something other
/// than a media file.
fn parse_part_key(key: &str) -> Option<(&str, &str, &str)> {
    let mut parts = key.strip_prefix("/library/parts/")?.split('/');
    let (id, stamp, name) = (parts.next()?, parts.next()?, parts.next()?);
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let plain_name = !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    (parts.next().is_none() && digits(id) && digits(stamp) && plain_name)
        .then_some((id, stamp, name))
}

/// Where fetched tracks are kept: `plex-cache` next to the library database.
pub fn plex_cache_dir() -> Option<PathBuf> {
    PlexSettings::file().and_then(|file| Some(file.parent()?.join("plex-cache")))
}

/// Deletes the oldest files of the cache until it is under `limit_bytes`. `keep` stays.
fn prune_cache(cache_dir: &Path, limit_bytes: u64, keep: &Path) {
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            let path = entry.path();
            let partial = path.extension().is_some_and(|ext| ext == "part");
            (meta.is_file() && !partial).then_some((meta.modified().ok()?, meta.len(), path))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    files.sort();
    for (_, size, path) in files {
        if total <= limit_bytes {
            break;
        }
        if path != keep && std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

/// The file of a server track in `cache_dir`, fetched from the server when it is not there.
pub fn fetch_plex_track(
    settings: &PlexSettings,
    track_path: &str,
    cache_dir: &Path,
) -> Result<PathBuf, DjError> {
    let key = track_path.strip_prefix(PLEX_TRACK_PREFIX).unwrap_or("");
    let (id, stamp, name) = parse_part_key(key)
        .ok_or_else(|| DjError::Deck(format!("'{track_path}' is not a Plex track")))?;
    let extension = name.rsplit_once('.').map_or("bin", |(_, ext)| ext);
    let target = cache_dir.join(format!("{id}-{stamp}.{extension}"));
    if target.is_file() {
        return Ok(target);
    }
    let failed = |what: &str, e: std::io::Error| {
        DjError::Deck(format!("Fetching the track from Plex failed ({what}): {e}"))
    };
    std::fs::create_dir_all(cache_dir).map_err(|e| failed("cache folder", e))?;
    let response = settings.request(key, Duration::from_secs(900))?;
    // Each fetch writes its own partial file, so two decks asking for one track cannot mix.
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let partial = cache_dir.join(format!("{id}-{stamp}.{unique}.part"));
    let written = std::fs::File::create(&partial)
        .and_then(|mut file| std::io::copy(&mut response.into_reader(), &mut file));
    match written {
        Ok(0) => {
            let _ = std::fs::remove_file(&partial);
            return Err(DjError::Deck(
                "Plex sent an empty file for this track.".to_string(),
            ));
        }
        Ok(_) => {}
        Err(e) => {
            let _ = std::fs::remove_file(&partial);
            return Err(failed("download", e));
        }
    }
    if let Err(e) = std::fs::rename(&partial, &target) {
        let _ = std::fs::remove_file(&partial);
        if !target.is_file() {
            return Err(failed("cache file", e));
        }
    }
    let limit = u64::from(settings.cache_limit_gb()) * 1024 * 1024 * 1024;
    prune_cache(cache_dir, limit, &target);
    Ok(target)
}

/// The file to decode for a library path: the path itself, or for a server track its copy in
/// the cache (fetched first when needed, which can take a while; call off the UI thread).
pub fn local_audio_path(track_path: &str) -> Result<PathBuf, DjError> {
    if !is_plex_track(track_path) {
        return Ok(PathBuf::from(track_path));
    }
    let cache_dir = plex_cache_dir()
        .ok_or_else(|| DjError::Deck("No folder for application data".to_string()))?;
    fetch_plex_track(&PlexSettings::load(), track_path, &cache_dir)
}

#[cfg(test)]
#[path = "plex_tests.rs"]
mod tests;
