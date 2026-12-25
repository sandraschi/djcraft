#![forbid(unsafe_code)]
//! Session snapshot for crash recovery.
//!
//! While the app runs, which track is on which deck and where it is playing is written to
//! `session.json` every few seconds. A normal exit marks the file clean. When the next start
//! finds it unclean (crash, power cut, killed process), the decks are loaded again and parked,
//! paused, at their last positions.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use djcraft_audio::DeckId;
use serde::{Deserialize, Serialize};

use super::track_load::AfterLoad;
use super::DjCraftApp;

const AUTOSAVE_EVERY: Duration = Duration::from_secs(5);
const DECKS: [DeckId; 4] = [DeckId::DeckA, DeckId::DeckB, DeckId::DeckC, DeckId::DeckD];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct DeckSnapshot {
    pub deck: DeckId,
    pub path: String,
    pub position_seconds: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct SessionSnapshot {
    /// False while the app is running; true once it has shut down normally.
    pub clean_exit: bool,
    pub decks: Vec<DeckSnapshot>,
}

impl SessionSnapshot {
    /// Decks to bring back: only after an unclean exit, and only real files.
    pub(crate) fn decks_to_restore(&self) -> Vec<DeckSnapshot> {
        if self.clean_exit {
            return Vec::new();
        }
        self.decks
            .iter()
            .filter(|d| !d.path.starts_with("demo://") && d.position_seconds.is_finite())
            .cloned()
            .collect()
    }
}

fn session_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)?;
    Some(base.join("djcraft").join("session.json"))
}

fn read_snapshot() -> Option<SessionSnapshot> {
    let raw = std::fs::read_to_string(session_path()?).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Write through a temp file and rename, so a crash mid-write never leaves half a snapshot.
fn write_snapshot(snapshot: &SessionSnapshot) {
    let Some(path) = session_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(raw) = serde_json::to_string(snapshot) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, raw).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

impl DjCraftApp {
    fn session_snapshot(&self, clean_exit: bool) -> SessionSnapshot {
        let decks = DECKS
            .iter()
            .filter_map(|&deck| {
                let st = self.orch.deck(deck);
                st.loaded_track.as_ref()?;
                Some(DeckSnapshot {
                    deck,
                    path: st.audio_path.clone()?,
                    position_seconds: st.position_seconds,
                })
            })
            .collect();
        SessionSnapshot { clean_exit, decks }
    }

    /// Call once at startup, before the first frame: reloads the decks of a session that did
    /// not shut down normally, then marks the new session as running.
    /// Gives true when decks are being reloaded.
    pub(crate) fn restore_crashed_session(&mut self) -> bool {
        let decks = read_snapshot()
            .map(|s| s.decks_to_restore())
            .unwrap_or_default();
        let mut restored = 0;
        for snap in decks {
            let path = PathBuf::from(&snap.path);
            if !path.is_file() && !djcraft_core::is_plex_track(&path.to_string_lossy()) {
                continue;
            }
            self.load_audio_file_in_background(
                snap.deck,
                path,
                AfterLoad::SeekTo {
                    seconds: snap.position_seconds,
                },
            );
            restored += 1;
        }
        if restored > 0 {
            // After a crash the decks matter, not the start page.
            if self.workspace_mode == crate::WorkspaceMode::Home {
                self.workspace_mode = crate::WorkspaceMode::LiveConsole;
                self.prev_workspace_mode = crate::WorkspaceMode::LiveConsole;
            }
            self.status_msg = format!(
                "DJCraft closed unexpectedly last time: reloading {restored} deck(s), paused at their last positions"
            );
        }
        if restored == 0 {
            // Otherwise the file already says "unclean" with these decks, which is what a
            // second crash during the reload needs.
            write_snapshot(&SessionSnapshot::default());
        }
        self.session_saved_at = Instant::now();
        restored > 0
    }

    /// Call once per UI frame. Does not save while decks are still being restored, so a second
    /// crash during the reload does not lose the positions.
    pub(crate) fn tick_session_autosave(&mut self) {
        // A screenshot run must not overwrite the snapshot of a real session.
        if self.screenshot_out.is_some() || self.frame_times.is_some() {
            return;
        }
        if self.session_saved_at.elapsed() < AUTOSAVE_EVERY || !self.pending_loads.is_empty() {
            return;
        }
        self.session_saved_at = Instant::now();
        let snapshot = self.session_snapshot(false);
        if snapshot != self.session_last_saved {
            write_snapshot(&snapshot);
            self.session_last_saved = snapshot;
        }
    }

    /// Call on normal shutdown.
    pub(crate) fn mark_session_clean(&self) {
        if self.screenshot_out.is_some() || self.frame_times.is_some() {
            return;
        }
        write_snapshot(&self.session_snapshot(true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(clean_exit: bool) -> SessionSnapshot {
        SessionSnapshot {
            clean_exit,
            decks: vec![
                DeckSnapshot {
                    deck: DeckId::DeckA,
                    path: "C:/music/a.flac".to_string(),
                    position_seconds: 92.5,
                },
                DeckSnapshot {
                    deck: DeckId::DeckB,
                    path: "demo://warmup".to_string(),
                    position_seconds: 3.0,
                },
            ],
        }
    }

    #[test]
    fn clean_exit_restores_nothing() {
        assert!(snap(true).decks_to_restore().is_empty());
    }

    #[test]
    fn unclean_exit_restores_real_files_only() {
        let decks = snap(false).decks_to_restore();
        assert_eq!(decks.len(), 1);
        assert_eq!(decks[0].deck, DeckId::DeckA);
        assert_eq!(decks[0].position_seconds, 92.5);
    }

    #[test]
    fn snapshot_survives_a_json_round_trip() {
        let original = snap(false);
        let raw = serde_json::to_string(&original).unwrap();
        let back: SessionSnapshot = serde_json::from_str(&raw).unwrap();
        assert_eq!(back, original);
    }

    #[test]
    fn unreadable_snapshot_is_ignored() {
        assert!(serde_json::from_str::<SessionSnapshot>("{ not json").is_err());
        assert!(serde_json::from_str::<SessionSnapshot>("{}").is_err());
    }
}
