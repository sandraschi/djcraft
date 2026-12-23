#![forbid(unsafe_code)]
//! Track loading off the UI thread.
//!
//! Decoding and analysing a track takes seconds. Done on the UI thread it freezes the window
//! mid-set, which a DJ cannot tell from a crash. A worker thread prepares the track; the UI
//! thread applies it in [`DjCraftApp::poll_pending_loads`]. Loading a deck again replaces the
//! load that deck was still waiting for.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use djcraft_audio::analysis::TrackAnalysis;
use djcraft_audio::dsp::{decode_audio_file, detect_beatgrid, DecodedAudio, WaveformSummary};
use djcraft_audio::{analyze_track_full, DeckId, TrackMeta};
use djcraft_core::{Command, CrateTrack};

use super::deck_index;
use super::video::find_companion_video;
use super::DjCraftApp;

/// What to do on the UI thread once a load has been applied to its deck.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum AfterLoad {
    Nothing,
    /// Auto-DJ: start the deck and fade the crossfader towards it.
    AutoDjMixIn {
        target_xf: f64,
    },
    /// Session restore: park the deck, paused, where it was.
    SeekTo {
        seconds: f64,
    },
}

enum LoadSource {
    /// A plain file: gets the full analysis (beatgrid, key, phrases).
    File,
    /// A library track: keeps its stored title, artist, key and (when analysed) beatgrid.
    Crate(Box<CrateTrack>),
}

/// Everything expensive about a track, computed on the worker thread.
struct PreparedTrack {
    decoded: Arc<DecodedAudio>,
    waveform: WaveformSummary,
    bpm: f64,
    first_beat_sec: f64,
    analysis: Option<TrackAnalysis>,
}

pub(crate) struct PendingLoad {
    deck: DeckId,
    path: PathBuf,
    source: LoadSource,
    after: AfterLoad,
    rx: Receiver<Result<PreparedTrack, String>>,
}

fn prepare_file(path: &Path) -> Result<PreparedTrack, String> {
    // A server track is fetched into the cache first; this runs on the load thread.
    let local =
        djcraft_core::local_audio_path(&path.to_string_lossy()).map_err(|e| e.to_string())?;
    let decoded = decode_audio_file(&local).map_err(|err| format!("Audio decode failed: {err}"))?;
    let analysis = analyze_track_full(&decoded);
    Ok(PreparedTrack {
        waveform: WaveformSummary::from_decoded(&decoded),
        bpm: analysis.beatgrid.bpm,
        first_beat_sec: analysis.beatgrid.first_beat_sec,
        analysis: Some(analysis),
        decoded: Arc::new(decoded),
    })
}

fn prepare_crate_track(track: &CrateTrack) -> Result<PreparedTrack, String> {
    let local = djcraft_core::local_audio_path(&track.path).map_err(|e| e.to_string())?;
    let decoded =
        decode_audio_file(&local).map_err(|err| format!("Cannot decode {}: {err}", track.path))?;
    let (bpm, first_beat_sec) = if track.bpm > 0.0 {
        (track.bpm, track.beatgrid_offset_sec)
    } else {
        let grid = detect_beatgrid(&decoded);
        (grid.bpm, grid.first_beat_sec)
    };
    Ok(PreparedTrack {
        waveform: WaveformSummary::from_decoded(&decoded),
        bpm,
        first_beat_sec,
        analysis: None,
        decoded: Arc::new(decoded),
    })
}

impl DjCraftApp {
    /// True while `deck` is waiting for a background load.
    pub(crate) fn load_pending(&self, deck: DeckId) -> bool {
        self.pending_loads.iter().any(|p| p.deck == deck)
    }

    /// Load a file and wait for it. Only for callers that must answer with the result (IPC);
    /// everything interactive goes through the background loaders below.
    pub(crate) fn load_audio_file_to_deck(
        &mut self,
        deck: DeckId,
        path: &Path,
    ) -> Result<String, String> {
        self.pending_loads.retain(|p| p.deck != deck);
        let prepared = prepare_file(path)?;
        Ok(self
            .apply_prepared(deck, path, LoadSource::File, prepared)
            .unwrap_or_default())
    }

    pub(crate) fn load_audio_file_dialog(&mut self, deck: DeckId) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Audio Files", &["mp3", "wav", "flac", "ogg", "m4a", "aac"])
            .pick_file()
        else {
            return;
        };
        self.load_audio_file_in_background(deck, path, AfterLoad::Nothing);
    }

    pub(crate) fn load_audio_file_in_background(
        &mut self,
        deck: DeckId,
        path: PathBuf,
        after: AfterLoad,
    ) {
        self.start_load(deck, path, LoadSource::File, after);
    }

    pub(crate) fn load_crate_track_to_deck(&mut self, deck: DeckId, track: &CrateTrack) {
        self.load_crate_track_then(deck, track, AfterLoad::Nothing);
    }

    pub(crate) fn load_crate_track_then(
        &mut self,
        deck: DeckId,
        track: &CrateTrack,
        after: AfterLoad,
    ) {
        let idx = deck_index(deck);
        if let Some(ref store) = self.crate_store {
            let _ = store.log_set_play(
                &self.set_session_id,
                deck.label(),
                &track.path,
                &track.title,
                &track.artist,
                track.bpm,
                &track.musical_key,
                self.set_started_at.elapsed().as_secs_f64(),
            );
        }
        if track.path.starts_with("demo://") {
            self.pending_loads.retain(|p| p.deck != deck);
            self.deck_waveforms[idx] = None;
            self.audio_out.set_deck_audio(idx, None);
            let meta = TrackMeta {
                title: track.title.clone(),
                artist: track.artist.clone(),
                bpm: if track.bpm > 0.0 { track.bpm } else { 126.0 },
                musical_key: crate_key(track),
                duration_seconds: if track.duration_seconds > 0.0 {
                    track.duration_seconds
                } else {
                    360.0
                },
            };
            self.dispatch_and_report(Command::LoadTrack { deck, track: meta });
            self.orch.deck_mut(deck).audio_path = Some(track.path.clone());
            self.restore_hot_cues_for_deck(deck, &track.path);
            self.run_after_load(deck, after);
            return;
        }
        self.start_load(
            deck,
            PathBuf::from(&track.path),
            LoadSource::Crate(Box::new(track.clone())),
            after,
        );
    }

    fn start_load(&mut self, deck: DeckId, path: PathBuf, source: LoadSource, after: AfterLoad) {
        self.pending_loads.retain(|p| p.deck != deck);
        let (tx, rx) = mpsc::channel();
        let job_path = path.clone();
        let job_track = match &source {
            LoadSource::Crate(track) => Some(track.clone()),
            LoadSource::File => None,
        };
        let spawned = std::thread::Builder::new()
            .name("djcraft-track-load".to_string())
            .spawn(move || {
                let result = match job_track {
                    Some(track) => prepare_crate_track(&track),
                    None => prepare_file(&job_path),
                };
                // The receiver is gone when the deck was loaded again in the meantime.
                let _ = tx.send(result);
            });
        match spawned {
            Ok(_) => {
                let name = match &source {
                    LoadSource::Crate(track) => track.title.clone(),
                    LoadSource::File => file_title(&path),
                };
                self.status_msg = format!("Loading '{name}' to {}...", deck.label());
                self.pending_loads.push(PendingLoad {
                    deck,
                    path,
                    source,
                    after,
                    rx,
                });
            }
            Err(err) => self.status_msg = format!("Cannot start track load: {err}"),
        }
    }

    /// Apply finished background loads. Call once per UI frame.
    pub(crate) fn poll_pending_loads(&mut self, ctx: &egui::Context) {
        if self.pending_loads.is_empty() {
            return;
        }
        let mut waiting = Vec::new();
        for pending in std::mem::take(&mut self.pending_loads) {
            match pending.rx.try_recv() {
                Ok(Ok(prepared)) => {
                    let PendingLoad {
                        deck,
                        path,
                        source,
                        after,
                        ..
                    } = pending;
                    if let Some(msg) = self.apply_prepared(deck, &path, source, prepared) {
                        self.status_msg = msg;
                    }
                    self.run_after_load(deck, after);
                }
                Ok(Err(err)) => self.status_msg = err,
                Err(TryRecvError::Empty) => waiting.push(pending),
                Err(TryRecvError::Disconnected) => {
                    self.status_msg = format!(
                        "Loading {} failed unexpectedly (see the crash log)",
                        pending.path.display()
                    );
                }
            }
        }
        // Keep loads that were started while applying the finished ones.
        waiting.append(&mut self.pending_loads);
        self.pending_loads = waiting;
        if !self.pending_loads.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }

    fn run_after_load(&mut self, deck: DeckId, after: AfterLoad) {
        match after {
            AfterLoad::Nothing => {}
            AfterLoad::AutoDjMixIn { target_xf } => {
                self.orch.deck_mut(deck).is_playing = true;
                self.auto_dj_target_xf = target_xf;
                self.auto_dj_fading = true;
            }
            AfterLoad::SeekTo { seconds } => {
                let st = self.orch.deck_mut(deck);
                let duration = st
                    .loaded_track
                    .as_ref()
                    .map(|t| t.duration_seconds)
                    .unwrap_or(0.0);
                st.is_playing = false;
                st.position_seconds = seconds.clamp(0.0, duration.max(0.0));
                st.seek_gen = st.seek_gen.wrapping_add(1);
            }
        }
    }

    /// Put a prepared track on its deck. Returns a status line for plain files.
    fn apply_prepared(
        &mut self,
        deck: DeckId,
        path: &Path,
        source: LoadSource,
        prepared: PreparedTrack,
    ) -> Option<String> {
        let idx = deck_index(deck);
        let duration_seconds = prepared.decoded.duration_seconds;
        self.deck_waveforms[idx] = Some(prepared.waveform);
        self.deck_decoded[idx] = Some(Arc::clone(&prepared.decoded));
        self.audio_out.set_deck_audio(idx, Some(prepared.decoded));
        let stems_tag = self.attach_stems_for_load(idx, path);
        let path_str = path.to_string_lossy().to_string();

        let (meta, status) = match source {
            LoadSource::File => {
                let title = file_title(path);
                let (key, phrases) = match prepared.analysis {
                    Some(analysis) => (analysis.key.camelot, analysis.phrases),
                    None => ("8A".to_string(), Vec::new()),
                };
                let status = format!(
                    "Loaded '{}' to {} ({:.1} BPM, {}, {} phrases){}",
                    title,
                    deck.label(),
                    prepared.bpm,
                    key,
                    phrases.len(),
                    stems_tag
                );
                self.deck_phrases[idx] = phrases;
                let meta = TrackMeta {
                    title,
                    artist: "Local Audio".to_string(),
                    bpm: prepared.bpm,
                    musical_key: key,
                    duration_seconds,
                };
                (meta, Some(status))
            }
            LoadSource::Crate(track) => {
                let meta = TrackMeta {
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                    bpm: prepared.bpm,
                    musical_key: crate_key(&track),
                    duration_seconds,
                };
                (meta, None)
            }
        };

        self.dispatch_and_report(Command::LoadTrack { deck, track: meta });
        let st = self.orch.deck_mut(deck);
        st.beatgrid_offset_sec = prepared.first_beat_sec;
        st.audio_path = Some(path_str.clone());
        self.restore_hot_cues_for_deck(deck, &path_str);
        if let Some(video) = find_companion_video(path) {
            let _ = match deck {
                DeckId::DeckA => self.video_deck_a.load_file(&video),
                DeckId::DeckB => self.video_deck_b.load_file(&video),
                _ => Ok(()),
            };
        }
        status
    }
}

fn file_title(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Audio Track")
        .to_string()
}

fn crate_key(track: &CrateTrack) -> String {
    if track.musical_key.is_empty() {
        "8A".to_string()
    } else {
        track.musical_key.clone()
    }
}
