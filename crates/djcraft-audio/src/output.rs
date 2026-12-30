#![forbid(unsafe_code)]
//! Real-time Windows WASAPI / cross-platform dual-bus audio output via `cpal`.
//!
//! Runs lock-light audio callbacks for:
//! 1. **Master Bus**: 4-deck equal-power crossfader, per-deck volume faders, 3-band kill EQ,
//!    4-stem WAV mixing, Master Loudness + Mute, optional Split Mono Cue, and non-blocking
//!    lossless WAV/FLAC recording tap.
//! 2. **Headphone PFL Cue Bus**: optional second WASAPI output device fed from a bounded ring
//!    buffer with Pre-Fader Listen (PFL) + Cue/PGM blend + Cue Volume.
//!
//! ## Who touches the mix state
//!
//! While a stream runs, the audio callback is the only regular user of the mix lock, so it gets
//! it uncontended. Everything the UI does per frame goes through the `MixCmd` queue (deck and
//! mixer sync, track and stem swaps, FX, headphone mix, crossfader settings, sampler and
//! sequencer). What the audio side replaces comes back on the `Trash` queue and is freed on the
//! UI thread. What the UI displays is read from atomics and the `MixReadback` snapshot.
//!
//! A few one-off user actions still take the lock for a few microseconds: starting and stopping
//! a recording, changing the headphone device, the SynthCraft aux send/return and reading the
//! sampler slot names. The callback's bounded spin (`lock_mix`) covers those.

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream};

use crate::dsp::{sample_varispeed, DecodedAudio, ThreeBandEq, WsolaDeckState};
use crate::fx::{BipolarFilter, FxStemScope, FxTarget, FxUnitDsp, FxUnitParams};
use crate::recorder::{ActiveRecording, RecordingFormat, RecordingStopReport, RecordingTap};
use crate::sampler::{SamplePlayMode, SamplerEngine, SAMPLER_BANKS, SAMPLER_SLOTS};
use crate::stem_track::{StemTrack, STEM_CHUNK_FRAMES, STEM_SAMPLE_RATE};
use crate::studio::{DrumGenre, StepSequencer, STEP_COUNT, STEP_LANES};
use crate::{AudioEngine, DeckId, DeckState};

const CUE_RING_CAPACITY: usize = 8192;
/// How often a lost output stream is reopened.
const RECOVER_RETRY: Duration = Duration::from_secs(2);
/// Spins the audio callback waits for the mix lock before it gives a buffer up as a dropout.
const MIX_LOCK_SPINS: u32 = 4000;
/// Stem fade per output sample (about 23 ms at 44.1 kHz), as in ClubCraft's deck.
const STEM_RAMP: f32 = 1.0 / 1024.0;
/// Stems fade out this many stem frames before a region that is not separated yet.
const STEM_LOOKAHEAD: usize = 2048;

/// Everything the UI changes on the live mix. The audio thread drains the queue; the UI does
/// not take the mix lock while a stream is running, so the callback never waits for it.
enum MixCmd {
    /// Per-frame deck and mixer state. `out_sample_rate` is the device rate, the fallback for
    /// decks without decoded audio.
    Sync {
        decks: Box<[DeckState; 4]>,
        crossfader: f64,
        master_volume: f64,
        muted: bool,
        out_sample_rate: u32,
    },
    /// Swap a deck's audio. The time-stretcher is built on the UI thread and shipped along.
    SetDeckAudio {
        deck_idx: usize,
        audio: Option<Arc<DecodedAudio>>,
        wsola: Option<Box<WsolaDeckState>>,
    },
    SetDeckStems {
        deck_idx: usize,
        stems: Option<Arc<StemTrack>>,
    },
    SetHeadphoneMix {
        cue_volume: f64,
        cue_mix: f64,
        split_cue: bool,
    },
    SetFxUnits(Box<[FxUnitParams; 2]>),
    SetCrossfaderCurve {
        curve: crate::CrossfaderCurve,
        reverse: bool,
    },
    SetStemCrossfaderMode(crate::StemCrossfaderMode),
    Trigger {
        bank: usize,
        slot: usize,
    },
    Stop {
        bank: usize,
        slot: usize,
    },
    StopAll,
    SetAudio {
        bank: usize,
        slot: usize,
        name: String,
        audio: Arc<DecodedAudio>,
    },
    SetConfig {
        bank: usize,
        slot: usize,
        mode: SamplePlayMode,
        volume: f32,
    },
    SetMasterVolume(f32),
    SeqSetEnabled(bool),
    SeqSetStep {
        lane: usize,
        step: usize,
        active: bool,
    },
    SeqSetGenre(DrumGenre),
    SeqClear,
    SeqSetVolume(f32),
}

/// Values the audio thread has replaced. They go back to the UI thread to be freed there:
/// dropping a decoded track inside the callback would stall it.
#[allow(dead_code)] // the payloads exist only to be dropped on the UI thread
enum Trash {
    Decks(Box<[DeckState; 4]>),
    Fx(Box<[FxUnitParams; 2]>),
    Audio(Arc<DecodedAudio>),
    Stems(Arc<StemTrack>),
    Wsola(Box<WsolaDeckState>),
}

const TRASH_CAPACITY: usize = 256;

/// What the UI shows of the audio side. The callback publishes it after every buffer with a
/// `try_lock`, so a UI read never makes the audio thread wait.
#[derive(Clone, Copy)]
struct MixReadback {
    sampler_active: [[bool; SAMPLER_SLOTS]; SAMPLER_BANKS],
    seq_enabled: bool,
    seq_step: usize,
    seq_steps: [[bool; STEP_COUNT]; STEP_LANES],
}

impl Default for MixReadback {
    fn default() -> Self {
        Self {
            sampler_active: [[false; SAMPLER_SLOTS]; SAMPLER_BANKS],
            seq_enabled: false,
            seq_step: 0,
            seq_steps: [[false; STEP_COUNT]; STEP_LANES],
        }
    }
}

struct LiveMixState {
    decks: [DeckState; 4],
    decoded: [Option<Arc<DecodedAudio>>; 4],
    decoded_stems: [Option<Arc<StemTrack>>; 4],
    /// Per-deck stem blend 0..1, ramped towards 1 where stems are ready and 0 where not.
    stem_amt: [f32; 4],
    wsola: [WsolaDeckState; 4],
    eqs: [ThreeBandEq; 4],
    filters: [BipolarFilter; 4],
    fx_units: [FxUnitDsp; 2],
    fx_params: [FxUnitParams; 2],
    sampler: SamplerEngine,
    sequencer: StepSequencer,
    cmd_rx: Option<Receiver<MixCmd>>,
    trash_tx: Option<SyncSender<Trash>>,
    readback: Arc<Mutex<MixReadback>>,
    crossfader: f64,
    crossfader_curve: crate::CrossfaderCurve,
    crossfader_reverse: bool,
    stem_xf_mode: crate::StemCrossfaderMode,
    master_volume: f64,
    muted: bool,
    cue_volume: f64,
    cue_mix: f64,
    split_cue: bool,
    has_headphone_stream: bool,
    play_times: [f64; 4],
    slip_times: [f64; 4],
    sample_counter: u64,
    recorder_tap: Option<RecordingTap>,
    aux_send_gain: f32,
    aux_send: Option<AuxSendTap>,
    aux_return_gain: f32,
    aux_return: Option<AuxReturnTap>,
    limiter_env: f32,
    limiter_gr_db: Arc<AtomicU32>,
    storytold: crate::storytold::StorytoldMaster,
}

/// Non-blocking stereo PCM UDP receiver (`DJFX` packets on `127.0.0.1:20811`)
/// mixing SynthCraft's live 3U FX / synth output back into DJCraft's Master bus.
pub struct AuxReturnTap {
    socket: std::net::UdpSocket,
    ring: VecDeque<(f32, f32)>,
    pkt_buf: [u8; 8 + 512 * 8],
    packets: Arc<AtomicU64>,
}

impl AuxReturnTap {
    pub fn bind(port: u16) -> Option<Self> {
        let socket = std::net::UdpSocket::bind(("127.0.0.1", port)).ok()?;
        let _ = socket.set_nonblocking(true);
        Some(Self {
            socket,
            ring: VecDeque::with_capacity(4096),
            pkt_buf: [0u8; 8 + 512 * 8],
            packets: Arc::new(AtomicU64::new(0)),
        })
    }

    pub fn local_port(&self) -> u16 {
        self.socket.local_addr().map(|a| a.port()).unwrap_or(0)
    }

    pub fn packet_count(&self) -> u64 {
        self.packets.load(Ordering::Relaxed)
    }

    pub fn poll_and_pop(&mut self) -> (f32, f32) {
        // Drain any ready UDP packets (capped at 4 per sample call for RT safety)
        for _ in 0..4 {
            match self.socket.recv(&mut self.pkt_buf) {
                Ok(n) if n >= 16 && &self.pkt_buf[0..4] == b"DJFX" => {
                    let frame_count = (n - 8) / 8;
                    for i in 0..frame_count {
                        let off = 8 + i * 8;
                        let l = f32::from_le_bytes([
                            self.pkt_buf[off],
                            self.pkt_buf[off + 1],
                            self.pkt_buf[off + 2],
                            self.pkt_buf[off + 3],
                        ]);
                        let r = f32::from_le_bytes([
                            self.pkt_buf[off + 4],
                            self.pkt_buf[off + 5],
                            self.pkt_buf[off + 6],
                            self.pkt_buf[off + 7],
                        ]);
                        if self.ring.len() >= 4096 {
                            self.ring.pop_front();
                        }
                        if l.is_finite() && r.is_finite() {
                            self.ring
                                .push_back((l.clamp(-2.0, 2.0), r.clamp(-2.0, 2.0)));
                        }
                    }
                    self.packets.fetch_add(1, Ordering::Relaxed);
                }
                _ => break,
            }
        }
        self.ring.pop_front().unwrap_or((0.0, 0.0))
    }
}

/// Allocation-free stereo PCM UDP sender (`DJFX` 128-frame packets -> `127.0.0.1:20810`)
/// feeding DJCraft's post-fader mix into SynthCraft's 3U Modular FX rack.
struct AuxSendTap {
    socket: std::net::UdpSocket,
    buf: [u8; 8 + 128 * 8],
    frames: usize,
    seq: u32,
}

impl AuxSendTap {
    fn new() -> Option<Self> {
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").ok()?;
        let _ = sock.set_nonblocking(true);
        let mut buf = [0u8; 8 + 128 * 8];
        buf[0..4].copy_from_slice(b"DJFX");
        Some(Self {
            socket: sock,
            buf,
            frames: 0,
            seq: 0,
        })
    }

    #[inline]
    fn push_frame(&mut self, l: f32, r: f32) {
        let off = 8 + self.frames * 8;
        self.buf[off..off + 4].copy_from_slice(&l.to_le_bytes());
        self.buf[off + 4..off + 8].copy_from_slice(&r.to_le_bytes());
        self.frames += 1;
        if self.frames >= 128 {
            self.buf[4..8].copy_from_slice(&self.seq.to_le_bytes());
            let _ = self.socket.send_to(&self.buf, "127.0.0.1:20810");
            self.seq = self.seq.wrapping_add(1);
            self.frames = 0;
        }
    }
}

impl LiveMixState {
    fn new(sample_rate: u32) -> Self {
        Self {
            decks: [
                AudioEngine::create_deck(DeckId::DeckA),
                AudioEngine::create_deck(DeckId::DeckB),
                AudioEngine::create_deck(DeckId::DeckC),
                AudioEngine::create_deck(DeckId::DeckD),
            ],
            decoded: [None, None, None, None],
            decoded_stems: [None, None, None, None],
            stem_amt: [0.0; 4],
            wsola: [
                WsolaDeckState::new(sample_rate),
                WsolaDeckState::new(sample_rate),
                WsolaDeckState::new(sample_rate),
                WsolaDeckState::new(sample_rate),
            ],
            eqs: [
                ThreeBandEq::new(sample_rate),
                ThreeBandEq::new(sample_rate),
                ThreeBandEq::new(sample_rate),
                ThreeBandEq::new(sample_rate),
            ],
            filters: [
                BipolarFilter::new(sample_rate),
                BipolarFilter::new(sample_rate),
                BipolarFilter::new(sample_rate),
                BipolarFilter::new(sample_rate),
            ],
            fx_units: [FxUnitDsp::new(sample_rate), FxUnitDsp::new(sample_rate)],
            fx_params: [FxUnitParams::default_unit(0), FxUnitParams::default_unit(1)],
            sampler: SamplerEngine::new(sample_rate),
            sequencer: StepSequencer::new(sample_rate),
            cmd_rx: None,
            trash_tx: None,
            readback: Arc::new(Mutex::new(MixReadback::default())),
            crossfader: 0.0,
            crossfader_curve: crate::CrossfaderCurve::Smooth,
            crossfader_reverse: false,
            stem_xf_mode: crate::StemCrossfaderMode::FullMix,
            master_volume: 0.75,
            muted: false,
            cue_volume: 0.85,
            cue_mix: 0.35,
            split_cue: false,
            has_headphone_stream: false,
            play_times: [0.0; 4],
            slip_times: [0.0; 4],
            sample_counter: 0,
            recorder_tap: None,
            aux_send_gain: 0.0,
            aux_send: None,
            aux_return_gain: 0.0,
            aux_return: None,
            limiter_env: 0.0,
            limiter_gr_db: Arc::new(AtomicU32::new(0.0_f32.to_bits())),
            storytold: crate::storytold::StorytoldMaster::new(sample_rate as f32),
        }
    }
}

pub struct AudioOutput {
    _stream: Option<Stream>,
    headphone_stream: Option<Stream>,
    state: Arc<Mutex<LiveMixState>>,
    cue_ring: Arc<Mutex<VecDeque<(f32, f32)>>>,
    cmd_tx: Sender<MixCmd>,
    trash_rx: Receiver<Trash>,
    readback: Arc<Mutex<MixReadback>>,
    limiter_gr_db: Arc<AtomicU32>,
    active_recording: Option<ActiveRecording>,
    /// Set by the master stream's error callback; cleared by `recover_if_lost`.
    stream_lost: Arc<AtomicBool>,
    headphone_lost: Arc<AtomicBool>,
    dropouts: Arc<AtomicU64>,
    last_recover_attempt: Option<Instant>,
    loss_reported: bool,
    options: OutputOptions,
    /// Fixed master buffer size in frames; `None` when the device chose it.
    pub buffer_frames: Option<u32>,
    /// Set when the master stream runs, but not on the device or buffer size asked for.
    pub note: Option<String>,
    pub device_name: String,
    pub headphone_device_name: Option<String>,
    pub sample_rate: u32,
    pub active: bool,
    pub error: Option<String>,
}

/// Which device the master bus plays on and how large its buffer is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputOptions {
    /// Device name as listed by [`AudioOutput::list_output_devices`]. `None` follows the OS
    /// default output.
    pub device: Option<String>,
    /// Buffer size in frames. `None` leaves it to the device. Smaller means lower latency and
    /// a higher risk of dropouts.
    pub buffer_frames: Option<u32>,
}

/// Buffer sizes offered in Settings, in frames.
pub const BUFFER_FRAME_CHOICES: [u32; 6] = [64, 128, 256, 512, 1024, 2048];

struct MasterStream {
    stream: Stream,
    device_name: String,
    sample_rate: u32,
    /// The fixed buffer size in use, `None` when the device chose it.
    buffer_frames: Option<u32>,
    /// Set when the stream runs, but not the way it was asked for.
    note: Option<String>,
}

struct MasterStreamError {
    device_name: String,
    sample_rate: u32,
    message: String,
}

/// What a master callback needs; cloned for every attempt to build the stream.
struct MasterCallbackParts {
    channels: usize,
    sample_rate: u32,
    state: Arc<Mutex<LiveMixState>>,
    cue_ring: Arc<Mutex<VecDeque<(f32, f32)>>>,
    stream_lost: Arc<AtomicBool>,
    dropouts: Arc<AtomicU64>,
}

fn build_master_stream(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    sample_format: SampleFormat,
    parts: &MasterCallbackParts,
) -> Result<Stream, String> {
    let channels = parts.channels;
    let sample_rate = parts.sample_rate;
    let lost = Arc::clone(&parts.stream_lost);
    let err_fn = move |err| {
        eprintln!("[djcraft-audio] master stream error: {err}");
        lost.store(true, Ordering::Relaxed);
    };

    let st = Arc::clone(&parts.state);
    let ring = Arc::clone(&parts.cue_ring);
    let drops = Arc::clone(&parts.dropouts);
    // Reused by every callback so the audio thread does not allocate once it is warm.
    let mut cue_batch: Vec<(f32, f32)> = Vec::with_capacity(CUE_RING_CAPACITY);
    let stream_res = match sample_format {
        SampleFormat::F32 => device.build_output_stream(
            config,
            move |data: &mut [f32], _| {
                let filled = catch_unwind(AssertUnwindSafe(|| {
                    fill_buffer_f32(
                        data,
                        channels,
                        sample_rate,
                        &st,
                        &ring,
                        &drops,
                        &mut cue_batch,
                    );
                }));
                if filled.is_err() {
                    data.fill(0.0);
                    drops.fetch_add(1, Ordering::Relaxed);
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            config,
            move |data: &mut [i16], _| {
                let filled = catch_unwind(AssertUnwindSafe(|| {
                    fill_buffer_i16(
                        data,
                        channels,
                        sample_rate,
                        &st,
                        &ring,
                        &drops,
                        &mut cue_batch,
                    );
                }));
                if filled.is_err() {
                    data.fill(0);
                    drops.fetch_add(1, Ordering::Relaxed);
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_output_stream(
            config,
            move |data: &mut [u16], _| {
                let filled = catch_unwind(AssertUnwindSafe(|| {
                    fill_buffer_u16(
                        data,
                        channels,
                        sample_rate,
                        &st,
                        &ring,
                        &drops,
                        &mut cue_batch,
                    );
                }));
                if filled.is_err() {
                    data.fill(u16::MAX / 2);
                    drops.fetch_add(1, Ordering::Relaxed);
                }
            },
            err_fn,
            None,
        ),
        other => return Err(format!("Unsupported sample format: {other:?}")),
    };
    let stream = stream_res.map_err(|err| format!("Failed to build audio stream: {err}"))?;
    stream
        .play()
        .map_err(|err| format!("Failed to start audio stream: {err}"))?;
    Ok(stream)
}

/// The sound system. Use this instead of cpal's own `default_host`.
///
/// On Windows cpal keeps one device list for the whole program, made by the first thread that
/// asks. Windows takes it away when that thread ends and no other one uses the sound system; on
/// a computer without a sound device the next question then ends the program (BUG-148). So the
/// first question comes from a thread that stays.
pub fn sound_host() -> cpal::Host {
    static KEEPER: std::sync::Once = std::sync::Once::new();
    KEEPER.call_once(|| {
        let (ready, wait) = std::sync::mpsc::channel();
        let keeper = std::thread::Builder::new()
            .name("sound-system".into())
            .spawn(move || {
                let _ = cpal::default_host().default_output_device();
                let _ = ready.send(());
                loop {
                    std::thread::park();
                }
            });
        if keeper.is_ok() {
            let _ = wait.recv();
        }
    });
    cpal::default_host()
}

/// The buffer size to ask the device for: the wanted size, kept inside what it supports.
fn clamp_buffer_frames(wanted: u32, supported: &cpal::SupportedBufferSize) -> u32 {
    match supported {
        cpal::SupportedBufferSize::Range { min, max } if min <= max => wanted.clamp(*min, *max),
        _ => wanted,
    }
}

/// Open and start the master output stream as `options` ask. A named device that is gone falls
/// back to the OS default output, and a buffer size the device refuses falls back to its own;
/// both are reported in `MasterStream::note` instead of leaving the booth silent.
fn open_master_stream(
    options: &OutputOptions,
    state: &Arc<Mutex<LiveMixState>>,
    cue_ring: &Arc<Mutex<VecDeque<(f32, f32)>>>,
    stream_lost: &Arc<AtomicBool>,
    dropouts: &Arc<AtomicU64>,
) -> Result<MasterStream, MasterStreamError> {
    let fail = |device_name: &str, sample_rate: u32, message: String| MasterStreamError {
        device_name: device_name.to_string(),
        sample_rate,
        message,
    };
    let wanted_device = options.device.as_deref();
    let host = sound_host();
    let named = wanted_device.and_then(|name| {
        host.output_devices()
            .ok()?
            .find(|d| d.name().ok().as_deref() == Some(name))
    });
    let mut note = match (wanted_device, &named) {
        (Some(name), None) => Some(format!(
            "'{name}' is not connected, using the default output"
        )),
        _ => None,
    };
    let Some(device) = named.or_else(|| host.default_output_device()) else {
        return Err(fail(
            wanted_device.unwrap_or("None"),
            44100,
            "No audio output device found".to_string(),
        ));
    };

    let device_name = device
        .name()
        .unwrap_or_else(|_| "Default Audio Device".to_string());
    let supported = device
        .default_output_config()
        .map_err(|err| fail(&device_name, 44100, format!("Audio config error: {err}")))?;

    let sample_rate = supported.sample_rate().0;
    let sample_format = supported.sample_format();
    let fixed_frames = options
        .buffer_frames
        .map(|wanted| clamp_buffer_frames(wanted, supported.buffer_size()));
    let default_config: cpal::StreamConfig = supported.into();
    let parts = MasterCallbackParts {
        channels: default_config.channels as usize,
        sample_rate,
        state: Arc::clone(state),
        cue_ring: Arc::clone(cue_ring),
        stream_lost: Arc::clone(stream_lost),
        dropouts: Arc::clone(dropouts),
    };

    if let Some(frames) = fixed_frames {
        let mut config = default_config.clone();
        config.buffer_size = cpal::BufferSize::Fixed(frames);
        match build_master_stream(&device, &config, sample_format, &parts) {
            Ok(stream) => {
                return Ok(MasterStream {
                    stream,
                    device_name,
                    sample_rate,
                    buffer_frames: Some(frames),
                    note,
                });
            }
            Err(err) => {
                note = Some(format!(
                    "{device_name} refused a {frames}-frame buffer ({err}), using its default"
                ));
            }
        }
    }

    let stream = build_master_stream(&device, &default_config, sample_format, &parts)
        .map_err(|message| fail(&device_name, sample_rate, message))?;
    Ok(MasterStream {
        stream,
        device_name,
        sample_rate,
        buffer_frames: None,
        note,
    })
}

/// Take the mix lock from the audio callback. The UI holds it for microseconds at a time, so a
/// short bounded spin gets it instead of dropping the buffer; a lock poisoned by a panic on
/// another thread is still usable for playback. `None` (counted as a dropout) means silence.
fn lock_mix<'a>(
    state: &'a Mutex<LiveMixState>,
    dropouts: &AtomicU64,
) -> Option<MutexGuard<'a, LiveMixState>> {
    for _ in 0..MIX_LOCK_SPINS {
        match state.try_lock() {
            Ok(guard) => return Some(guard),
            Err(TryLockError::Poisoned(poisoned)) => return Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => std::hint::spin_loop(),
        }
    }
    dropouts.fetch_add(1, Ordering::Relaxed);
    None
}

impl AudioOutput {
    /// Enumerate available OS audio output device names (WASAPI on Windows).
    pub fn list_output_devices() -> Vec<String> {
        let host = sound_host();
        let Ok(devices) = host.output_devices() else {
            return Vec::new();
        };
        devices.filter_map(|d| d.name().ok()).collect()
    }

    /// Open the default OS audio output device (WASAPI on Windows) and start streaming.
    /// Never panics: if no audio device is present, returns an inactive handle with `error`
    /// that [`AudioOutput::recover_if_lost`] keeps retrying, so a device plugged in later works.
    pub fn start_default() -> Self {
        Self::start(OutputOptions::default())
    }

    /// Like [`AudioOutput::start_default`], on the device and buffer size `options` ask for.
    pub fn start(options: OutputOptions) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let mut mix = LiveMixState::new(44100);
        mix.cmd_rx = Some(cmd_rx);
        let (trash_tx, trash_rx) = mpsc::sync_channel(TRASH_CAPACITY);
        mix.trash_tx = Some(trash_tx);
        let readback = Arc::clone(&mix.readback);
        let limiter_gr_db = Arc::clone(&mix.limiter_gr_db);
        let state = Arc::new(Mutex::new(mix));
        let cue_ring = Arc::new(Mutex::new(VecDeque::with_capacity(CUE_RING_CAPACITY)));
        let stream_lost = Arc::new(AtomicBool::new(false));
        let dropouts = Arc::new(AtomicU64::new(0));

        let opened = open_master_stream(&options, &state, &cue_ring, &stream_lost, &dropouts);
        let mut out = AudioOutput {
            options,
            buffer_frames: None,
            note: None,
            _stream: None,
            headphone_stream: None,
            state,
            cue_ring,
            cmd_tx,
            trash_rx,
            readback,
            limiter_gr_db,
            active_recording: None,
            stream_lost,
            headphone_lost: Arc::new(AtomicBool::new(false)),
            dropouts,
            last_recover_attempt: None,
            loss_reported: false,
            device_name: "None".to_string(),
            headphone_device_name: None,
            sample_rate: 44100,
            active: false,
            error: None,
        };
        match opened {
            Ok(master) => {
                out.adopt_master(master);
            }
            Err(err) => {
                out.device_name = err.device_name;
                out.sample_rate = err.sample_rate;
                out.error = Some(err.message);
                out.stream_lost.store(true, Ordering::Relaxed);
            }
        }
        out
    }

    /// Takes the stream over and returns its note, if it does not run as asked for.
    fn adopt_master(&mut self, master: MasterStream) -> Option<String> {
        self._stream = Some(master.stream);
        self.device_name = master.device_name;
        self.sample_rate = master.sample_rate;
        self.buffer_frames = master.buffer_frames;
        self.active = true;
        self.error = None;
        self.note = master.note.clone();
        master.note
    }

    /// The device and buffer size the master bus was asked to use.
    pub fn output_options(&self) -> &OutputOptions {
        &self.options
    }

    /// Output latency of one buffer in milliseconds, when the buffer size is fixed.
    pub fn buffer_latency_ms(&self) -> Option<f64> {
        self.buffer_frames
            .map(|frames| frames as f64 * 1000.0 / self.sample_rate.max(1) as f64)
    }

    /// Move the master bus to another device and/or buffer size. The mix state is kept, so
    /// playing decks carry on after the short gap of the switch. If the new stream cannot be
    /// opened, the output goes into recovery with the new options and the error is returned.
    pub fn reopen_master(&mut self, options: OutputOptions) -> Result<String, String> {
        // Drop the running stream first: WASAPI will not reopen a device that is still held.
        self._stream = None;
        self.active = false;
        self.options = options;
        self.stream_lost.store(false, Ordering::Relaxed);
        self.loss_reported = false;
        match open_master_stream(
            &self.options,
            &self.state,
            &self.cue_ring,
            &self.stream_lost,
            &self.dropouts,
        ) {
            Ok(master) => {
                let note = self.adopt_master(master);
                Ok(note.unwrap_or_else(|| self.describe_output()))
            }
            Err(err) => {
                self.error = Some(err.message.clone());
                self.stream_lost.store(true, Ordering::Relaxed);
                Err(err.message)
            }
        }
    }

    fn describe_output(&self) -> String {
        match self.buffer_latency_ms() {
            Some(ms) => format!(
                "Audio output: {} ({} Hz, {} frames = {ms:.1} ms)",
                self.device_name,
                self.sample_rate,
                self.buffer_frames.unwrap_or(0)
            ),
            None => format!(
                "Audio output: {} ({} Hz, device buffer)",
                self.device_name, self.sample_rate
            ),
        }
    }

    /// Buffers the master callback had to fill with silence (mix lock busy or a callback panic).
    pub fn dropout_count(&self) -> u64 {
        self.dropouts.load(Ordering::Relaxed)
    }

    /// True while the master stream is down and waiting for [`AudioOutput::recover_if_lost`].
    pub fn stream_lost(&self) -> bool {
        self.stream_lost.load(Ordering::Relaxed)
    }

    /// Reopen a master or headphone stream the OS reported as failed (device unplugged, driver
    /// reset, default device changed). Call once per UI frame: it does nothing while the streams
    /// are healthy and retries at most every [`RECOVER_RETRY`]. The mix state is kept, so decks
    /// carry on from where they were. Returns a status line when something changed.
    pub fn recover_if_lost(&mut self) -> Option<String> {
        let master_lost = self.stream_lost.load(Ordering::Relaxed);
        let headphone_lost = self.headphone_lost.load(Ordering::Relaxed);
        if !master_lost && !headphone_lost {
            return None;
        }
        let now = Instant::now();
        if let Some(last) = self.last_recover_attempt {
            if now.duration_since(last) < RECOVER_RETRY {
                return None;
            }
        }
        self.last_recover_attempt = Some(now);
        let mut report = None;

        if master_lost {
            // Drop the dead stream first: WASAPI will not reopen a device that is still held.
            self._stream = None;
            self.active = false;
            self.stream_lost.store(false, Ordering::Relaxed);
            match open_master_stream(
                &self.options,
                &self.state,
                &self.cue_ring,
                &self.stream_lost,
                &self.dropouts,
            ) {
                Ok(master) => {
                    let note = self.adopt_master(master);
                    self.loss_reported = false;
                    report = Some(match note {
                        Some(note) => format!("Audio output recovered: {note}"),
                        None => format!(
                            "Audio output recovered on {} ({} Hz)",
                            self.device_name, self.sample_rate
                        ),
                    });
                }
                Err(err) => {
                    self.stream_lost.store(true, Ordering::Relaxed);
                    if !self.loss_reported {
                        report = Some(format!(
                            "Audio output lost ({}) - retrying every {} s",
                            err.message,
                            RECOVER_RETRY.as_secs()
                        ));
                    }
                    self.loss_reported = true;
                    self.error = Some(err.message);
                }
            }
        }

        if headphone_lost {
            self.headphone_lost.store(false, Ordering::Relaxed);
            if let Some(name) = self.headphone_device_name.clone() {
                match self.set_headphone_device(Some(&name)) {
                    Ok(_) => {
                        report.get_or_insert(format!("Headphone output recovered on {name}"));
                    }
                    Err(_) => {
                        // Keep the name so the next retry targets the same device.
                        self.headphone_device_name = Some(name);
                        self.headphone_lost.store(true, Ordering::Relaxed);
                    }
                }
            }
        }
        report
    }

    /// Open (or close when `None`) a dedicated secondary WASAPI output device for Headphone PFL Cue.
    pub fn set_headphone_device(&mut self, device_name: Option<&str>) -> Result<String, String> {
        self.headphone_stream = None;
        self.headphone_device_name = None;
        if let Ok(mut guard) = self.state.lock() {
            guard.has_headphone_stream = false;
        }
        if let Ok(mut ring) = self.cue_ring.lock() {
            ring.clear();
        }

        let Some(target_name) = device_name.filter(|s| !s.trim().is_empty()) else {
            return Ok(
                "Headphone bus disabled (use Split Cue for single-device monitoring)".to_string(),
            );
        };

        let host = sound_host();
        let devices = host
            .output_devices()
            .map_err(|e| format!("Failed to enumerate output devices: {e}"))?;
        let Some(device) = devices
            .into_iter()
            .find(|d| d.name().ok().as_deref() == Some(target_name))
        else {
            return Err(format!("Headphone device not found: {target_name}"));
        };

        let supported = device
            .default_output_config()
            .map_err(|e| format!("Headphone config error: {e}"))?;
        let channels = supported.channels() as usize;
        let sample_format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let ring = Arc::clone(&self.cue_ring);
        let lost = Arc::clone(&self.headphone_lost);
        let err_fn = move |err| {
            eprintln!("[djcraft-audio] headphone stream error: {err}");
            lost.store(true, Ordering::Relaxed);
        };

        let stream = match sample_format {
            SampleFormat::F32 => device.build_output_stream(
                &config,
                move |data: &mut [f32], _| fill_cue_f32(data, channels, &ring),
                err_fn,
                None,
            ),
            SampleFormat::I16 => device.build_output_stream(
                &config,
                move |data: &mut [i16], _| fill_cue_i16(data, channels, &ring),
                err_fn,
                None,
            ),
            SampleFormat::U16 => device.build_output_stream(
                &config,
                move |data: &mut [u16], _| fill_cue_u16(data, channels, &ring),
                err_fn,
                None,
            ),
            other => {
                return Err(format!("Unsupported headphone sample format: {other:?}"));
            }
        }
        .map_err(|e| format!("Failed to build headphone stream: {e}"))?;

        stream
            .play()
            .map_err(|e| format!("Failed to start headphone stream: {e}"))?;

        self.headphone_stream = Some(stream);
        self.headphone_device_name = Some(target_name.to_string());
        if let Ok(mut guard) = self.state.lock() {
            guard.has_headphone_stream = true;
        }
        Ok(format!("Headphone PFL bus routed to {target_name}"))
    }

    /// Start live lossless Master recording (WAV or FLAC).
    pub fn start_recording(
        &mut self,
        output_path: PathBuf,
        format: RecordingFormat,
    ) -> Result<PathBuf, String> {
        if self.active_recording.is_some() {
            return Err("Recording already in progress".to_string());
        }
        let (rec, tap) = ActiveRecording::start(output_path.clone(), self.sample_rate, format)?;
        if let Ok(mut guard) = self.state.lock() {
            guard.recorder_tap = Some(tap);
        }
        self.active_recording = Some(rec);
        Ok(output_path)
    }

    /// Set the post-fader stereo Aux Send gain (`0.0..=1.0`) streaming `DJFX` UDP audio packets
    /// to SynthCraft's 3U Modular FX rack (`127.0.0.1:20810`).
    pub fn set_synthcraft_aux_send(&self, gain: f32) {
        if let Ok(mut guard) = self.state.lock() {
            let g = gain.clamp(0.0, 1.0);
            guard.aux_send_gain = g;
            if g > 0.001 && guard.aux_send.is_none() {
                guard.aux_send = AuxSendTap::new();
            } else if g <= 0.001 {
                guard.aux_send = None;
            }
        }
    }

    /// Enable or disable the bidirectional SynthCraft stereo Aux Return receiver (`127.0.0.1:20811`).
    pub fn set_synthcraft_aux_return(&self, gain: f32) {
        if let Ok(mut guard) = self.state.lock() {
            let g = gain.clamp(0.0, 1.5);
            guard.aux_return_gain = g;
            if g > 0.001 && guard.aux_return.is_none() {
                guard.aux_return = AuxReturnTap::bind(20811);
            } else if g <= 0.001 {
                guard.aux_return = None;
            }
        }
    }

    /// Configure crossfader curve (`Smooth`, `Linear`, `ScratchCut`) and Hamster reverse switch.
    pub fn set_crossfader_curve(&self, curve: crate::CrossfaderCurve, reverse: bool) {
        self.enqueue(MixCmd::SetCrossfaderCurve { curve, reverse });
    }

    /// Configure the stem-aware neural crossfader routing mode (`FullMix`, `VocalsOnly`, `DrumsOnly`, `BassSwap`, `InstrumentalOnly`).
    pub fn set_stem_crossfader_mode(&self, mode: crate::StemCrossfaderMode) {
        self.enqueue(MixCmd::SetStemCrossfaderMode(mode));
    }

    /// Integrated loudness of the post-limiter master, LUFS (BS.1770-4). Negative infinity until the meter has gated audio.
    pub fn master_integrated_lufs(&self) -> f64 {
        if let Ok(guard) = self.state.lock() {
            guard.storytold.integrated_lufs()
        } else {
            f64::NEG_INFINITY
        }
    }

    /// Latest Master Bus soft-knee limiter gain reduction in dB (`0.0` = clean, `> 0.0` = limiting).
    pub fn master_limiter_gr_db(&self) -> f32 {
        f32::from_bits(self.limiter_gr_db.load(Ordering::Relaxed))
    }

    /// Stop live Master recording and finalize WAV / transcode FLAC.
    pub fn stop_recording(&mut self) -> Result<RecordingStopReport, String> {
        let Some(rec) = self.active_recording.take() else {
            return Err("No active recording".to_string());
        };
        if let Ok(mut guard) = self.state.lock() {
            if let Some(mut tap) = guard.recorder_tap.take() {
                tap.flush();
            }
        }
        rec.finish()
    }

    pub fn is_recording(&self) -> bool {
        self.active_recording.is_some()
    }

    pub fn recording_seconds(&self) -> f64 {
        self.active_recording
            .as_ref()
            .map(ActiveRecording::recorded_seconds)
            .unwrap_or(0.0)
    }

    pub fn recording_path(&self) -> Option<&PathBuf> {
        self.active_recording.as_ref().map(|r| &r.output_path)
    }

    /// Attach or clear a decoded real audio file buffer for a deck (0..4).
    pub fn set_deck_audio(&self, deck_idx: usize, audio: Option<Arc<DecodedAudio>>) {
        if deck_idx >= 4 {
            return;
        }
        let wsola = audio
            .as_ref()
            .map(|a| Box::new(WsolaDeckState::new(a.sample_rate)));
        self.enqueue(MixCmd::SetDeckAudio {
            deck_idx,
            audio,
            wsola,
        });
    }

    /// Attach a (possibly still filling) stem track to a deck (0..4). Chunks that are not separated
    /// yet play the original; the stem knobs take effect per chunk as separation progresses.
    pub fn set_deck_stems(&self, deck_idx: usize, stems: Option<Arc<StemTrack>>) {
        if deck_idx >= 4 {
            return;
        }
        self.enqueue(MixCmd::SetDeckStems { deck_idx, stems });
    }

    /// Update Headphone PFL Cue volume, Cue/PGM blend, and single-device Split Cue mode.
    pub fn set_headphone_mix(&self, cue_volume: f64, cue_mix: f64, split_cue: bool) {
        self.enqueue(MixCmd::SetHeadphoneMix {
            cue_volume: cue_volume.clamp(0.0, 1.0),
            cue_mix: cue_mix.clamp(0.0, 1.0),
            split_cue,
        });
    }

    /// Push live FX 1 & FX 2 unit parameters into the real-time WASAPI mixer (non-blocking).
    pub fn set_fx_units(&self, units: [FxUnitParams; 2]) {
        let [a, b] = units;
        self.enqueue(MixCmd::SetFxUnits(Box::new([a.clamped(), b.clamped()])));
    }

    fn enqueue(&self, cmd: MixCmd) {
        if self.cmd_tx.send(cmd).is_err() {
            return;
        }
        // The live callback drains the queue. Offline (no stream, or the device is lost) nothing
        // else holds the mix lock, so the command is applied here and the engine stays current.
        if !self.active {
            if let Ok(mut guard) = self.state.try_lock() {
                drain_mix_queue(&mut guard);
                publish_readback(&guard);
            }
        }
        self.empty_trash();
    }

    /// Free, on this (UI) thread, what the audio thread has swapped out.
    fn empty_trash(&self) {
        while self.trash_rx.try_recv().is_ok() {}
    }

    pub fn trigger_sample(&self, bank: usize, slot: usize) {
        self.enqueue(MixCmd::Trigger { bank, slot });
    }

    pub fn stop_sample(&self, bank: usize, slot: usize) {
        self.enqueue(MixCmd::Stop { bank, slot });
    }

    pub fn stop_all_samples(&self) {
        self.enqueue(MixCmd::StopAll);
    }

    pub fn set_sample_slot_audio(
        &self,
        bank: usize,
        slot: usize,
        name: String,
        audio: Arc<DecodedAudio>,
    ) {
        self.enqueue(MixCmd::SetAudio {
            bank,
            slot,
            name,
            audio,
        });
    }

    pub fn set_sample_slot_config(
        &self,
        bank: usize,
        slot: usize,
        mode: SamplePlayMode,
        volume: f32,
    ) {
        self.enqueue(MixCmd::SetConfig {
            bank,
            slot,
            mode,
            volume,
        });
    }

    pub fn set_sampler_master_volume(&self, volume: f32) {
        self.enqueue(MixCmd::SetMasterVolume(volume));
    }

    pub fn sampler_active_mask(&self, bank: usize) -> [bool; SAMPLER_SLOTS] {
        match self.readback.lock() {
            Ok(rb) if bank < SAMPLER_BANKS => rb.sampler_active[bank],
            _ => [false; SAMPLER_SLOTS],
        }
    }

    pub fn sampler_slot_names(&self, bank: usize) -> [String; SAMPLER_SLOTS] {
        for _ in 0..200 {
            if let Ok(guard) = self.state.try_lock() {
                return guard.sampler.slot_names(bank);
            }
            std::thread::yield_now();
        }
        std::array::from_fn(|i| format!("Slot {}", i + 1))
    }

    pub fn set_sequencer_enabled(&self, enabled: bool) {
        self.enqueue(MixCmd::SeqSetEnabled(enabled));
    }

    pub fn set_sequencer_step(&self, lane: usize, step: usize, active: bool) {
        self.enqueue(MixCmd::SeqSetStep { lane, step, active });
    }

    pub fn set_sequencer_genre(&self, genre: DrumGenre) {
        self.enqueue(MixCmd::SeqSetGenre(genre));
    }

    pub fn clear_sequencer(&self) {
        self.enqueue(MixCmd::SeqClear);
    }

    pub fn set_sequencer_volume(&self, volume: f32) {
        self.enqueue(MixCmd::SeqSetVolume(volume));
    }

    pub fn sequencer_snapshot(&self) -> (bool, usize, [[bool; STEP_COUNT]; STEP_LANES]) {
        match self.readback.lock() {
            Ok(rb) => (rb.seq_enabled, rb.seq_step, rb.seq_steps),
            Err(_) => (false, 0, [[false; STEP_COUNT]; STEP_LANES]),
        }
    }

    /// Push the latest mixer and deck parameters into the live audio thread (non-blocking).
    pub fn sync_state(
        &self,
        decks: [DeckState; 4],
        crossfader: f64,
        master_volume: f64,
        muted: bool,
    ) {
        self.enqueue(MixCmd::Sync {
            decks: Box::new(decks),
            crossfader,
            master_volume,
            muted,
            out_sample_rate: self.sample_rate,
        });
    }
}

/// Hand a replaced value back to the UI thread; if its queue is full it is dropped here.
fn discard(guard: &LiveMixState, trash: Trash) {
    if let Some(tx) = &guard.trash_tx {
        let _ = tx.try_send(trash);
    }
}

/// Publish what the UI displays. Skipped when the UI is reading at this very moment.
fn publish_readback(guard: &LiveMixState) {
    if let Ok(mut rb) = guard.readback.try_lock() {
        for (bank, mask) in rb.sampler_active.iter_mut().enumerate() {
            *mask = guard.sampler.active_mask(bank);
        }
        rb.seq_enabled = guard.sequencer.enabled;
        rb.seq_step = guard.sequencer.current_step;
        rb.seq_steps = guard.sequencer.steps;
    }
}

/// Apply the UI's per-frame deck and mixer state on the audio side.
fn apply_sync(
    guard: &mut LiveMixState,
    mut decks: Box<[DeckState; 4]>,
    crossfader: f64,
    master_volume: f64,
    muted: bool,
    out_sample_rate: u32,
) {
    for (idx, new_deck) in decks.iter().enumerate() {
        let track_changed = guard.decks[idx]
            .loaded_track
            .as_ref()
            .map(|t| t.title.as_str())
            != new_deck.loaded_track.as_ref().map(|t| t.title.as_str());
        let seek_changed = guard.decks[idx].seek_gen != new_deck.seek_gen;
        let keylock_changed = guard.decks[idx].keylock != new_deck.keylock;
        if track_changed || seek_changed {
            let t0 = new_deck.position_seconds.max(0.0);
            guard.play_times[idx] = t0;
            guard.slip_times[idx] = t0;
            let sr = guard.decoded[idx]
                .as_ref()
                .map(|a| a.sample_rate as f64)
                .unwrap_or(out_sample_rate as f64);
            guard.wsola[idx].reset(t0 * sr);
        } else if new_deck.slip_mode
            && guard.decks[idx].scratch_velocity.is_some()
            && new_deck.scratch_velocity.is_none()
        {
            // Slip Mode release: snap playback back to the silent slip playhead!
            let t_slip = guard.slip_times[idx].max(0.0);
            guard.play_times[idx] = t_slip;
            let sr = guard.decoded[idx]
                .as_ref()
                .map(|a| a.sample_rate as f64)
                .unwrap_or(out_sample_rate as f64);
            guard.wsola[idx].reset(t_slip * sr);
        } else if keylock_changed {
            let sr = guard.decoded[idx]
                .as_ref()
                .map(|a| a.sample_rate as f64)
                .unwrap_or(out_sample_rate as f64);
            if new_deck.keylock {
                let start_samp = guard.play_times[idx] * sr;
                guard.wsola[idx].reset(start_samp);
            } else {
                guard.play_times[idx] = guard.wsola[idx].current_input_sample() / sr;
            }
        }
    }
    std::mem::swap(&mut guard.decks, &mut *decks);
    guard.crossfader = crossfader;
    guard.master_volume = master_volume;
    guard.muted = muted;
    discard(guard, Trash::Decks(decks));
}

fn drain_mix_queue(guard: &mut LiveMixState) {
    let Some(rx) = guard.cmd_rx.take() else {
        return;
    };
    while let Ok(cmd) = rx.try_recv() {
        match cmd {
            MixCmd::Trigger { bank, slot } => guard.sampler.trigger(bank, slot),
            MixCmd::Stop { bank, slot } => guard.sampler.stop_slot(bank, slot),
            MixCmd::StopAll => guard.sampler.stop_all(),
            MixCmd::SetAudio {
                bank,
                slot,
                name,
                audio,
            } => guard.sampler.set_slot_audio(bank, slot, name, audio),
            MixCmd::SetConfig {
                bank,
                slot,
                mode,
                volume,
            } => guard.sampler.set_slot_config(bank, slot, mode, volume),
            MixCmd::SetMasterVolume(volume) => {
                guard.sampler.master_volume = volume.clamp(0.0, 1.0);
            }
            MixCmd::SeqSetEnabled(en) => guard.sequencer.set_enabled(en),
            MixCmd::SeqSetStep { lane, step, active } => {
                guard.sequencer.set_step(lane, step, active);
            }
            MixCmd::SeqSetGenre(genre) => guard.sequencer.set_genre(genre),
            MixCmd::SeqClear => guard.sequencer.clear(),
            MixCmd::SeqSetVolume(vol) => {
                guard.sequencer.volume = vol.clamp(0.0, 1.0);
            }
            MixCmd::Sync {
                decks,
                crossfader,
                master_volume,
                muted,
                out_sample_rate,
            } => apply_sync(
                guard,
                decks,
                crossfader,
                master_volume,
                muted,
                out_sample_rate,
            ),
            MixCmd::SetDeckAudio {
                deck_idx,
                audio,
                wsola,
            } => {
                if deck_idx < 4 {
                    match wsola {
                        Some(mut fresh) => {
                            std::mem::swap(&mut guard.wsola[deck_idx], &mut *fresh);
                            discard(guard, Trash::Wsola(fresh));
                        }
                        None => guard.wsola[deck_idx].reset(0.0),
                    }
                    if let Some(old) = std::mem::replace(&mut guard.decoded[deck_idx], audio) {
                        discard(guard, Trash::Audio(old));
                    }
                    if let Some(old) = guard.decoded_stems[deck_idx].take() {
                        discard(guard, Trash::Stems(old));
                    }
                    guard.stem_amt[deck_idx] = 0.0;
                    guard.play_times[deck_idx] = 0.0;
                }
            }
            MixCmd::SetDeckStems { deck_idx, stems } => {
                if deck_idx < 4 {
                    if let Some(old) = std::mem::replace(&mut guard.decoded_stems[deck_idx], stems)
                    {
                        discard(guard, Trash::Stems(old));
                    }
                    guard.stem_amt[deck_idx] = 0.0;
                }
            }
            MixCmd::SetHeadphoneMix {
                cue_volume,
                cue_mix,
                split_cue,
            } => {
                guard.cue_volume = cue_volume;
                guard.cue_mix = cue_mix;
                guard.split_cue = split_cue;
            }
            MixCmd::SetFxUnits(mut units) => {
                std::mem::swap(&mut guard.fx_params, &mut *units);
                discard(guard, Trash::Fx(units));
            }
            MixCmd::SetCrossfaderCurve { curve, reverse } => {
                guard.crossfader_curve = curve;
                guard.crossfader_reverse = reverse;
            }
            MixCmd::SetStemCrossfaderMode(mode) => guard.stem_xf_mode = mode,
        }
    }
    guard.cmd_rx = Some(rx);
}

/// Residual stem mix (ClubCraft): `out = orig + amt * delta` with
/// `delta = (r - 1) * orig + sum(g_k * fx_k - r * s_k)`, `r` the mean stem gain. The part of the
/// track no stem holds (`orig - sum(s)`) follows `r`, so all gains at 1 without stem FX gives
/// exactly `orig` (delta is 0.0) and all gains at 0 gives silence. `s` are the raw stems, `fx` the
/// same stems after stem-scoped effects; `amt` fades the stems in and out (0..1).
fn residual_mix(
    orig: (f32, f32),
    raw: (&[f32; 4], &[f32; 4]),
    fx: (&[f32; 4], &[f32; 4]),
    gains: &[f32; 4],
    amt: f32,
) -> (f32, f32) {
    let rest = gains.iter().sum::<f32>() * 0.25;
    let mut dl = (rest - 1.0) * orig.0;
    let mut dr = (rest - 1.0) * orig.1;
    for (k, g) in gains.iter().enumerate() {
        dl += g * fx.0[k] - rest * raw.0[k];
        dr += g * fx.1[k] - rest * raw.1[k];
    }
    (orig.0 + amt * dl, orig.1 + amt * dr)
}

/// Compute one dual-bus frame: `((master_out_l, master_out_r), (cue_l, cue_r))`.
fn next_dual_bus_frame(guard: &mut LiveMixState, dt: f64) -> ((f32, f32), (f32, f32)) {
    drain_mix_queue(guard);
    let (ga, gb) = AudioEngine::crossfader_gains_curved(
        guard.crossfader,
        guard.crossfader_curve,
        guard.crossfader_reverse,
    );
    let gain_left = ga as f32;
    let gain_right = gb as f32;
    let out_sr = 1.0 / dt.max(1e-9);
    let idx = guard.sample_counter;

    let mut deck_post = [(0.0_f32, 0.0_f32); 4];
    let mut deck_pfl = [(0.0_f32, 0.0_f32); 4];

    let fx_params_snap = guard.fx_params.clone();
    let deck_ids = [DeckId::DeckA, DeckId::DeckB, DeckId::DeckC, DeckId::DeckD];

    for i in 0..4 {
        let deck = &guard.decks[i];
        let scratching = deck.scratch_velocity;
        if (!deck.is_playing && scratching.is_none()) || deck.loaded_track.is_none() {
            continue;
        }
        // Holding the vinyl platter still produces silence (hand brake)
        if let Some(vel) = scratching {
            if vel.abs() < 0.02 {
                continue;
            }
        }
        let deck_bpm = deck
            .loaded_track
            .as_ref()
            .map(|t| (t.bpm * (1.0 + deck.pitch_bend_pct / 100.0)).clamp(60.0, 200.0))
            .unwrap_or(126.0);
        let rate = match scratching {
            Some(vel) => vel.clamp(-4.0, 4.0),
            None => (1.0 + deck.pitch_bend_pct / 100.0).clamp(0.5, 2.0),
        };
        // Stem gains in StemKind order (drums, bass, other, vocals), crossfader routing applied.
        let xf_deck = if i == 0 || i == 2 {
            gain_left
        } else {
            gain_right
        };
        let (xf_v, xf_d, xf_b, xf_o) = match guard.stem_xf_mode {
            crate::StemCrossfaderMode::FullMix => (1.0, 1.0, 1.0, 1.0),
            crate::StemCrossfaderMode::VocalsOnly => (xf_deck, 1.0, 1.0, 1.0),
            crate::StemCrossfaderMode::DrumsOnly => (1.0, xf_deck, 1.0, 1.0),
            crate::StemCrossfaderMode::BassSwap => (1.0, 1.0, xf_deck, 1.0),
            crate::StemCrossfaderMode::InstrumentalOnly => (1.0, xf_deck, xf_deck, xf_deck),
        };
        let gains = [
            deck.stem_drums_gain as f32 * xf_d,
            deck.stem_bass_gain as f32 * xf_b,
            deck.stem_other_gain as f32 * xf_o,
            deck.stem_vocals_gain as f32 * xf_v,
        ];
        let stem_fx_active = fx_params_snap.iter().any(|fp| {
            fp.enabled
                && fp.target.matches_deck(deck_ids[i])
                && fp.stem_scope != FxStemScope::FullDeck
        });
        // Stems are only engaged when they change something; otherwise the deck plays the
        // original (with keylock if enabled), bit-exact.
        let stems_engaged = guard.decoded_stems[i].is_some()
            && (guard.decoded[i].is_none()
                || stem_fx_active
                || gains.iter().any(|g| (*g - 1.0).abs() > f32::EPSILON));

        let (mut pre_l, mut pre_r) = if let (true, Some(stems)) =
            (stems_engaged, guard.decoded_stems[i].clone())
        {
            let pos_sec = guard.play_times[i].max(0.0);
            // Original at its native rate (None for a stems-only deck).
            let orig = guard.decoded[i]
                .as_ref()
                .map(|a| sample_varispeed(a, pos_sec * a.sample_rate as f64));
            // Stems at 44.1 kHz, linearly interpolated between frames.
            let fpos = pos_sec * STEM_SAMPLE_RATE as f64;
            let f0 = fpos.floor() as usize;
            let frac = (fpos - f0 as f64) as f32;
            let frame = match (stems.frame(f0), stems.frame(f0 + 1)) {
                (Some(a), Some(b)) => Some(std::array::from_fn::<f32, 8, _>(|c| {
                    a[c] + (b[c] - a[c]) * frac
                })),
                (Some(a), None) => Some(a),
                _ => None,
            };
            // Fade towards stems only if the region ahead (in play direction) is ready too.
            let look = if rate >= 0.0 {
                f0 + STEM_LOOKAHEAD
            } else {
                f0.saturating_sub(STEM_LOOKAHEAD)
            };
            let look_ok = look >= stems.frames || stems.is_chunk_ready(look / STEM_CHUNK_FRAMES);
            guard.play_times[i] = (guard.play_times[i] + dt * rate).max(0.0);

            let (l, r) = match frame {
                Some(s) => {
                    let target = if look_ok { 1.0 } else { 0.0 };
                    let amt = if orig.is_none() {
                        1.0
                    } else if guard.stem_amt[i] < target {
                        (guard.stem_amt[i] + STEM_RAMP).min(1.0)
                    } else {
                        (guard.stem_amt[i] - STEM_RAMP).max(0.0)
                    };
                    guard.stem_amt[i] = amt;

                    let raw_l = [s[0], s[2], s[4], s[6]];
                    let raw_r = [s[1], s[3], s[5], s[7]];
                    let (mut fx_l, mut fx_r) = (raw_l, raw_r);
                    // Stem-targeted FX (e.g. Vocal Echo Out while drums stay dry).
                    for (u_idx, fp) in fx_params_snap.iter().enumerate() {
                        if fp.enabled && fp.target.matches_deck(deck_ids[i]) {
                            let k = match fp.stem_scope {
                                FxStemScope::VocalsOnly => 3,
                                FxStemScope::DrumsOnly => 0,
                                FxStemScope::FullDeck => continue,
                            };
                            let (wl, wr) = guard.fx_units[u_idx]
                                .process_stereo(fx_l[k], fx_r[k], fp, deck_bpm);
                            fx_l[k] = wl;
                            fx_r[k] = wr;
                        }
                    }
                    let orig = orig.unwrap_or((raw_l.iter().sum(), raw_r.iter().sum()));
                    residual_mix(orig, (&raw_l, &raw_r), (&fx_l, &fx_r), &gains, amt)
                }
                None => {
                    // Not separated here yet: the original plays (silence for stems-only).
                    guard.stem_amt[i] = 0.0;
                    orig.unwrap_or((0.0, 0.0))
                }
            };
            guard.eqs[i].process_stereo(
                l,
                r,
                deck.eq_low as f32,
                deck.eq_mid as f32,
                deck.eq_high as f32,
            )
        } else if let Some(audio) = guard.decoded[i].as_ref() {
            let sr_ratio = audio.sample_rate as f64 / out_sr;
            let key_ratio = if deck.key_shift_semitones != 0 {
                2.0_f64.powf(f64::from(deck.key_shift_semitones.clamp(-12, 12)) / 12.0)
            } else {
                1.0
            };
            let (l, r) = if deck.keylock && scratching.is_none() && deck.key_shift_semitones == 0 {
                let (wl, wr) = guard.wsola[i].next_sample(audio, rate * sr_ratio);
                guard.play_times[i] =
                    guard.wsola[i].current_input_sample() / audio.sample_rate.max(1) as f64;
                (wl, wr)
            } else {
                let eff_rate = rate * key_ratio;
                let sample_pos = (guard.play_times[i] * audio.sample_rate as f64).max(0.0);
                let lr = sample_varispeed(audio, sample_pos);
                guard.play_times[i] = (guard.play_times[i] + dt * eff_rate).max(0.0);
                lr
            };
            guard.eqs[i].process_stereo(
                l,
                r,
                deck.eq_low as f32,
                deck.eq_mid as f32,
                deck.eq_high as f32,
            )
        } else {
            let mut unit_deck = deck.clone();
            unit_deck.volume_fader = 1.0;
            let s = AudioEngine::sample_deck_frame(&unit_deck, guard.play_times[i], idx);
            guard.play_times[i] = (guard.play_times[i] + dt * rate).max(0.0);
            guard.eqs[i].process_stereo(
                s,
                s,
                deck.eq_low as f32,
                deck.eq_mid as f32,
                deck.eq_high as f32,
            )
        };

        // Per-deck bipolar Color Filter (LPF <-> Flat <-> HPF)
        let color_flt = deck.color_filter;
        let (fl, fr) = guard.filters[i].process_stereo(pre_l, pre_r, color_flt);
        pre_l = fl;
        pre_r = fr;

        // Full-deck FX only. Vocals/Drums scopes run in the stem branch and stay dry
        // when this deck has no sidecar stems.
        for (u_idx, fp) in fx_params_snap.iter().enumerate() {
            if fp.enabled
                && fp.target.matches_deck(deck_ids[i])
                && fp.stem_scope == FxStemScope::FullDeck
            {
                let (wl, wr) = guard.fx_units[u_idx].process_stereo(pre_l, pre_r, fp, deck_bpm);
                pre_l = wl;
                pre_r = wr;
            }
        }

        let vol = deck.volume_fader as f32;
        if deck.slip_mode && deck.is_playing {
            let norm_rate = (1.0 + deck.pitch_bend_pct / 100.0).clamp(0.5, 2.0);
            guard.slip_times[i] = (guard.slip_times[i] + dt * norm_rate).max(0.0);
        } else {
            guard.slip_times[i] = guard.play_times[i];
        }
        deck_post[i] = (pre_l * vol, pre_r * vol);
        if deck.pfl_cue {
            deck_pfl[i] = (pre_l, pre_r);
        }
    }

    guard.sample_counter = guard.sample_counter.wrapping_add(1);

    let seq_bpm = guard.decks[0]
        .loaded_track
        .as_ref()
        .map(|t| (t.bpm * (1.0 + guard.decks[0].pitch_bend_pct / 100.0)).clamp(60.0, 200.0))
        .unwrap_or(126.0);
    let (samp_l, samp_r) = guard.sampler.next_stereo_frame(out_sr);
    let (seq_l, seq_r) = guard.sequencer.next_stereo_frame(out_sr, seq_bpm);

    let (mut master_l, mut master_r) = if guard.muted || guard.master_volume <= 0.0 {
        (0.0, 0.0)
    } else {
        let stem_split = guard.stem_xf_mode != crate::StemCrossfaderMode::FullMix;
        let g0 = if stem_split && guard.decoded_stems[0].is_some() {
            1.0
        } else {
            gain_left
        };
        let g2 = if stem_split && guard.decoded_stems[2].is_some() {
            1.0
        } else {
            gain_left
        };
        let g1 = if stem_split && guard.decoded_stems[1].is_some() {
            1.0
        } else {
            gain_right
        };
        let g3 = if stem_split && guard.decoded_stems[3].is_some() {
            1.0
        } else {
            gain_right
        };
        let sum_l = deck_post[0].0 * g0
            + deck_post[2].0 * g2
            + deck_post[1].0 * g1
            + deck_post[3].0 * g3
            + samp_l
            + seq_l;
        let sum_r = deck_post[0].1 * g0
            + deck_post[2].1 * g2
            + deck_post[1].1 * g1
            + deck_post[3].1 * g3
            + samp_r
            + seq_r;
        let mv = guard.master_volume.clamp(0.0, 1.0) as f32;
        (sum_l.tanh() * mv, sum_r.tanh() * mv)
    };

    // Storytold master: flat simple_eq, then compressor. Silence still runs so the envelope releases.
    let (ml, mr) = guard.storytold.process_frame(master_l, master_r);
    master_l = ml;
    master_r = mr;

    // Master-targeted FX 1 / FX 2
    let master_bpm = guard.decks[0]
        .loaded_track
        .as_ref()
        .map(|t| t.bpm)
        .unwrap_or(126.0);
    for (u_idx, fp) in fx_params_snap.iter().enumerate() {
        if fp.enabled && fp.target == FxTarget::Master {
            let (wl, wr) = guard.fx_units[u_idx].process_stereo(master_l, master_r, fp, master_bpm);
            master_l = wl.tanh();
            master_r = wr.tanh();
        }
    }

    // Mix optional SynthCraft stereo Aux Return (`DJFX` UDP 127.0.0.1:20811) into Master bus
    let aux_ret_g = guard.aux_return_gain;
    if aux_ret_g > 0.001 {
        if let Some(ret) = guard.aux_return.as_mut() {
            let (rl, rr) = ret.poll_and_pop();
            master_l += rl * aux_ret_g;
            master_r += rr * aux_ret_g;
        }
    }

    // Soft-knee Club Master Limiter (threshold 0.88, fast attack / smooth release) + live GR meter
    let peak = master_l.abs().max(master_r.abs());
    let coeff = if peak > guard.limiter_env {
        0.35
    } else {
        0.002
    };
    guard.limiter_env += coeff * (peak - guard.limiter_env);
    let thresh = 0.88_f32;
    let lim_gain = if guard.limiter_env > thresh {
        let excess = guard.limiter_env / thresh;
        let compressed = 1.0 + (excess - 1.0) * 0.25;
        (compressed / excess).clamp(0.1, 1.0)
    } else {
        1.0
    };
    master_l = (master_l * lim_gain).tanh();
    master_r = (master_r * lim_gain).tanh();
    let gr_db = if lim_gain < 0.999 {
        (-20.0 * lim_gain.log10()).clamp(0.0, 24.0)
    } else {
        0.0
    };
    guard
        .limiter_gr_db
        .store(gr_db.to_bits(), Ordering::Relaxed);
    guard.storytold.meter_frame(master_l, master_r);

    // Feed live Master mix (pre-split) into the non-blocking WAV/FLAC recorder tap
    if let Some(tap) = guard.recorder_tap.as_mut() {
        tap.push_frame(master_l, master_r);
    }

    // Stream post-fader stereo Aux Send (`DJFX` UDP 127.0.0.1:20810) into SynthCraft's 3U rack
    let aux_g = guard.aux_send_gain;
    if aux_g > 0.001 {
        if let Some(aux) = guard.aux_send.as_mut() {
            aux.push_frame(master_l * aux_g, master_r * aux_g);
        }
    }

    // Headphone cue side always includes the sampler, so a full-CUE mix still hears pads.
    // At full PGM the cue bus is the master, which already contains the sampler once.
    let pfl_l = (deck_pfl[0].0 + deck_pfl[1].0 + deck_pfl[2].0 + deck_pfl[3].0 + samp_l).tanh();
    let pfl_r = (deck_pfl[0].1 + deck_pfl[1].1 + deck_pfl[2].1 + deck_pfl[3].1 + samp_r).tanh();
    let mix_t = guard.cue_mix.clamp(0.0, 1.0) as f32;
    let cv = guard.cue_volume.clamp(0.0, 1.0) as f32;
    let cue_l = (pfl_l * (1.0 - mix_t) + master_l * mix_t).tanh() * cv;
    let cue_r = (pfl_r * (1.0 - mix_t) + master_r * mix_t).tanh() * cv;

    // Single-device Split Mono Cue mode: Left = Cue Mono, Right = Master Mono
    let master_out = if guard.split_cue && !guard.has_headphone_stream {
        ((cue_l + cue_r) * 0.5, (master_l + master_r) * 0.5)
    } else {
        (master_l, master_r)
    };

    (master_out, (cue_l, cue_r))
}

fn push_cue_frames(ring: &Arc<Mutex<VecDeque<(f32, f32)>>>, frames: &[(f32, f32)]) {
    if frames.is_empty() {
        return;
    }
    if let Ok(mut q) = ring.try_lock() {
        for &lr in frames {
            if q.len() >= CUE_RING_CAPACITY {
                q.pop_front();
            }
            q.push_back(lr);
        }
    }
}

fn fill_buffer_f32(
    data: &mut [f32],
    channels: usize,
    sample_rate: u32,
    state: &Arc<Mutex<LiveMixState>>,
    cue_ring: &Arc<Mutex<VecDeque<(f32, f32)>>>,
    dropouts: &AtomicU64,
    cue_batch: &mut Vec<(f32, f32)>,
) {
    let Some(mut guard) = lock_mix(state, dropouts) else {
        data.fill(0.0);
        return;
    };
    let dt = 1.0 / sample_rate.max(1) as f64;
    let ch = channels.max(1);
    let push_hp = guard.has_headphone_stream;
    cue_batch.clear();

    for frame in data.chunks_mut(ch) {
        let ((l, r), cue) = next_dual_bus_frame(&mut guard, dt);
        if push_hp {
            cue_batch.push(cue);
        }
        if ch == 1 {
            frame[0] = (l + r) * 0.5;
        } else {
            frame[0] = l;
            frame[1] = r;
            for extra in frame.iter_mut().skip(2) {
                *extra = 0.0;
            }
        }
    }
    publish_readback(&guard);
    drop(guard);
    if push_hp {
        push_cue_frames(cue_ring, cue_batch);
    }
}

fn fill_buffer_i16(
    data: &mut [i16],
    channels: usize,
    sample_rate: u32,
    state: &Arc<Mutex<LiveMixState>>,
    cue_ring: &Arc<Mutex<VecDeque<(f32, f32)>>>,
    dropouts: &AtomicU64,
    cue_batch: &mut Vec<(f32, f32)>,
) {
    let Some(mut guard) = lock_mix(state, dropouts) else {
        data.fill(0);
        return;
    };
    let dt = 1.0 / sample_rate.max(1) as f64;
    let ch = channels.max(1);
    let push_hp = guard.has_headphone_stream;
    cue_batch.clear();

    for frame in data.chunks_mut(ch) {
        let ((l, r), cue) = next_dual_bus_frame(&mut guard, dt);
        if push_hp {
            cue_batch.push(cue);
        }
        let li = (l.clamp(-1.0, 1.0) * 32767.0) as i16;
        let ri = (r.clamp(-1.0, 1.0) * 32767.0) as i16;
        if ch == 1 {
            frame[0] = ((li as i32 + ri as i32) / 2) as i16;
        } else {
            frame[0] = li;
            frame[1] = ri;
            for extra in frame.iter_mut().skip(2) {
                *extra = 0;
            }
        }
    }
    publish_readback(&guard);
    drop(guard);
    if push_hp {
        push_cue_frames(cue_ring, cue_batch);
    }
}

fn fill_buffer_u16(
    data: &mut [u16],
    channels: usize,
    sample_rate: u32,
    state: &Arc<Mutex<LiveMixState>>,
    cue_ring: &Arc<Mutex<VecDeque<(f32, f32)>>>,
    dropouts: &AtomicU64,
    cue_batch: &mut Vec<(f32, f32)>,
) {
    let Some(mut guard) = lock_mix(state, dropouts) else {
        data.fill(u16::MAX / 2);
        return;
    };
    let dt = 1.0 / sample_rate.max(1) as f64;
    let ch = channels.max(1);
    let push_hp = guard.has_headphone_stream;
    cue_batch.clear();

    for frame in data.chunks_mut(ch) {
        let ((l, r), cue) = next_dual_bus_frame(&mut guard, dt);
        if push_hp {
            cue_batch.push(cue);
        }
        let lu = ((l.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16;
        let ru = ((r.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16;
        if ch == 1 {
            frame[0] = ((lu as u32 + ru as u32) / 2) as u16;
        } else {
            frame[0] = lu;
            frame[1] = ru;
            for extra in frame.iter_mut().skip(2) {
                *extra = u16::MAX / 2;
            }
        }
    }
    publish_readback(&guard);
    drop(guard);
    if push_hp {
        push_cue_frames(cue_ring, cue_batch);
    }
}

fn fill_cue_f32(data: &mut [f32], channels: usize, cue_ring: &Arc<Mutex<VecDeque<(f32, f32)>>>) {
    let Ok(mut q) = cue_ring.try_lock() else {
        data.fill(0.0);
        return;
    };
    let ch = channels.max(1);
    for frame in data.chunks_mut(ch) {
        let (l, r) = q.pop_front().unwrap_or((0.0, 0.0));
        if ch == 1 {
            frame[0] = (l + r) * 0.5;
        } else {
            frame[0] = l;
            frame[1] = r;
            for extra in frame.iter_mut().skip(2) {
                *extra = 0.0;
            }
        }
    }
}

fn fill_cue_i16(data: &mut [i16], channels: usize, cue_ring: &Arc<Mutex<VecDeque<(f32, f32)>>>) {
    let Ok(mut q) = cue_ring.try_lock() else {
        data.fill(0);
        return;
    };
    let ch = channels.max(1);
    for frame in data.chunks_mut(ch) {
        let (l, r) = q.pop_front().unwrap_or((0.0, 0.0));
        let li = (l.clamp(-1.0, 1.0) * 32767.0) as i16;
        let ri = (r.clamp(-1.0, 1.0) * 32767.0) as i16;
        if ch == 1 {
            frame[0] = ((li as i32 + ri as i32) / 2) as i16;
        } else {
            frame[0] = li;
            frame[1] = ri;
            for extra in frame.iter_mut().skip(2) {
                *extra = 0;
            }
        }
    }
}

fn fill_cue_u16(data: &mut [u16], channels: usize, cue_ring: &Arc<Mutex<VecDeque<(f32, f32)>>>) {
    let Ok(mut q) = cue_ring.try_lock() else {
        data.fill(u16::MAX / 2);
        return;
    };
    let ch = channels.max(1);
    for frame in data.chunks_mut(ch) {
        let (l, r) = q.pop_front().unwrap_or((0.0, 0.0));
        let lu = ((l.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16;
        let ru = ((r.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16;
        if ch == 1 {
            frame[0] = ((lu as u32 + ru as u32) / 2) as u16;
        } else {
            frame[0] = lu;
            frame[1] = ru;
            for extra in frame.iter_mut().skip(2) {
                *extra = u16::MAX / 2;
            }
        }
    }
}

struct Room2PlaybackState {
    track: Option<Arc<DecodedAudio>>,
    pos_sec: f64,
    playing: bool,
    finished: bool,
    volume: f32,
    out_sample_rate: u32,
}

impl Default for Room2PlaybackState {
    fn default() -> Self {
        Self {
            track: None,
            pos_sec: 0.0,
            playing: false,
            finished: false,
            volume: 0.85,
            out_sample_rate: 44_100,
        }
    }
}

fn next_room2_frame(st: &mut Room2PlaybackState) -> (f32, f32) {
    if !st.playing {
        return (0.0, 0.0);
    }
    let Some(ref audio) = st.track else {
        return (0.0, 0.0);
    };
    if st.pos_sec >= audio.duration_seconds || audio.left.is_empty() {
        st.playing = false;
        st.finished = true;
        return (0.0, 0.0);
    }
    let (l, r) = sample_varispeed(audio, st.pos_sec);
    st.pos_sec += 1.0 / st.out_sample_rate.max(8_000) as f64;
    if st.pos_sec >= audio.duration_seconds {
        st.playing = false;
        st.finished = true;
    }
    (l * st.volume, r * st.volume)
}

/// Independent secondary audio player for Two-Room setups (Room 2 prepared autoplay).
pub struct Room2AudioOutput {
    stream: Option<Stream>,
    device_name: Option<String>,
    state: Arc<Mutex<Room2PlaybackState>>,
}

impl Default for Room2AudioOutput {
    fn default() -> Self {
        Self::new()
    }
}

impl Room2AudioOutput {
    pub fn new() -> Self {
        Self {
            stream: None,
            device_name: None,
            state: Arc::new(Mutex::new(Room2PlaybackState::default())),
        }
    }

    pub fn device_name(&self) -> Option<&str> {
        self.device_name.as_deref()
    }

    pub fn set_device(&mut self, device_name: Option<&str>) -> Result<String, String> {
        self.stream = None;
        self.device_name = None;

        let Some(target_name) = device_name.filter(|s| !s.trim().is_empty()) else {
            return Ok("Room 2 audio output disabled".to_string());
        };

        let host = sound_host();
        let devices = host
            .output_devices()
            .map_err(|e| format!("Failed to enumerate output devices: {e}"))?;
        let Some(device) = devices
            .into_iter()
            .find(|d| d.name().ok().as_deref() == Some(target_name))
        else {
            return Err(format!("Room 2 output device not found: {target_name}"));
        };

        let supported = device
            .default_output_config()
            .map_err(|e| format!("Room 2 audio config error: {e}"))?;
        let channels = supported.channels() as usize;
        let sample_format = supported.sample_format();
        let out_sr = supported.sample_rate().0;
        let config: cpal::StreamConfig = supported.into();

        if let Ok(mut guard) = self.state.lock() {
            guard.out_sample_rate = out_sr;
        }
        let state = Arc::clone(&self.state);
        let err_fn = |err| {
            eprintln!("[djcraft-audio] Room 2 stream error: {err}");
        };

        let stream = match sample_format {
            SampleFormat::F32 => device.build_output_stream(
                &config,
                move |data: &mut [f32], _| {
                    let ch = channels.max(1);
                    let Ok(mut st) = state.try_lock() else {
                        data.fill(0.0);
                        return;
                    };
                    for frame in data.chunks_mut(ch) {
                        let (l, r) = next_room2_frame(&mut st);
                        if ch == 1 {
                            frame[0] = (l + r) * 0.5;
                        } else {
                            frame[0] = l;
                            frame[1] = r;
                            for extra in frame.iter_mut().skip(2) {
                                *extra = 0.0;
                            }
                        }
                    }
                },
                err_fn,
                None,
            ),
            SampleFormat::I16 => device.build_output_stream(
                &config,
                move |data: &mut [i16], _| {
                    let ch = channels.max(1);
                    let Ok(mut st) = state.try_lock() else {
                        data.fill(0);
                        return;
                    };
                    for frame in data.chunks_mut(ch) {
                        let (l, r) = next_room2_frame(&mut st);
                        let li = (l.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                        let ri = (r.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                        if ch == 1 {
                            frame[0] = ((li as i32 + ri as i32) / 2) as i16;
                        } else {
                            frame[0] = li;
                            frame[1] = ri;
                            for extra in frame.iter_mut().skip(2) {
                                *extra = 0;
                            }
                        }
                    }
                },
                err_fn,
                None,
            ),
            SampleFormat::U16 => device.build_output_stream(
                &config,
                move |data: &mut [u16], _| {
                    let ch = channels.max(1);
                    let Ok(mut st) = state.try_lock() else {
                        data.fill(u16::MAX / 2);
                        return;
                    };
                    for frame in data.chunks_mut(ch) {
                        let (l, r) = next_room2_frame(&mut st);
                        let lu = ((l.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16;
                        let ru = ((r.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16;
                        if ch == 1 {
                            frame[0] = ((lu as u32 + ru as u32) / 2) as u16;
                        } else {
                            frame[0] = lu;
                            frame[1] = ru;
                            for extra in frame.iter_mut().skip(2) {
                                *extra = u16::MAX / 2;
                            }
                        }
                    }
                },
                err_fn,
                None,
            ),
            other => return Err(format!("Unsupported Room 2 sample format: {other:?}")),
        }
        .map_err(|e| format!("Failed to build Room 2 stream: {e}"))?;

        stream
            .play()
            .map_err(|e| format!("Failed to start Room 2 stream: {e}"))?;

        self.stream = Some(stream);
        self.device_name = Some(target_name.to_string());
        Ok(format!("Room 2 autoplay routed to {target_name}"))
    }

    pub fn load_and_play(&mut self, audio: Arc<DecodedAudio>) {
        if let Ok(mut st) = self.state.lock() {
            st.track = Some(audio);
            st.pos_sec = 0.0;
            st.finished = false;
            st.playing = true;
        }
    }

    pub fn set_playing(&mut self, playing: bool) {
        if let Ok(mut st) = self.state.lock() {
            st.playing = playing;
        }
    }

    pub fn stop(&mut self) {
        if let Ok(mut st) = self.state.lock() {
            st.playing = false;
            st.pos_sec = 0.0;
            st.finished = false;
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        if let Ok(mut st) = self.state.lock() {
            st.volume = volume.clamp(0.0, 1.0);
        }
    }

    pub fn snapshot(&self) -> (bool, bool, f64, f64) {
        if let Ok(st) = self.state.lock() {
            let dur = st.track.as_ref().map_or(0.0, |t| t.duration_seconds);
            (st.playing, st.finished, st.pos_sec, dur)
        } else {
            (false, false, 0.0, 0.0)
        }
    }
}

#[cfg(test)]
mod mix_fix_tests {
    use super::*;

    #[test]
    fn crossfader_curves_and_hamster_reverse_behave_accurately() {
        let (a_cut, b_cut) =
            AudioEngine::crossfader_gains_curved(-0.5, crate::CrossfaderCurve::ScratchCut, false);
        assert!((a_cut - 1.0).abs() < 1e-6 && (b_cut - 1.0).abs() < 1e-6);

        let (a_rev, b_rev) =
            AudioEngine::crossfader_gains_curved(-1.0, crate::CrossfaderCurve::Linear, true);
        assert!(a_rev < 1e-6 && (b_rev - 1.0).abs() < 1e-6);
    }

    #[test]
    fn aux_return_udp_receives_djfx_stereo_pcm_packet() {
        let mut tap = AuxReturnTap::bind(0).expect("bind ephemeral aux return");
        let port = tap.local_port();
        let tx = std::net::UdpSocket::bind("127.0.0.1:0").expect("tx sock");
        let mut pkt = vec![0u8; 8 + 4 * 8];
        pkt[0..4].copy_from_slice(b"DJFX");
        pkt[4..8].copy_from_slice(&1u32.to_le_bytes());
        pkt[8..12].copy_from_slice(&0.5_f32.to_le_bytes());
        pkt[12..16].copy_from_slice(&(-0.25_f32).to_le_bytes());
        tx.send_to(&pkt, ("127.0.0.1", port)).expect("send djfx");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let (l, r) = tap.poll_and_pop();
        assert!((l - 0.5).abs() < 1e-5 && (r + 0.25).abs() < 1e-5);
        assert_eq!(tap.packet_count(), 1);
    }
    use crate::dsp::DecodedAudio;
    use crate::fx::{FxKind, FxSlotParams, FxStemScope, FxTarget, FxUnitParams};
    use crate::TrackMeta;

    fn sine_deck(scope: FxStemScope, enabled: bool) -> LiveMixState {
        let mut guard = LiveMixState::new(44100);
        let n = 4096;
        let left: Vec<f32> = (0..n)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 44100.0).sin() * 0.4)
            .collect();
        let right = left.clone();
        guard.decoded[0] = Some(Arc::new(DecodedAudio {
            sample_rate: 44100,
            left,
            right,
            duration_seconds: n as f64 / 44100.0,
        }));
        guard.decks[0].is_playing = true;
        guard.decks[0].volume_fader = 1.0;
        guard.decks[0].loaded_track = Some(TrackMeta {
            title: "sine".to_string(),
            artist: "test".to_string(),
            bpm: 120.0,
            musical_key: "8A".to_string(),
            duration_seconds: 1.0,
        });
        guard.master_volume = 1.0;
        guard.fx_params[0] = FxUnitParams {
            enabled,
            target: FxTarget::DeckA,
            stem_scope: scope,
            beats: 0.5,
            wet_dry: 1.0,
            slots: [
                FxSlotParams {
                    kind: FxKind::Bitcrusher,
                    enabled: true,
                    depth: 1.0,
                },
                FxSlotParams::default(),
                FxSlotParams::default(),
            ],
        };
        guard
    }

    /// A mix wired the way `AudioOutput::start_default` wires it, without a device.
    fn queued_mix() -> (Sender<MixCmd>, Receiver<Trash>, LiveMixState) {
        let (tx, rx) = mpsc::channel();
        let (trash_tx, trash_rx) = mpsc::sync_channel(TRASH_CAPACITY);
        let mut guard = LiveMixState::new(44100);
        guard.cmd_rx = Some(rx);
        guard.trash_tx = Some(trash_tx);
        (tx, trash_rx, guard)
    }

    fn silence(frames: usize) -> Arc<DecodedAudio> {
        Arc::new(DecodedAudio {
            sample_rate: 44100,
            left: vec![0.0; frames],
            right: vec![0.0; frames],
            duration_seconds: frames as f64 / 44100.0,
        })
    }

    #[test]
    fn queued_sync_applies_mixer_state_and_seeks_on_a_new_seek_gen() {
        let (tx, trash, mut guard) = queued_mix();
        let mut decks = Box::new(guard.decks.clone());
        decks[0].position_seconds = 42.0;
        decks[0].seek_gen = guard.decks[0].seek_gen.wrapping_add(1);
        tx.send(MixCmd::Sync {
            decks,
            crossfader: -0.5,
            master_volume: 0.6,
            muted: true,
            out_sample_rate: 48000,
        })
        .unwrap();
        drain_mix_queue(&mut guard);
        assert_eq!(guard.crossfader, -0.5);
        assert_eq!(guard.master_volume, 0.6);
        assert!(guard.muted);
        assert_eq!(guard.play_times[0], 42.0);
        assert_eq!(guard.play_times[1], 0.0, "decks without a seek stay put");
        assert!(
            matches!(trash.try_recv(), Ok(Trash::Decks(_))),
            "the replaced deck state goes back to the UI thread"
        );
    }

    #[test]
    fn replaced_deck_audio_is_handed_back_instead_of_freed_on_the_audio_thread() {
        let (tx, trash, mut guard) = queued_mix();
        let first = silence(1024);
        let second = silence(2048);
        for audio in [&first, &second] {
            tx.send(MixCmd::SetDeckAudio {
                deck_idx: 1,
                audio: Some(Arc::clone(audio)),
                wsola: Some(Box::new(WsolaDeckState::new(audio.sample_rate))),
            })
            .unwrap();
        }
        drain_mix_queue(&mut guard);
        assert!(Arc::ptr_eq(guard.decoded[1].as_ref().unwrap(), &second));
        let mut returned_audio = 0;
        while let Ok(item) = trash.try_recv() {
            if let Trash::Audio(old) = item {
                assert!(Arc::ptr_eq(&old, &first));
                returned_audio += 1;
            }
        }
        assert_eq!(returned_audio, 1);
        assert_eq!(
            Arc::strong_count(&first),
            1,
            "freed once the UI emptied the trash"
        );
    }

    #[test]
    fn a_full_trash_queue_never_blocks_the_audio_side() {
        let (tx, _trash, mut guard) = queued_mix();
        for _ in 0..(TRASH_CAPACITY + 50) {
            tx.send(MixCmd::SetFxUnits(Box::new(guard.fx_params.clone())))
                .unwrap();
        }
        drain_mix_queue(&mut guard);
        assert!(guard.cmd_rx.as_ref().unwrap().try_recv().is_err());
    }

    #[test]
    fn readback_publishes_pads_and_sequencer_without_the_mix_lock() {
        let (tx, _trash, mut guard) = queued_mix();
        let readback = Arc::clone(&guard.readback);
        tx.send(MixCmd::Trigger { bank: 0, slot: 2 }).unwrap();
        tx.send(MixCmd::SeqSetEnabled(true)).unwrap();
        drain_mix_queue(&mut guard);
        publish_readback(&guard);
        let rb = *readback.lock().unwrap();
        assert!(rb.sampler_active[0][2]);
        assert!(rb.seq_enabled);

        // While the UI is reading, the audio side skips the publish instead of waiting.
        let held = readback.lock().unwrap();
        tx.send(MixCmd::SeqSetEnabled(false)).unwrap();
        drain_mix_queue(&mut guard);
        publish_readback(&guard);
        assert!(held.seq_enabled, "no update while the reader holds it");
        drop(held);
        publish_readback(&guard);
        assert!(!readback.lock().unwrap().seq_enabled);
    }

    /// End to end on the real output device: UI call -> command queue -> audio callback ->
    /// read-back snapshot. Silent (sampler volume 0). Run with `cargo test -- --ignored`.
    #[test]
    #[ignore = "opens the default audio output device"]
    fn pad_hit_round_trips_through_the_running_output() {
        let out = AudioOutput::start_default();
        out.set_sampler_master_volume(0.0);
        out.trigger_sample(0, 2);
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut seen = false;
        while Instant::now() < deadline && !seen {
            seen = out.sampler_active_mask(0)[2];
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(
            seen,
            "pad never showed as active (stream active: {})",
            out.active
        );
        assert_eq!(out.dropout_count(), 0);
    }

    #[test]
    fn wanted_buffer_size_is_kept_inside_what_the_device_supports() {
        let range = cpal::SupportedBufferSize::Range {
            min: 144,
            max: 4096,
        };
        assert_eq!(clamp_buffer_frames(64, &range), 144);
        assert_eq!(clamp_buffer_frames(512, &range), 512);
        assert_eq!(clamp_buffer_frames(8192, &range), 4096);
        assert_eq!(
            clamp_buffer_frames(256, &cpal::SupportedBufferSize::Unknown),
            256
        );
    }

    /// Switches the real master output to a fixed buffer and back while a pad plays (silent).
    /// Run with `cargo test -- --ignored`.
    #[test]
    #[ignore = "opens the default audio output device"]
    fn master_reopens_with_a_fixed_buffer_and_keeps_the_mix() {
        let mut out = AudioOutput::start_default();
        assert!(out.active, "no output device: {:?}", out.error);
        out.set_sampler_master_volume(0.0);
        out.set_sample_slot_config(0, 2, SamplePlayMode::Loop, 1.0);

        let msg = out
            .reopen_master(OutputOptions {
                device: None,
                buffer_frames: Some(512),
            })
            .expect("reopen with a fixed buffer");
        assert!(out.active);
        assert!(
            out.buffer_frames.is_some() || out.note.is_some(),
            "either the fixed buffer is in use or the fallback is reported: {msg}"
        );

        // The mix state survived the switch: a command sent now is applied by the new stream.
        out.trigger_sample(0, 2);
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut seen = false;
        while Instant::now() < deadline && !seen {
            seen = out.sampler_active_mask(0)[2];
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(seen, "pad never showed as active on the reopened stream");

        let missing = out.reopen_master(OutputOptions {
            device: Some("No Such Device 9000".to_string()),
            buffer_frames: None,
        });
        assert!(
            missing.is_ok(),
            "a missing device falls back to the default"
        );
        assert!(out.note.as_deref().unwrap_or("").contains("not connected"));
        assert!(out.active);
    }

    fn master_frames(guard: &mut LiveMixState, n: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let ((l, _), _) = next_dual_bus_frame(guard, 1.0 / 44100.0);
            out.push(l);
        }
        out
    }

    #[test]
    fn vocals_scope_without_stems_stays_dry() {
        let dry = master_frames(&mut sine_deck(FxStemScope::FullDeck, false), 300);
        let vocals = master_frames(&mut sine_deck(FxStemScope::VocalsOnly, true), 300);
        let full = master_frames(&mut sine_deck(FxStemScope::FullDeck, true), 300);
        let max_abs = |a: &[f32], b: &[f32]| -> f32 {
            a.iter()
                .zip(b)
                .map(|(x, y)| (x - y).abs())
                .fold(0.0, f32::max)
        };
        let dry_vs_vocals = max_abs(&dry, &vocals);
        let dry_vs_full = max_abs(&dry, &full);
        assert!(
            dry_vs_vocals < 1e-5,
            "Vocals scope without stems must match the dry deck, diff={dry_vs_vocals}"
        );
        assert!(
            dry_vs_full > 0.02,
            "Full-deck bitcrusher must change the mix, diff={dry_vs_full}"
        );
    }

    #[test]
    fn sampler_reaches_cue_bus_when_master_is_down() {
        let mut guard = LiveMixState::new(44100);
        guard.master_volume = 0.0;
        guard.cue_volume = 1.0;
        guard.cue_mix = 0.0;
        guard.sampler.trigger(0, 0);
        let mut master = 0.0_f32;
        let mut cue = 0.0_f32;
        for _ in 0..3000 {
            let ((ml, mr), (cl, cr)) = next_dual_bus_frame(&mut guard, 1.0 / 44100.0);
            master += ml.abs() + mr.abs();
            cue += cl.abs() + cr.abs();
        }
        assert!(
            master < 1e-4,
            "master fader down must silence the house, e={master}"
        );
        assert!(
            cue > 1.0,
            "full-CUE headphones must still hear the sampler, e={cue}"
        );
    }

    #[test]
    fn sampler_command_queue_applies_on_the_audio_side() {
        let (tx, rx) = mpsc::channel();
        let mut guard = LiveMixState::new(44100);
        guard.cmd_rx = Some(rx);
        guard.master_volume = 1.0;
        guard.cue_volume = 1.0;
        guard.cue_mix = 0.0;
        tx.send(MixCmd::Trigger { bank: 0, slot: 2 }).unwrap();
        let mut cue = 0.0_f32;
        for _ in 0..3000 {
            let (_, (cl, cr)) = next_dual_bus_frame(&mut guard, 1.0 / 44100.0);
            cue += cl.abs() + cr.abs();
        }
        assert!(cue > 1.0, "queued pad hit must reach the cue bus, e={cue}");
        assert!(guard.sampler.active_mask(0)[2]);
    }

    #[test]
    fn stem_crossfader_mode_isolates_vocals_while_keeping_drums_at_unity() {
        let sr = 44100;
        let len = 4096;
        let silent = DecodedAudio {
            sample_rate: sr,
            left: vec![0.0; len],
            right: vec![0.0; len],
            duration_seconds: len as f64 / sr as f64,
        };
        let tone = |freq: f32| DecodedAudio {
            sample_rate: sr,
            left: (0..len)
                .map(|i| (std::f32::consts::TAU * freq * i as f32 / sr as f32).sin() * 0.5)
                .collect(),
            right: (0..len)
                .map(|i| (std::f32::consts::TAU * freq * i as f32 / sr as f32).sin() * 0.5)
                .collect(),
            duration_seconds: len as f64 / sr as f64,
        };
        // Deck A has Drums only (no vocals). Push crossfader all the way to Deck B (+1.0).
        let stems_a = Arc::new(StemTrack::from_decoded_stems(&crate::dsp::DecodedStems {
            vocals: silent.clone(),
            drums: tone(120.0),
            bass: silent.clone(),
            other: silent,
        }));
        let mut guard = LiveMixState::new(sr);
        guard.master_volume = 1.0;
        guard.crossfader = 1.0; // full Deck B
        guard.decks[0].is_playing = true;
        guard.decks[0].loaded_track = Some(TrackMeta {
            title: "Stem Test".into(),
            artist: "Test".into(),
            bpm: 126.0,
            musical_key: "8A".into(),
            duration_seconds: 1.0,
        });
        guard.decoded_stems[0] = Some(stems_a);

        // In FullMix, Deck A is silenced when crossfader = +1.0
        guard.stem_xf_mode = crate::StemCrossfaderMode::FullMix;
        let mut full_energy = 0.0_f32;
        for _ in 0..512 {
            let ((l, r), _) = next_dual_bus_frame(&mut guard, 1.0 / sr as f64);
            full_energy += l.abs() + r.abs();
        }
        assert!(full_energy < 1e-3, "FullMix at +1.0 must silence Deck A");

        // In VocalsOnly, Deck A's Drums remain audible at full level even at crossfader = +1.0
        guard.play_times[0] = 0.0;
        guard.stem_xf_mode = crate::StemCrossfaderMode::VocalsOnly;
        let mut voc_mode_energy = 0.0_f32;
        for _ in 0..512 {
            let ((l, r), _) = next_dual_bus_frame(&mut guard, 1.0 / sr as f64);
            voc_mode_energy += l.abs() + r.abs();
        }
        assert!(
            voc_mode_energy > 20.0,
            "VocalsOnly must keep Deck A drums playing, energy={voc_mode_energy}"
        );
    }

    #[test]
    fn residual_mix_unity_is_bit_exact_and_zero_is_silence() {
        let raw_l = [0.31_f32, -0.12, 0.07, 0.205];
        let raw_r = [-0.29_f32, 0.11, 0.013, -0.4];
        // The original is NOT the stem sum: it holds a residual no stem has.
        let orig = (0.4417_f32, -0.6031_f32);
        let unity = residual_mix(orig, (&raw_l, &raw_r), (&raw_l, &raw_r), &[1.0; 4], 1.0);
        assert_eq!(
            unity, orig,
            "all gains 1, no stem FX: must be the original, bit-exact"
        );
        let zero = residual_mix(orig, (&raw_l, &raw_r), (&raw_l, &raw_r), &[0.0; 4], 1.0);
        assert!(
            zero.0.abs() < 1e-6 && zero.1.abs() < 1e-6,
            "all gains 0 must be silence: {zero:?}"
        );
        let faded = residual_mix(orig, (&raw_l, &raw_r), (&raw_l, &raw_r), &[0.0; 4], 0.0);
        assert_eq!(faded, orig, "amt 0 must be the original");
    }

    fn tone_buf(sr: u32, len: usize, freq: f32, amp: f32) -> Vec<f32> {
        (0..len)
            .map(|i| (std::f32::consts::TAU * freq * i as f32 / sr as f32).sin() * amp)
            .collect()
    }

    /// Deck A playing a 44.1 kHz original of `drums + vocals + residual`.
    fn stem_test_guard(with_stems: Option<Arc<StemTrack>>, vocals_gain: f64) -> LiveMixState {
        let sr = 44100;
        let len = 2 * STEM_CHUNK_FRAMES;
        let drums = tone_buf(sr, len, 110.0, 0.4);
        let vocals = tone_buf(sr, len, 880.0, 0.3);
        let residual = tone_buf(sr, len, 3001.0, 0.01);
        let orig: Vec<f32> = (0..len)
            .map(|i| drums[i] + vocals[i] + residual[i])
            .collect();
        let mut guard = LiveMixState::new(sr);
        guard.master_volume = 1.0;
        guard.crossfader = -1.0; // full Deck A
        guard.decks[0].is_playing = true;
        guard.decks[0].volume_fader = 1.0;
        guard.decks[0].stem_vocals_gain = vocals_gain;
        guard.decks[0].loaded_track = Some(TrackMeta {
            title: "Residual".into(),
            artist: "Test".into(),
            bpm: 126.0,
            musical_key: "8A".into(),
            duration_seconds: len as f64 / sr as f64,
        });
        guard.decoded[0] = Some(Arc::new(DecodedAudio {
            sample_rate: sr,
            left: orig.clone(),
            right: orig,
            duration_seconds: len as f64 / sr as f64,
        }));
        guard.decoded_stems[0] = with_stems;
        guard
    }

    fn stem_tones() -> [(Vec<f32>, Vec<f32>); 4] {
        let len = 2 * STEM_CHUNK_FRAMES;
        let z = vec![0.0; len];
        let d = tone_buf(44100, len, 110.0, 0.4);
        let v = tone_buf(44100, len, 880.0, 0.3);
        [
            (d.clone(), d),
            (z.clone(), z.clone()),
            (z.clone(), z),
            (v.clone(), v),
        ]
    }

    #[test]
    fn missing_stem_chunks_play_the_original_exactly() {
        // Only chunk 0 is separated; start playback inside chunk 1.
        let full = StemTrack::from_planar("t", &stem_tones());
        let partial = StemTrack::new(full.frames, "t");
        if let Some(c) = full.chunk(0) {
            partial.set_stem_chunk(
                0,
                crate::stem_track::StemChunk {
                    data: c.data.clone(),
                    scale: c.scale,
                },
            );
        }
        let start = (STEM_CHUNK_FRAMES + 1000) as f64 / 44100.0;
        let mut with = stem_test_guard(Some(Arc::new(partial)), 0.0);
        let mut without = stem_test_guard(None, 0.0);
        with.play_times[0] = start;
        without.play_times[0] = start;
        for n in 0..2000 {
            let a = next_dual_bus_frame(&mut with, 1.0 / 44100.0).0;
            let b = next_dual_bus_frame(&mut without, 1.0 / 44100.0).0;
            assert_eq!(a, b, "frame {n}: unseparated region must play the original");
        }
    }

    #[test]
    fn vocal_gain_zero_removes_the_vocal_stem() {
        let stems = Arc::new(StemTrack::from_planar("t", &stem_tones()));
        let mut guard = stem_test_guard(Some(stems), 0.0);
        // Let the stem fade complete (1024 samples), then measure 880 Hz against 110 Hz.
        for _ in 0..2048 {
            next_dual_bus_frame(&mut guard, 1.0 / 44100.0);
        }
        let n = 8820; // 0.2 s
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(next_dual_bus_frame(&mut guard, 1.0 / 44100.0).0 .0);
        }
        let start = 2048.0;
        let mag = |freq: f32| -> f32 {
            let (mut re, mut im) = (0.0_f32, 0.0_f32);
            for (j, x) in out.iter().enumerate() {
                let ph = std::f32::consts::TAU * freq * (start + j as f32) / 44100.0;
                re += x * ph.cos();
                im += x * ph.sin();
            }
            (re * re + im * im).sqrt() / n as f32
        };
        let vocal = mag(880.0);
        let drums = mag(110.0);
        assert!(drums > 0.1, "drums must stay, |110 Hz|={drums}");
        assert!(
            vocal < 0.01 * drums,
            "vocal must be gone: |880 Hz|={vocal}, |110 Hz|={drums}"
        );
    }
}
