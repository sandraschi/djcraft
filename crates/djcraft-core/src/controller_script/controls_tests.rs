//! Tests for the control table.

use super::*;

fn mixer() -> DjOrchestrator {
    let mut orch = DjOrchestrator::default();
    for id in DECKS {
        let deck = orch.deck_mut(id);
        deck.is_playing = false;
        deck.loaded_track = Some(djcraft_audio::TrackMeta {
            bpm: 120.0,
            duration_seconds: 200.0,
            ..orch_track()
        });
    }
    orch
}

fn orch_track() -> djcraft_audio::TrackMeta {
    DjOrchestrator::default()
        .crate_tracks
        .first()
        .cloned()
        .expect("the default mixer has demo tracks")
}

fn run(orch: &mut DjOrchestrator, effects: Vec<Effect>) {
    for effect in effects {
        if let Effect::Command(command) = effect {
            orch.dispatch(command).expect("dispatch");
        }
    }
}

fn read(bridge: &ControlBridge, orch: &DjOrchestrator, group: &str, key: &str) -> Option<f64> {
    let mut found = None;
    bridge.read_all(orch, |g, k, v| {
        if g == group && k == key {
            found = Some(v);
        }
    });
    found
}

#[test]
fn groups_and_numbered_keys_parse() {
    assert_eq!(parse_group("[Channel3]"), Some(Group::Deck(2)));
    assert_eq!(parse_group("[Channel5]"), None);
    assert_eq!(
        parse_group("[EqualizerRack1_[Channel2]_Effect1]"),
        Some(Group::Eq(1))
    );
    assert_eq!(
        parse_group("[QuickEffectRack1_[Channel1]]"),
        Some(Group::QuickEffect(0))
    );
    assert_eq!(
        numbered("hotcue_3_activate", "hotcue_"),
        Some((3.0, "activate"))
    );
    assert_eq!(
        numbered("beatjump_0.5_backward", "beatjump_"),
        Some((0.5, "backward"))
    );
    assert_eq!(numbered("beatjump_size", "beatjump_"), None);
}

#[test]
fn parameters_round_trip() {
    for (group, key, value) in [
        ("[Channel1]", "rate", -0.5),
        ("[Master]", "crossfader", 1.0),
        ("[Channel1]", "volume", 0.3),
        ("[EqualizerRack1_[Channel1]_Effect1]", "parameter2", 0.4),
        ("[EqualizerRack1_[Channel1]_Effect1]", "parameter2", 2.5),
    ] {
        let p = value_to_parameter(group, key, value);
        assert!(
            (parameter_to_value(group, key, p) - value).abs() < 1e-9,
            "{key}"
        );
    }
    assert_eq!(value_to_parameter("[Channel1]", "rate", 0.0), 0.5);
    assert_eq!(
        parameter_to_value("[EqualizerRack1_[Channel1]_Effect1]", "parameter1", 0.5),
        1.0,
        "the middle of an EQ knob is flat"
    );
    assert_eq!(control_kind("play"), ControlKind::Toggle);
    assert_eq!(control_kind("volume"), ControlKind::Pot);
    assert_eq!(control_kind("parameter3"), ControlKind::Pot);
    assert_eq!(control_kind("jog"), ControlKind::Raw);
    assert_eq!(control_kind("hotcue_1_activate"), ControlKind::Push);
}

#[test]
fn transport_buttons_become_commands_only_when_state_differs() {
    let mut orch = mixer();
    let mut bridge = ControlBridge::new();
    let effects = bridge.apply(&mut orch, "[Channel2]", "play", 1.0);
    assert!(matches!(
        effects[..],
        [Effect::Command(Command::PlayPause {
            deck: DeckId::DeckB
        })]
    ));
    run(&mut orch, effects);
    assert!(orch.deck_b.is_playing);
    assert!(bridge
        .apply(&mut orch, "[Channel2]", "play", 1.0)
        .is_empty());
    assert_eq!(
        read(&bridge, &orch, "[Channel2]", "play_indicator"),
        Some(1.0)
    );

    orch.deck_b.position_seconds = 50.0;
    let effects = bridge.apply(&mut orch, "[Channel2]", "cue_default", 1.0);
    run(&mut orch, effects);
    assert!(!orch.deck_b.is_playing);
    assert_eq!(orch.deck_b.position_seconds, 0.0);
    assert!(bridge
        .apply(&mut orch, "[Channel2]", "cue_default", 0.0)
        .is_empty());
    assert_eq!(
        read(&bridge, &orch, "[Channel2]", "cue_indicator"),
        Some(1.0)
    );

    let effects = bridge.apply(&mut orch, "[Channel1]", "keylock", 1.0);
    run(&mut orch, effects);
    assert!(orch.deck_a.keylock);
    let effects = bridge.apply(&mut orch, "[Channel1]", "pfl", 1.0);
    run(&mut orch, effects);
    assert!(orch.deck_a.pfl_cue);
}

#[test]
fn faders_knobs_and_kills_change_the_mixer_directly() {
    let mut orch = mixer();
    let mut bridge = ControlBridge::new();
    assert!(bridge
        .apply(&mut orch, "[Channel1]", "volume", 0.25)
        .is_empty());
    assert_eq!(orch.deck_a.volume_fader, 0.25);
    bridge.apply(&mut orch, "[Master]", "crossfader", -1.0);
    assert_eq!(orch.crossfader, -1.0);
    bridge.apply(&mut orch, "[Master]", "headMix", 0.0);
    assert_eq!(orch.headphone_cue_mix, 0.5);

    orch.deck_a.pitch_range_pct = 8.0;
    bridge.apply(&mut orch, "[Channel1]", "rate", 0.5);
    assert_eq!(orch.deck_a.pitch_bend_pct, 4.0);
    assert_eq!(read(&bridge, &orch, "[Channel1]", "rate"), Some(0.5));
    let bpm = read(&bridge, &orch, "[Channel1]", "bpm").unwrap_or(0.0);
    assert!((bpm - 124.8).abs() < 1e-9, "{bpm}");

    let eq = "[EqualizerRack1_[Channel1]_Effect1]";
    bridge.apply(&mut orch, eq, "parameter1", 1.5);
    assert_eq!(orch.deck_a.eq_low, 1.5);
    bridge.apply(&mut orch, eq, "button_parameter1", 1.0);
    assert_eq!(orch.deck_a.eq_low, 0.0);
    assert_eq!(read(&bridge, &orch, eq, "button_parameter1"), Some(1.0));
    bridge.apply(&mut orch, eq, "parameter1", 0.8);
    assert_eq!(orch.deck_a.eq_low, 0.0, "a killed band stays silent");
    bridge.apply(&mut orch, eq, "button_parameter1", 0.0);
    assert_eq!(
        orch.deck_a.eq_low, 0.8,
        "and comes back at the knob position"
    );

    bridge.apply(&mut orch, "[QuickEffectRack1_[Channel1]]", "super1", 0.75);
    assert_eq!(orch.deck_a.color_filter, 0.5);
    assert!(bridge.unknown_controls().is_empty());
}

#[test]
fn held_nudge_and_jog_wheel_change_tempo_only_for_a_while() {
    let mut orch = mixer();
    let mut bridge = ControlBridge::new();
    orch.deck_a.is_playing = true;
    orch.deck_a.pitch_bend_pct = 2.0;
    bridge.apply(&mut orch, "[Channel1]", "rate_temp_up", 1.0);
    assert_eq!(orch.deck_a.pitch_bend_pct, 6.0);
    assert_eq!(
        read(&bridge, &orch, "[Channel1]", "rate"),
        Some(2.0 / orch.deck_a.pitch_range_pct),
        "the tempo fader does not move while nudging"
    );
    bridge.apply(&mut orch, "[Channel1]", "rate_temp_up", 0.0);
    assert_eq!(orch.deck_a.pitch_bend_pct, 2.0);

    bridge.apply(&mut orch, "[Channel1]", "jog", 3.0);
    bridge.apply(&mut orch, "[Channel1]", "jog", 2.0);
    bridge.tick(&mut orch);
    assert_eq!(orch.deck_a.pitch_bend_pct, 5.0);
    bridge.tick(&mut orch);
    assert_eq!(
        orch.deck_a.pitch_bend_pct, 2.0,
        "the wheel rests, the nudge ends"
    );

    orch.deck_a.is_playing = false;
    orch.deck_a.position_seconds = 10.0;
    bridge.apply(&mut orch, "[Channel1]", "jog", -50.0);
    bridge.tick(&mut orch);
    assert_eq!(
        orch.deck_a.position_seconds, 9.5,
        "a stopped deck is moved instead"
    );

    bridge.apply(&mut orch, "[Channel1]", "scratch2", -1.5);
    bridge.apply(&mut orch, "[Channel1]", "scratch2_enable", 1.0);
    assert_eq!(orch.deck_a.scratch_velocity, Some(-1.5));
    bridge.apply(&mut orch, "[Channel1]", "scratch2", 0.5);
    assert_eq!(orch.deck_a.scratch_velocity, Some(0.5));
    bridge.apply(&mut orch, "[Channel1]", "scratch2_enable", 0.0);
    assert_eq!(orch.deck_a.scratch_velocity, None);
}

#[test]
fn hot_cues_jumps_and_loops() {
    let mut orch = mixer();
    let mut bridge = ControlBridge::new();
    orch.deck_a.position_seconds = 12.0;
    let effects = bridge.apply(&mut orch, "[Channel1]", "hotcue_2_activate", 1.0);
    run(&mut orch, effects);
    assert_eq!(
        orch.deck_a.hot_cue_seconds[1],
        Some(12.0),
        "an empty pad stores"
    );
    assert_eq!(
        read(&bridge, &orch, "[Channel1]", "hotcue_2_enabled"),
        Some(1.0)
    );
    orch.deck_a.position_seconds = 80.0;
    let effects = bridge.apply(&mut orch, "[Channel1]", "hotcue_2_activate", 1.0);
    assert!(effects.is_empty());
    assert_eq!(orch.deck_a.position_seconds, 12.0, "a set pad jumps");
    bridge.apply(&mut orch, "[Channel1]", "hotcue_2_clear", 1.0);
    assert_eq!(orch.deck_a.hot_cue_seconds[1], None);
    assert!(bridge
        .apply(&mut orch, "[Channel1]", "hotcue_7_activate", 1.0)
        .is_empty());

    let effects = bridge.apply(&mut orch, "[Channel1]", "beatjump_8_forward", 1.0);
    run(&mut orch, effects);
    assert_eq!(orch.deck_a.position_seconds, 16.0, "8 beats at 120 BPM");

    let effects = bridge.apply(&mut orch, "[Channel1]", "beatloop_8_toggle", 1.0);
    run(&mut orch, effects);
    assert_eq!(orch.deck_a.loop_bars, Some(2));
    assert_eq!(
        read(&bridge, &orch, "[Channel1]", "beatloop_8_enabled"),
        Some(1.0)
    );
    let effects = bridge.apply(&mut orch, "[Channel1]", "loop_double", 1.0);
    run(&mut orch, effects);
    assert_eq!(orch.deck_a.loop_bars, Some(4));
    let effects = bridge.apply(&mut orch, "[Channel1]", "reloop_toggle", 1.0);
    run(&mut orch, effects);
    assert_eq!(orch.deck_a.loop_bars, None);
    let effects = bridge.apply(&mut orch, "[Channel1]", "reloop_toggle", 1.0);
    run(&mut orch, effects);
    assert_eq!(orch.deck_a.loop_bars, Some(4), "the last size comes back");
}

#[test]
fn library_controls_ask_the_application() {
    let mut orch = mixer();
    let mut bridge = ControlBridge::new();
    assert!(matches!(
        bridge.apply(&mut orch, "[Library]", "MoveVertical", -3.0)[..],
        [Effect::Host(HostAction::Browse(-3))]
    ));
    assert!(matches!(
        bridge.apply(&mut orch, "[Playlist]", "SelectNextTrack", 1.0)[..],
        [Effect::Host(HostAction::Browse(1))]
    ));
    assert!(matches!(
        bridge.apply(&mut orch, "[Channel4]", "LoadSelectedTrack", 1.0)[..],
        [Effect::Host(HostAction::LoadSelected(DeckId::DeckD))]
    ));
    assert!(bridge
        .apply(&mut orch, "[Channel4]", "LoadSelectedTrack", 0.0)
        .is_empty());
}

#[test]
fn unknown_controls_are_collected_once_with_numbers_folded() {
    let mut orch = mixer();
    let mut bridge = ControlBridge::new();
    bridge.apply(&mut orch, "[Sampler12]", "play", 1.0);
    bridge.apply(&mut orch, "[Sampler3]", "play", 1.0);
    bridge.apply(&mut orch, "[Channel1]", "beatloop_0.5_toggle", 1.0);
    bridge.apply(&mut orch, "[Channel1]", "reverse", 1.0);
    assert_eq!(
        bridge.unknown_controls(),
        vec![
            "[ChannelN] beatloop_N.N_toggle",
            "[ChannelN] reverse",
            "[SamplerN] play"
        ]
    );
}
