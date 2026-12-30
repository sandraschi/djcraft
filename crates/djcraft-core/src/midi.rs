#![forbid(unsafe_code)]
//! Pure-Rust Hardware DJ Controller Engine (`midir` + MIDI Learn + Pro Profiles).
//!
//! Includes built-in mappings for:
//! - Rane Twelve MKII (motorized 12" deck controller, selectable Deck 1-4 channels)
//! - Rane Seventy-Two MKII (2-channel battle mixer: MAG FOUR crossfader, EQ, 8 RGB pads/side)
//! - Pioneer DDJ-FLX4 / DDJ-400
//! - Hercules DJControl
//!
//! Plus live in-app MIDI Learn persisted to `%LOCALAPPDATA%\djcraft\midi_learn.json`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use djcraft_audio::DeckId;
use midir::{Ignore, MidiInput, MidiInputConnection};
use serde::{Deserialize, Serialize};

use crate::midi_ready::{midi_answers, NO_ANSWER};
use crate::{Command, DjError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControllerProfileId {
    RaneTwelveMk2,
    RaneSeventyTwoMk2,
    PioneerDdjFlx4,
    PioneerDdjFlx10,
    AlphaThetaXdjAz,
    TraktorKontrolS4Mk3,
    HerculesDjControl,
    DenonSc6000,
    NumarkMixtrackProFx,
    AllenHeathXoneK2,
    ReloopReady,
    CustomLearn,
}

impl ControllerProfileId {
    pub const ALL: [Self; 12] = [
        Self::RaneTwelveMk2,
        Self::RaneSeventyTwoMk2,
        Self::PioneerDdjFlx4,
        Self::PioneerDdjFlx10,
        Self::AlphaThetaXdjAz,
        Self::TraktorKontrolS4Mk3,
        Self::HerculesDjControl,
        Self::DenonSc6000,
        Self::NumarkMixtrackProFx,
        Self::AllenHeathXoneK2,
        Self::ReloopReady,
        Self::CustomLearn,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::RaneTwelveMk2 => "Rane Twelve MKII (Motorized Deck)",
            Self::RaneSeventyTwoMk2 => "Rane Seventy-Two MKII (Battle Mixer)",
            Self::PioneerDdjFlx4 => "Pioneer DDJ-FLX4 / DDJ-400",
            Self::PioneerDdjFlx10 => "Pioneer DDJ-FLX10 (4-Deck Stems)",
            Self::AlphaThetaXdjAz => "AlphaTheta XDJ-AZ (4-Deck Club)",
            Self::TraktorKontrolS4Mk3 => "NI Traktor Kontrol S4 MK3",
            Self::HerculesDjControl => "Hercules DJControl",
            Self::DenonSc6000 => "Denon DJ SC6000 / Prime",
            Self::NumarkMixtrackProFx => "Numark Mixtrack Pro FX",
            Self::AllenHeathXoneK2 => "Allen & Heath Xone:K2",
            Self::ReloopReady => "Reloop Ready",
            Self::CustomLearn => "Custom MIDI Learn",
        }
    }

    pub fn auto_detect_from_port_name(port_name: &str) -> Self {
        let lc = port_name.to_lowercase();
        if lc.contains("twelve") || lc.contains("rane 12") {
            Self::RaneTwelveMk2
        } else if lc.contains("seventy-two") || lc.contains("seventy two") || lc.contains("rane 72")
        {
            Self::RaneSeventyTwoMk2
        } else if lc.contains("flx10") || lc.contains("flx-10") {
            Self::PioneerDdjFlx10
        } else if lc.contains("xdj-az") || lc.contains("alphatheta") {
            Self::AlphaThetaXdjAz
        } else if lc.contains("kontrol s4") || lc.contains("traktor") {
            Self::TraktorKontrolS4Mk3
        } else if lc.contains("ddj") || lc.contains("pioneer") || lc.contains("flx4") {
            Self::PioneerDdjFlx4
        } else if lc.contains("hercules") || lc.contains("djcontrol") {
            Self::HerculesDjControl
        } else if lc.contains("denon") || lc.contains("sc6000") || lc.contains("prime") {
            Self::DenonSc6000
        } else if lc.contains("numark") || lc.contains("mixtrack") {
            Self::NumarkMixtrackProFx
        } else if lc.contains("xone") || lc.contains("allen") {
            Self::AllenHeathXoneK2
        } else if lc.contains("reloop") || lc.contains("ready") {
            Self::ReloopReady
        } else {
            Self::CustomLearn
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MidiMsgKind {
    NoteOn,
    ControlChange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MidiBindingKey {
    pub kind: MidiMsgKind,
    pub channel: u8, // 0..=15
    pub number: u8,  // note or CC 0..=127
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MidiTargetAction {
    PlayPause(DeckId),
    CueReturn(DeckId),
    HotCue(DeckId, u8),
    DeckVolume(DeckId),
    DeckPitch(DeckId),
    DeckEqLow(DeckId),
    DeckEqMid(DeckId),
    DeckEqHigh(DeckId),
    Crossfader,
    MasterVolume,
    AutoSync,
    PhaseSync,
    ToggleKeylock(DeckId),
}

impl MidiTargetAction {
    pub const LEARNABLE: [Self; 14] = [
        Self::PlayPause(DeckId::DeckA),
        Self::PlayPause(DeckId::DeckB),
        Self::CueReturn(DeckId::DeckA),
        Self::CueReturn(DeckId::DeckB),
        Self::DeckVolume(DeckId::DeckA),
        Self::DeckVolume(DeckId::DeckB),
        Self::DeckPitch(DeckId::DeckA),
        Self::DeckPitch(DeckId::DeckB),
        Self::DeckEqLow(DeckId::DeckA),
        Self::DeckEqLow(DeckId::DeckB),
        Self::Crossfader,
        Self::MasterVolume,
        Self::AutoSync,
        Self::PhaseSync,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::PlayPause(DeckId::DeckA) => "Deck A Play/Pause",
            Self::PlayPause(DeckId::DeckB) => "Deck B Play/Pause",
            Self::PlayPause(DeckId::DeckC) => "Deck C Play/Pause",
            Self::PlayPause(DeckId::DeckD) => "Deck D Play/Pause",
            Self::CueReturn(DeckId::DeckA) => "Deck A Cue",
            Self::CueReturn(DeckId::DeckB) => "Deck B Cue",
            Self::CueReturn(DeckId::DeckC) => "Deck C Cue",
            Self::CueReturn(DeckId::DeckD) => "Deck D Cue",
            Self::HotCue(DeckId::DeckA, _) => "Deck A Hot Cue",
            Self::HotCue(DeckId::DeckB, _) => "Deck B Hot Cue",
            Self::HotCue(DeckId::DeckC, _) => "Deck C Hot Cue",
            Self::HotCue(DeckId::DeckD, _) => "Deck D Hot Cue",
            Self::DeckVolume(DeckId::DeckA) => "Deck A Volume Fader",
            Self::DeckVolume(DeckId::DeckB) => "Deck B Volume Fader",
            Self::DeckVolume(DeckId::DeckC) => "Deck C Volume Fader",
            Self::DeckVolume(DeckId::DeckD) => "Deck D Volume Fader",
            Self::DeckPitch(DeckId::DeckA) => "Deck A Tempo/Pitch",
            Self::DeckPitch(DeckId::DeckB) => "Deck B Tempo/Pitch",
            Self::DeckPitch(DeckId::DeckC) => "Deck C Tempo/Pitch",
            Self::DeckPitch(DeckId::DeckD) => "Deck D Tempo/Pitch",
            Self::DeckEqLow(DeckId::DeckA) => "Deck A EQ Low",
            Self::DeckEqLow(DeckId::DeckB) => "Deck B EQ Low",
            Self::DeckEqLow(_) => "Deck EQ Low",
            Self::DeckEqMid(_) => "Deck EQ Mid",
            Self::DeckEqHigh(_) => "Deck EQ High",
            Self::Crossfader => "Master Crossfader",
            Self::MasterVolume => "Master Loudness",
            Self::AutoSync => "Auto-Sync BPM",
            Self::PhaseSync => "Phase Sync",
            Self::ToggleKeylock(_) => "Toggle Keylock",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MidiMappingRule {
    pub key: MidiBindingKey,
    pub action: MidiTargetAction,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RawMidiEvent {
    pub kind: MidiMsgKind,
    pub channel: u8,
    pub number: u8,
    pub value: u8,
}

/// Parse a standard 3-byte MIDI Note-On or Control-Change message.
pub fn parse_raw_midi(msg: &[u8]) -> Option<RawMidiEvent> {
    if msg.len() < 3 {
        return None;
    }
    let status = msg[0] & 0xF0;
    let channel = msg[0] & 0x0F;
    let number = msg[1] & 0x7F;
    let value = msg[2] & 0x7F;
    match status {
        0x90 if value > 0 => Some(RawMidiEvent {
            kind: MidiMsgKind::NoteOn,
            channel,
            number,
            value,
        }),
        0xB0 => Some(RawMidiEvent {
            kind: MidiMsgKind::ControlChange,
            channel,
            number,
            value,
        }),
        _ => None,
    }
}

/// Build the default mapping table for a hardware controller profile.
pub fn builtin_profile_rules(profile: ControllerProfileId) -> Vec<MidiMappingRule> {
    let mut rules = Vec::new();
    match profile {
        ControllerProfileId::RaneTwelveMk2 => {
            // Rane Twelve MKII front-panel deck select transmits on MIDI channels 1..4 (0..3)
            for (ch, deck) in [
                (0u8, DeckId::DeckA),
                (1u8, DeckId::DeckB),
                (2u8, DeckId::DeckC),
                (3u8, DeckId::DeckD),
            ] {
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::NoteOn,
                        channel: ch,
                        number: 0x00, // Start/Stop button
                    },
                    action: MidiTargetAction::PlayPause(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::NoteOn,
                        channel: ch,
                        number: 0x09, // Cue / Instant Doubles
                    },
                    action: MidiTargetAction::CueReturn(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x09, // Pitch fader MSB
                    },
                    action: MidiTargetAction::DeckPitch(deck),
                });
                for slot in 0u8..4 {
                    rules.push(MidiMappingRule {
                        key: MidiBindingKey {
                            kind: MidiMsgKind::NoteOn,
                            channel: ch,
                            number: 0x01 + slot, // Touch-strip Hot Cues 1-4
                        },
                        action: MidiTargetAction::HotCue(deck, slot),
                    });
                }
            }
        }
        ControllerProfileId::RaneSeventyTwoMk2 => {
            // Rane Seventy-Two MKII 2-channel battle mixer
            rules.push(MidiMappingRule {
                key: MidiBindingKey {
                    kind: MidiMsgKind::ControlChange,
                    channel: 0,
                    number: 0x0B, // MAG FOUR Crossfader
                },
                action: MidiTargetAction::Crossfader,
            });
            rules.push(MidiMappingRule {
                key: MidiBindingKey {
                    kind: MidiMsgKind::ControlChange,
                    channel: 15,
                    number: 0x07, // Master Level
                },
                action: MidiTargetAction::MasterVolume,
            });
            for (ch, pad_ch, deck) in [(0u8, 5u8, DeckId::DeckA), (1u8, 6u8, DeckId::DeckB)] {
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x07, // Channel Volume Fader
                    },
                    action: MidiTargetAction::DeckVolume(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x10, // EQ High
                    },
                    action: MidiTargetAction::DeckEqHigh(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x11, // EQ Mid
                    },
                    action: MidiTargetAction::DeckEqMid(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x12, // EQ Low
                    },
                    action: MidiTargetAction::DeckEqLow(deck),
                });
                for slot in 0u8..4 {
                    rules.push(MidiMappingRule {
                        key: MidiBindingKey {
                            kind: MidiMsgKind::NoteOn,
                            channel: pad_ch,
                            number: 0x24 + slot, // MPC RGB Performance Pads 1-4
                        },
                        action: MidiTargetAction::HotCue(deck, slot),
                    });
                }
            }
        }
        ControllerProfileId::PioneerDdjFlx4 => {
            rules.push(MidiMappingRule {
                key: MidiBindingKey {
                    kind: MidiMsgKind::ControlChange,
                    channel: 6,
                    number: 0x1F,
                },
                action: MidiTargetAction::Crossfader,
            });
            for (ch, deck) in [(0u8, DeckId::DeckA), (1u8, DeckId::DeckB)] {
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::NoteOn,
                        channel: ch,
                        number: 0x0B,
                    },
                    action: MidiTargetAction::PlayPause(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::NoteOn,
                        channel: ch,
                        number: 0x0C,
                    },
                    action: MidiTargetAction::CueReturn(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x13,
                    },
                    action: MidiTargetAction::DeckVolume(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x00,
                    },
                    action: MidiTargetAction::DeckPitch(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x07,
                    },
                    action: MidiTargetAction::DeckEqHigh(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x0B,
                    },
                    action: MidiTargetAction::DeckEqMid(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x0F,
                    },
                    action: MidiTargetAction::DeckEqLow(deck),
                });
            }
        }
        ControllerProfileId::HerculesDjControl => {
            rules.push(MidiMappingRule {
                key: MidiBindingKey {
                    kind: MidiMsgKind::ControlChange,
                    channel: 0,
                    number: 0x36,
                },
                action: MidiTargetAction::Crossfader,
            });
            for (ch, deck) in [(1u8, DeckId::DeckA), (2u8, DeckId::DeckB)] {
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::NoteOn,
                        channel: ch,
                        number: 0x07,
                    },
                    action: MidiTargetAction::PlayPause(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::NoteOn,
                        channel: ch,
                        number: 0x06,
                    },
                    action: MidiTargetAction::CueReturn(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x00,
                    },
                    action: MidiTargetAction::DeckVolume(deck),
                });
            }
        }
        ControllerProfileId::DenonSc6000 => {
            for (ch, deck) in [(0u8, DeckId::DeckA), (1u8, DeckId::DeckB)] {
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::NoteOn,
                        channel: ch,
                        number: 0x01,
                    },
                    action: MidiTargetAction::PlayPause(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::NoteOn,
                        channel: ch,
                        number: 0x02,
                    },
                    action: MidiTargetAction::CueReturn(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x09,
                    },
                    action: MidiTargetAction::DeckPitch(deck),
                });
                for slot in 0u8..4 {
                    rules.push(MidiMappingRule {
                        key: MidiBindingKey {
                            kind: MidiMsgKind::NoteOn,
                            channel: ch,
                            number: 0x10 + slot,
                        },
                        action: MidiTargetAction::HotCue(deck, slot),
                    });
                }
            }
        }
        ControllerProfileId::NumarkMixtrackProFx => {
            rules.push(MidiMappingRule {
                key: MidiBindingKey {
                    kind: MidiMsgKind::ControlChange,
                    channel: 15,
                    number: 0x08,
                },
                action: MidiTargetAction::Crossfader,
            });
            for (ch, deck) in [(0u8, DeckId::DeckA), (1u8, DeckId::DeckB)] {
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::NoteOn,
                        channel: ch,
                        number: 0x00,
                    },
                    action: MidiTargetAction::PlayPause(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::NoteOn,
                        channel: ch,
                        number: 0x01,
                    },
                    action: MidiTargetAction::CueReturn(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x1C,
                    },
                    action: MidiTargetAction::DeckVolume(deck),
                });
            }
        }
        ControllerProfileId::AllenHeathXoneK2 => {
            for (idx, deck) in [DeckId::DeckA, DeckId::DeckB].into_iter().enumerate() {
                let base_cc = (idx as u8) * 4;
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: 14,
                        number: 0x10 + base_cc,
                    },
                    action: MidiTargetAction::DeckVolume(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: 14,
                        number: 0x04 + base_cc,
                    },
                    action: MidiTargetAction::DeckEqHigh(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: 14,
                        number: 0x08 + base_cc,
                    },
                    action: MidiTargetAction::DeckEqMid(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: 14,
                        number: 0x0C + base_cc,
                    },
                    action: MidiTargetAction::DeckEqLow(deck),
                });
            }
        }
        ControllerProfileId::ReloopReady => {
            rules.push(MidiMappingRule {
                key: MidiBindingKey {
                    kind: MidiMsgKind::ControlChange,
                    channel: 6,
                    number: 0x08,
                },
                action: MidiTargetAction::Crossfader,
            });
            for (ch, deck) in [(0u8, DeckId::DeckA), (1u8, DeckId::DeckB)] {
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::NoteOn,
                        channel: ch,
                        number: 0x00,
                    },
                    action: MidiTargetAction::PlayPause(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::NoteOn,
                        channel: ch,
                        number: 0x01,
                    },
                    action: MidiTargetAction::CueReturn(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x1C,
                    },
                    action: MidiTargetAction::DeckVolume(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x09,
                    },
                    action: MidiTargetAction::DeckPitch(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x0A,
                    },
                    action: MidiTargetAction::DeckEqHigh(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x0B,
                    },
                    action: MidiTargetAction::DeckEqMid(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x0C,
                    },
                    action: MidiTargetAction::DeckEqLow(deck),
                });
                for slot in 0u8..4 {
                    rules.push(MidiMappingRule {
                        key: MidiBindingKey {
                            kind: MidiMsgKind::NoteOn,
                            channel: ch + 4,
                            number: 0x10 + slot,
                        },
                        action: MidiTargetAction::HotCue(deck, slot),
                    });
                }
            }
        }
        ControllerProfileId::PioneerDdjFlx10
        | ControllerProfileId::AlphaThetaXdjAz
        | ControllerProfileId::TraktorKontrolS4Mk3 => {
            // 4-deck club controller layout (Decks A/B/C/D transport, faders, 3-band EQ, 4 hot cues, crossfader)
            rules.push(MidiMappingRule {
                key: MidiBindingKey {
                    kind: MidiMsgKind::ControlChange,
                    channel: 6,
                    number: 0x1F,
                },
                action: MidiTargetAction::Crossfader,
            });
            for (ch, deck) in [
                (0u8, DeckId::DeckA),
                (1u8, DeckId::DeckB),
                (2u8, DeckId::DeckC),
                (3u8, DeckId::DeckD),
            ] {
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::NoteOn,
                        channel: ch,
                        number: 0x0B,
                    },
                    action: MidiTargetAction::PlayPause(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::NoteOn,
                        channel: ch,
                        number: 0x0C,
                    },
                    action: MidiTargetAction::CueReturn(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x13,
                    },
                    action: MidiTargetAction::DeckVolume(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x07,
                    },
                    action: MidiTargetAction::DeckEqHigh(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x0B,
                    },
                    action: MidiTargetAction::DeckEqMid(deck),
                });
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind: MidiMsgKind::ControlChange,
                        channel: ch,
                        number: 0x0F,
                    },
                    action: MidiTargetAction::DeckEqLow(deck),
                });
                for slot in 0u8..4 {
                    rules.push(MidiMappingRule {
                        key: MidiBindingKey {
                            kind: MidiMsgKind::NoteOn,
                            channel: ch + 7,
                            number: slot,
                        },
                        action: MidiTargetAction::HotCue(deck, slot),
                    });
                }
            }
        }
        ControllerProfileId::CustomLearn => {}
    }
    rules
}

/// Encode a standard 3-byte MIDI Note-On LED feedback message (`0x90 | ch, note, velocity`)
/// for controller pad/play/cue LED illumination.
pub fn encode_midi_led(channel: u8, note: u8, active: bool, on_velocity: u8) -> [u8; 3] {
    [
        0x90 | (channel & 0x0F),
        note & 0x7F,
        if active { on_velocity.min(127) } else { 0 },
    ]
}

/// Enumerate connected MIDI output ports available for bidirectional controller LED feedback.
pub fn list_midi_output_ports() -> Vec<String> {
    if !midi_answers() {
        return Vec::new();
    }
    let Ok(midi_out) = midir::MidiOutput::new("djcraft-led-probe") else {
        return Vec::new();
    };
    midi_out
        .ports()
        .iter()
        .filter_map(|p| midi_out.port_name(p).ok())
        .collect()
}

/// Translate a matched MIDI action + 7-bit value (0..=127) into an L1 `Command`.
pub fn action_to_command(
    action: MidiTargetAction,
    value: u8,
    current_eq: (f64, f64, f64),
) -> Command {
    let norm = f64::from(value) / 127.0;
    match action {
        MidiTargetAction::PlayPause(deck) => Command::PlayPause { deck },
        MidiTargetAction::CueReturn(deck) => Command::CueReturn { deck },
        MidiTargetAction::HotCue(deck, slot) => Command::SetHotCue {
            deck,
            slot: slot as usize,
        },
        MidiTargetAction::DeckVolume(deck) => Command::SetDeckVolume { deck, volume: norm },
        MidiTargetAction::DeckPitch(deck) => Command::SetPitchBend {
            deck,
            pct: (norm * 2.0 - 1.0) * 16.0,
        },
        MidiTargetAction::DeckEqLow(deck) => Command::SetDeckEq {
            deck,
            low: norm * 2.0,
            mid: current_eq.1,
            high: current_eq.2,
        },
        MidiTargetAction::DeckEqMid(deck) => Command::SetDeckEq {
            deck,
            low: current_eq.0,
            mid: norm * 2.0,
            high: current_eq.2,
        },
        MidiTargetAction::DeckEqHigh(deck) => Command::SetDeckEq {
            deck,
            low: current_eq.0,
            mid: current_eq.1,
            high: norm * 2.0,
        },
        MidiTargetAction::Crossfader => Command::SetCrossfader {
            value: norm * 2.0 - 1.0,
        },
        MidiTargetAction::MasterVolume => Command::SetMasterVolume { volume: norm },
        MidiTargetAction::AutoSync => Command::AutoSyncBeatgrid,
        MidiTargetAction::PhaseSync => Command::PhaseSyncBeatgrid,
        MidiTargetAction::ToggleKeylock(deck) => Command::ToggleKeylock { deck },
    }
}

pub struct MidiControllerManager {
    _conn: Option<MidiInputConnection<()>>,
    out_conn: Option<midir::MidiOutputConnection>,
    queue: Arc<Mutex<VecDeque<RawMidiEvent>>>,
    /// Whole messages, kept while a controller script handles the port.
    raw_queue: Arc<Mutex<VecDeque<Vec<u8>>>>,
    raw_capture: Arc<std::sync::atomic::AtomicBool>,
    pub connected_port: Option<String>,
    pub connected_out_port: Option<String>,
    pub active_profile: ControllerProfileId,
    pub rules: Vec<MidiMappingRule>,
    pub learn_target: Option<MidiTargetAction>,
    pub last_event: Option<RawMidiEvent>,
    last_led_state: std::collections::HashMap<(u8, u8), u8>,
}

impl Default for MidiControllerManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MidiControllerManager {
    pub fn new() -> Self {
        let mut mgr = Self {
            _conn: None,
            out_conn: None,
            queue: Arc::new(Mutex::new(VecDeque::with_capacity(64))),
            raw_queue: Arc::new(Mutex::new(VecDeque::new())),
            raw_capture: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            connected_port: None,
            connected_out_port: None,
            active_profile: ControllerProfileId::ReloopReady,
            rules: builtin_profile_rules(ControllerProfileId::ReloopReady),
            learn_target: None,
            last_event: None,
            last_led_state: std::collections::HashMap::new(),
        };
        mgr.load_custom_rules();
        mgr
    }

    pub fn list_input_ports() -> Vec<String> {
        if !midi_answers() {
            return Vec::new();
        }
        let Ok(midi_in) = MidiInput::new("djcraft-probe") else {
            return Vec::new();
        };
        midi_in
            .ports()
            .iter()
            .filter_map(|p| midi_in.port_name(p).ok())
            .collect()
    }

    /// What to tell the user when `list_input_ports` is empty.
    pub fn no_ports_reason() -> &'static str {
        if midi_answers() {
            "No MIDI input ports detected"
        } else {
            NO_ANSWER
        }
    }

    pub fn set_profile(&mut self, profile: ControllerProfileId) {
        self.active_profile = profile;
        self.rules = builtin_profile_rules(profile);
        if profile == ControllerProfileId::CustomLearn {
            self.load_custom_rules();
        }
    }

    pub fn connect_port(&mut self, port_index: usize) -> Result<String, DjError> {
        if !midi_answers() {
            return Err(DjError::Sidecar(NO_ANSWER.into()));
        }
        let mut midi_in = MidiInput::new("djcraft-midi")
            .map_err(|e| DjError::Sidecar(format!("MIDI init failed: {e}")))?;
        midi_in.ignore(Ignore::None);
        let ports = midi_in.ports();
        let port = ports
            .get(port_index)
            .ok_or_else(|| DjError::Sidecar(format!("MIDI port index {port_index} not found")))?;
        let name = midi_in
            .port_name(port)
            .unwrap_or_else(|_| format!("MIDI Port {port_index}"));

        let q = Arc::clone(&self.queue);
        let raw_q = Arc::clone(&self.raw_queue);
        let raw_on = Arc::clone(&self.raw_capture);
        let conn = midi_in
            .connect(
                port,
                "djcraft-in",
                move |_stamp, msg, _| {
                    if raw_on.load(std::sync::atomic::Ordering::Relaxed) {
                        if let Ok(mut guard) = raw_q.lock() {
                            if guard.len() >= 2048 {
                                guard.pop_front();
                            }
                            guard.push_back(msg.to_vec());
                        }
                        return;
                    }
                    if let Some(ev) = parse_raw_midi(msg) {
                        if let Ok(mut guard) = q.lock() {
                            if guard.len() >= 128 {
                                guard.pop_front();
                            }
                            guard.push_back(ev);
                        }
                    }
                },
                (),
            )
            .map_err(|e| DjError::Sidecar(format!("MIDI connect failed: {e}")))?;

        let detected = ControllerProfileId::auto_detect_from_port_name(&name);
        if detected != ControllerProfileId::CustomLearn {
            self.set_profile(detected);
        }
        self._conn = Some(conn);
        self.connected_port = Some(name.clone());
        self.auto_connect_led_output(&name);
        Ok(name)
    }

    /// Best-effort auto-connect to the matching MIDI output port for bidirectional LED feedback.
    fn auto_connect_led_output(&mut self, input_name: &str) {
        self.out_conn = None;
        self.connected_out_port = None;
        self.last_led_state.clear();
        let Ok(midi_out) = midir::MidiOutput::new("djcraft-midi-out") else {
            return;
        };
        let ports = midi_out.ports();
        let needle = input_name.to_ascii_lowercase();
        let target = ports
            .iter()
            .find(|p| {
                midi_out
                    .port_name(p)
                    .map(|n| n.eq_ignore_ascii_case(input_name))
                    .unwrap_or(false)
            })
            .or_else(|| {
                ports.iter().find(|p| {
                    midi_out
                        .port_name(p)
                        .map(|n| {
                            let nl = n.to_ascii_lowercase();
                            nl.contains(&needle) || needle.contains(&nl)
                        })
                        .unwrap_or(false)
                })
            });
        if let Some(port) = target {
            let out_name = midi_out
                .port_name(port)
                .unwrap_or_else(|_| input_name.to_string());
            if let Ok(conn) = midi_out.connect(port, "djcraft-led-out") {
                self.out_conn = Some(conn);
                self.connected_out_port = Some(out_name);
            }
        }
    }

    /// Push changed play/cue/hot-cue LED states over the connected MIDI output port (diff-only).
    pub fn sync_deck_leds(&mut self, decks: &[(DeckId, bool, bool, [bool; 4])]) {
        let Some(ref mut out) = self.out_conn else {
            return;
        };
        for rule in &self.rules {
            if rule.key.kind != MidiMsgKind::NoteOn {
                continue;
            }
            let active = match rule.action {
                MidiTargetAction::PlayPause(d) => {
                    decks.iter().any(|(id, play, _, _)| *id == d && *play)
                }
                MidiTargetAction::CueReturn(d) => {
                    decks.iter().any(|(id, _, cue, _)| *id == d && *cue)
                }
                MidiTargetAction::HotCue(d, slot) => decks.iter().any(|(id, _, _, hc)| {
                    *id == d && hc.get(slot as usize).copied().unwrap_or(false)
                }),
                _ => continue,
            };
            let vel = if active { 127 } else { 0 };
            let k = (rule.key.channel, rule.key.number);
            if self.last_led_state.get(&k).copied() != Some(vel) {
                let pkt = encode_midi_led(rule.key.channel, rule.key.number, active, 127);
                if out.send(&pkt).is_ok() {
                    self.last_led_state.insert(k, vel);
                }
            }
        }
    }

    /// While on, incoming messages are kept whole for [`Self::take_raw`] instead of going
    /// through the mapping rules.
    pub fn set_raw_capture(&mut self, on: bool) {
        self.raw_capture
            .store(on, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut guard) = self.raw_queue.lock() {
            guard.clear();
        }
        self.last_led_state.clear();
    }

    /// The messages received since the last call, oldest first.
    pub fn take_raw(&mut self) -> Vec<Vec<u8>> {
        match self.raw_queue.lock() {
            Ok(mut guard) => guard.drain(..).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Sends one message to the controller. False when no output port is connected.
    pub fn send_raw(&mut self, message: &[u8]) -> bool {
        match self.out_conn {
            Some(ref mut out) => out.send(message).is_ok(),
            None => false,
        }
    }

    pub fn disconnect(&mut self) {
        self._conn = None;
        self.out_conn = None;
        self.connected_port = None;
        self.connected_out_port = None;
        self.last_led_state.clear();
    }

    /// Drain incoming MIDI events, handling MIDI Learn or mapping them to `(MidiTargetAction, value)`.
    pub fn poll_actions(&mut self) -> Vec<(MidiTargetAction, u8)> {
        let mut out = Vec::new();
        let events: Vec<RawMidiEvent> = {
            let Ok(mut guard) = self.queue.lock() else {
                return out;
            };
            guard.drain(..).collect()
        };

        for ev in events {
            self.last_event = Some(ev);
            let key = MidiBindingKey {
                kind: ev.kind,
                channel: ev.channel,
                number: ev.number,
            };
            if let Some(target) = self.learn_target.take() {
                self.rules.retain(|r| r.key != key);
                self.rules.push(MidiMappingRule {
                    key,
                    action: target,
                });
                self.save_custom_rules();
                continue;
            }
            if let Some(rule) = self.rules.iter().find(|r| r.key == key) {
                out.push((rule.action, ev.value));
            }
        }
        out
    }

    fn custom_rules_path() -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
            .map(PathBuf::from)?;
        Some(base.join("djcraft").join("midi_learn.json"))
    }

    fn save_custom_rules(&self) {
        let Some(path) = Self::custom_rules_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.rules) {
            let _ = std::fs::write(path, json);
        }
    }

    fn load_custom_rules(&mut self) {
        let Some(path) = Self::custom_rules_path() else {
            return;
        };
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(saved) = serde_json::from_str::<Vec<MidiMappingRule>>(&raw) {
                for rule in saved {
                    if !self.rules.iter().any(|r| r.key == rule.key) {
                        self.rules.push(rule);
                    }
                }
            }
        }
    }

    /// Import MIDI mapping rules from a user's local VirtualDJ or Mixxx XML mapper file.
    pub fn import_xml_mapper_file(&mut self, path: &std::path::Path) -> Result<usize, DjError> {
        let xml = std::fs::read_to_string(path)
            .map_err(|e| DjError::Deck(format!("Cannot read MIDI XML {}: {e}", path.display())))?;
        let mut parsed = parse_mixxx_midi_xml(&xml);
        if parsed.is_empty() {
            parsed = parse_vdj_mapper_xml(&xml);
        }
        let mut added = 0usize;
        for rule in parsed {
            self.rules.retain(|r| r.key != rule.key);
            self.rules.push(rule);
            added += 1;
        }
        if added > 0 {
            self.active_profile = ControllerProfileId::CustomLearn;
            self.save_custom_rules();
        }
        Ok(added)
    }
}

fn xml_attr<'a>(block: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{key}=\"");
    let start = block.find(&needle)? + needle.len();
    let rest = &block[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn map_action_name_to_target(group: &str, key: &str) -> Option<MidiTargetAction> {
    let g = group.to_lowercase();
    let k = key.to_lowercase();
    let deck = if g.contains("channel2")
        || g.contains("deck 2")
        || g.contains("deck b")
        || k.contains("deck 2")
    {
        DeckId::DeckB
    } else if g.contains("channel3") || g.contains("deck 3") || g.contains("deck c") {
        DeckId::DeckC
    } else if g.contains("channel4") || g.contains("deck 4") || g.contains("deck d") {
        DeckId::DeckD
    } else {
        DeckId::DeckA
    };

    if k.contains("crossfader") {
        Some(MidiTargetAction::Crossfader)
    } else if k.contains("play") {
        Some(MidiTargetAction::PlayPause(deck))
    } else if k.contains("cue_default") || k == "cue" {
        Some(MidiTargetAction::CueReturn(deck))
    } else if k.contains("volume") || k.contains("level") {
        Some(MidiTargetAction::DeckVolume(deck))
    } else if k.contains("rate") || k.contains("pitch") {
        Some(MidiTargetAction::DeckPitch(deck))
    } else if k.contains("filterhigh") || k.contains("eq_high") {
        Some(MidiTargetAction::DeckEqHigh(deck))
    } else if k.contains("filtermid") || k.contains("eq_mid") {
        Some(MidiTargetAction::DeckEqMid(deck))
    } else if k.contains("filterlow") || k.contains("eq_low") {
        Some(MidiTargetAction::DeckEqLow(deck))
    } else if k.contains("hotcue_1") || k.contains("hot_cue 1") {
        Some(MidiTargetAction::HotCue(deck, 0))
    } else if k.contains("hotcue_2") || k.contains("hot_cue 2") {
        Some(MidiTargetAction::HotCue(deck, 1))
    } else if k.contains("hotcue_3") || k.contains("hot_cue 3") {
        Some(MidiTargetAction::HotCue(deck, 2))
    } else if k.contains("hotcue_4") || k.contains("hot_cue 4") {
        Some(MidiTargetAction::HotCue(deck, 3))
    } else {
        None
    }
}

/// Parse user-supplied Mixxx `.midi.xml` `<control>` blocks into DJCraft `MidiMappingRule`s.
pub fn parse_mixxx_midi_xml(xml: &str) -> Vec<MidiMappingRule> {
    let mut rules = Vec::new();
    let mut rest = xml;
    while let Some(pos) = rest.find("<control>") {
        let after = &rest[pos + 9..];
        let Some(end) = after.find("</control>") else {
            break;
        };
        let block = &after[..end];
        let extract_tag = |tag: &str| -> Option<String> {
            let open = format!("<{tag}>");
            let close = format!("</{tag}>");
            let s = block.find(&open)? + open.len();
            let e = block[s..].find(&close)?;
            Some(block[s..s + e].trim().to_string())
        };
        if let (Some(group), Some(key_name), Some(status_s), Some(midino_s)) = (
            extract_tag("group"),
            extract_tag("key"),
            extract_tag("status"),
            extract_tag("midino"),
        ) {
            let status = u8::from_str_radix(status_s.trim_start_matches("0x"), 16).unwrap_or(0);
            let midino = u8::from_str_radix(midino_s.trim_start_matches("0x"), 16).unwrap_or(0);
            let kind = match status & 0xF0 {
                0x90 => Some(MidiMsgKind::NoteOn),
                0xB0 => Some(MidiMsgKind::ControlChange),
                _ => None,
            };
            if let (Some(kind), Some(action)) = (kind, map_action_name_to_target(&group, &key_name))
            {
                rules.push(MidiMappingRule {
                    key: MidiBindingKey {
                        kind,
                        channel: status & 0x0F,
                        number: midino & 0x7F,
                    },
                    action,
                });
            }
        }
        rest = &after[end + 10..];
    }
    rules
}

/// Parse user-supplied VirtualDJ `.xml` `<map value="..." action="..." />` entries.
pub fn parse_vdj_mapper_xml(xml: &str) -> Vec<MidiMappingRule> {
    let mut rules = Vec::new();
    for line in xml.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("<map ") {
            continue;
        }
        let (Some(val), Some(act)) = (xml_attr(trimmed, "value"), xml_attr(trimmed, "action"))
        else {
            continue;
        };
        // Expect formats like "0x90 0x0B" or "CC 1 19" or "NOTE 0 11"
        let parts: Vec<&str> = val.split_whitespace().collect();
        if parts.len() >= 2 {
            let parse_byte = |s: &str| -> Option<u8> {
                if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                    u8::from_str_radix(hex, 16).ok()
                } else {
                    s.parse::<u8>().ok()
                }
            };
            if let (Some(status), Some(num)) = (parse_byte(parts[0]), parse_byte(parts[1])) {
                let kind = match status & 0xF0 {
                    0x90 => Some(MidiMsgKind::NoteOn),
                    0xB0 => Some(MidiMsgKind::ControlChange),
                    _ => None,
                };
                if let (Some(kind), Some(action)) = (kind, map_action_name_to_target(act, act)) {
                    rules.push(MidiMappingRule {
                        key: MidiBindingKey {
                            kind,
                            channel: status & 0x0F,
                            number: num & 0x7F,
                        },
                        action,
                    });
                }
            }
        }
    }
    rules
}
