#![forbid(unsafe_code)]
//! Where DJCraft can get music from, and where it cannot yet: local folders, other DJ
//! software, self-hosted servers and the commercial streaming services. One list, shown in
//! the application (`File -> Music Sources...`) and printed by `djcraft-cli music-sources`,
//! so a source that is not built says so in one place. Background and sources for the notes
//! on commercial services: `docs/STREAMING_SERVICES.md`.

use std::path::Path;

use serde::Serialize;

/// Date of the survey behind the notes on commercial services.
pub const MUSIC_SOURCES_SURVEYED: &str = "2026-12-24";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceStatus {
    Implemented,
    /// Open interface, nothing stands in the way, not built yet.
    Planned,
    /// Needs a written agreement with the service before any code can be shipped.
    NeedsAgreement,
}

impl SourceStatus {
    pub fn label(self) -> &'static str {
        match self {
            SourceStatus::Implemented => "Works",
            SourceStatus::Planned => "Planned",
            SourceStatus::NeedsAgreement => "Needs a partner agreement",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Local,
    SelfHosted,
    Commercial,
}

impl SourceKind {
    pub fn label(self) -> &'static str {
        match self {
            SourceKind::Local => "On this computer",
            SourceKind::SelfHosted => "Your own servers",
            SourceKind::Commercial => "Commercial streaming services",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MusicSource {
    pub name: &'static str,
    pub kind: SourceKind,
    pub status: SourceStatus,
    pub note: &'static str,
}

const SOURCES: [MusicSource; 10] = [
    MusicSource {
        name: "Music folders",
        kind: SourceKind::Local,
        status: SourceStatus::Implemented,
        note: "Setup -> Music. Each folder becomes a crate and is checked for new files at start.",
    },
    MusicSource {
        name: "Libraries of other DJ software",
        kind: SourceKind::Local,
        status: SourceStatus::Implemented,
        note: "Setup -> Music, or djcraft-cli library-import.",
    },
    MusicSource {
        name: "Plex Media Server",
        kind: SourceKind::SelfHosted,
        status: SourceStatus::Implemented,
        note: "Setup -> Music -> Plex. By file path, or fetched from the server into a cache.",
    },
    MusicSource {
        name: "OpenSubsonic servers (Navidrome and others)",
        kind: SourceKind::SelfHosted,
        status: SourceStatus::Planned,
        note: "Open interface, your own music. Not built yet.",
    },
    MusicSource {
        name: "Jellyfin",
        kind: SourceKind::SelfHosted,
        status: SourceStatus::Planned,
        note: "Open interface, your own music. Not built yet.",
    },
    MusicSource {
        name: "Beatport / Beatsource",
        kind: SourceKind::Commercial,
        status: SourceStatus::NeedsAgreement,
        note: "Streaming is open to approved partner applications only; no self-service \
               sign-up was found.",
    },
    MusicSource {
        name: "TIDAL",
        kind: SourceKind::Commercial,
        status: SourceStatus::NeedsAgreement,
        note: "Other applications may play previews through TIDAL's own player only; full \
               tracks need a partnership.",
    },
    MusicSource {
        name: "SoundCloud",
        kind: SourceKind::Commercial,
        status: SourceStatus::NeedsAgreement,
        note: "Playing the catalog in DJ software is a partner arrangement.",
    },
    MusicSource {
        name: "Spotify",
        kind: SourceKind::Commercial,
        status: SourceStatus::NeedsAgreement,
        note: "The developer policy lists DJ and mix use as not allowed; it exists only \
               inside partner applications.",
    },
    MusicSource {
        name: "Apple Music",
        kind: SourceKind::Commercial,
        status: SourceStatus::NeedsAgreement,
        note: "Found only inside partner applications; the developer terms were not checked.",
    },
];

/// Every music source DJCraft knows of, working or not.
pub fn music_sources() -> &'static [MusicSource] {
    &SOURCES
}

/// Number of files and bytes in the cache of tracks fetched from a server.
pub fn cache_usage(cache_dir: &Path) -> (usize, u64) {
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return (0, 0);
    };
    entries
        .flatten()
        .filter_map(|entry| entry.metadata().ok())
        .filter(|meta| meta.is_file())
        .fold((0, 0), |(files, bytes), meta| {
            (files + 1, bytes + meta.len())
        })
}

/// Deletes the fetched tracks. They are fetched again when loaded. Returns how many went.
pub fn clear_cache(cache_dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| entry.metadata().is_ok_and(|meta| meta.is_file()))
        .filter(|entry| std::fs::remove_file(entry.path()).is_ok())
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_listed_and_nothing_commercial_claims_to_work() {
        let sources = music_sources();
        for kind in [
            SourceKind::Local,
            SourceKind::SelfHosted,
            SourceKind::Commercial,
        ] {
            assert!(sources.iter().any(|s| s.kind == kind), "{kind:?}");
        }
        for source in sources {
            assert!(
                !source.note.is_empty() && source.note.is_ascii(),
                "{}",
                source.name
            );
            if source.kind == SourceKind::Commercial {
                assert_eq!(
                    source.status,
                    SourceStatus::NeedsAgreement,
                    "{}",
                    source.name
                );
            }
        }
    }

    #[test]
    fn the_cache_is_counted_and_cleared() {
        let dir = std::env::temp_dir().join(format!("djcraft-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(cache_usage(&dir), (0, 0));
        assert_eq!(clear_cache(&dir), 0);
        std::fs::create_dir_all(dir.join("sub")).expect("dir");
        std::fs::write(dir.join("1-1.mp3"), [0u8; 10]).expect("write");
        std::fs::write(dir.join("2-1.flac"), [0u8; 5]).expect("write");
        assert_eq!(cache_usage(&dir), (2, 15));
        assert_eq!(clear_cache(&dir), 2);
        assert_eq!(cache_usage(&dir), (0, 0));
        assert!(dir.join("sub").is_dir(), "folders are left alone");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
