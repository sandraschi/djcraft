//! Tests for whole mapping sessions: MIDI in, mixer state and MIDI out.

use super::*;
use djcraft_audio::DeckId;

fn mixer() -> DjOrchestrator {
    let mut orch = DjOrchestrator::default();
    for id in [DeckId::DeckA, DeckId::DeckB] {
        orch.deck_mut(id).is_playing = false;
    }
    orch
}

fn control(group: &str, key: &str, status: u8, midino: u8, options: &str) -> String {
    format!(
        "<control><group>{group}</group><key>{key}</key><status>{status}</status>\
         <midino>{midino}</midino><options>{options}</options></control>"
    )
}

fn mapping_xml(scripts: &str, controls: &[String], outputs: &str) -> String {
    format!(
        "<MixxxControllerPreset><info><name>Test</name></info><controller id=\"T\">\
         <scriptfiles>{scripts}</scriptfiles><controls>{}</controls>\
         <outputs>{outputs}</outputs></controller></MixxxControllerPreset>",
        controls.join("")
    )
}

#[test]
fn plain_bindings_drive_the_mixer_and_the_leds() {
    let xml = mapping_xml(
        "",
        &[
            control("[Channel1]", "play", 0x90, 0x0b, "<normal/>"),
            control("[Channel1]", "cue_default", 0x90, 0x0c, "<normal/>"),
            control("[Channel1]", "cue_default", 0x80, 0x0c, "<normal/>"),
            control("[Channel1]", "volume", 0xb0, 0x07, "<normal/>"),
            control("[Master]", "crossfader", 0xb0, 0x08, "<invert/>"),
            control("[Channel2]", "rate", 0xb1, 0x09, "<fourteen-bit-msb/>"),
            control("[Channel2]", "rate", 0xb1, 0x29, "<fourteen-bit-lsb/>"),
            control("[Channel2]", "rate", 0xe1, 0x00, "<normal/>"),
            control("[Library]", "MoveVertical", 0xb0, 0x40, "<selectknob/>"),
            control("[Channel2]", "LoadSelectedTrack", 0x91, 0x46, "<normal/>"),
        ],
        "<output><group>[Channel1]</group><key>play_indicator</key><status>0x90</status>\
         <midino>0x0B</midino><minimum>0.5</minimum></output>",
    );
    let mut session = ScriptSession::from_mapping(mapping::parse_mapping(&xml), &[]);
    let mut orch = mixer();
    orch.deck_b.pitch_range_pct = 8.0;

    session.tick(&mut orch, 0.0);
    assert_eq!(
        session.take_midi_out(),
        vec![vec![0x90, 0x0b, 0x00]],
        "LED off at start"
    );

    assert!(session
        .handle_midi(&mut orch, &[0x90, 0x0b, 127])
        .is_empty());
    assert!(orch.deck_a.is_playing);
    session.handle_midi(&mut orch, &[0x90, 0x0b, 0]);
    assert!(orch.deck_a.is_playing, "a release does not toggle back");
    session.tick(&mut orch, 16.0);
    assert_eq!(session.take_midi_out(), vec![vec![0x90, 0x0b, 0x7f]]);
    session.tick(&mut orch, 32.0);
    assert!(
        session.take_midi_out().is_empty(),
        "LEDs are sent on change only"
    );

    session.handle_midi(&mut orch, &[0xb0, 0x07, 127]);
    assert_eq!(orch.deck_a.volume_fader, 1.0);
    session.handle_midi(&mut orch, &[0xb0, 0x07, 64]);
    assert_eq!(orch.deck_a.volume_fader, 0.5, "64 is the middle");
    session.handle_midi(&mut orch, &[0xb0, 0x08, 0]);
    assert_eq!(orch.crossfader, 1.0, "inverted");

    // 14-bit tempo fader: nothing happens until both halves arrived.
    session.handle_midi(&mut orch, &[0xb1, 0x09, 0x7f]);
    assert_eq!(orch.deck_b.pitch_bend_pct, 0.0);
    session.handle_midi(&mut orch, &[0xb1, 0x29, 0x7f]);
    assert!(
        (orch.deck_b.pitch_bend_pct - 8.0).abs() < 0.01,
        "{}",
        orch.deck_b.pitch_bend_pct
    );
    session.handle_midi(&mut orch, &[0xe1, 0x00, 0x00]);
    assert!(
        (orch.deck_b.pitch_bend_pct + 8.0).abs() < 0.01,
        "pitch bend message"
    );

    orch.deck_a.position_seconds = 30.0;
    session.handle_midi(&mut orch, &[0x90, 0x0c, 127]);
    assert_eq!(orch.deck_a.position_seconds, 0.0);
    assert!(!orch.deck_a.is_playing);
    session.tick(&mut orch, 48.0);
    assert_eq!(session.take_midi_out(), vec![vec![0x90, 0x0b, 0x00]]);

    assert_eq!(
        session.handle_midi(&mut orch, &[0xb0, 0x40, 0x7e]),
        vec![HostAction::Browse(-2)]
    );
    assert_eq!(
        session.handle_midi(&mut orch, &[0x91, 0x46, 127]),
        vec![HostAction::LoadSelected(DeckId::DeckB)]
    );
    assert!(
        session
            .handle_midi(&mut orch, &[0x92, 0x01, 127])
            .is_empty(),
        "unbound"
    );
    assert!(
        session.handle_midi(&mut orch, &[0xf8]).is_empty(),
        "clock is ignored"
    );

    session.handle_midi(&mut orch, &[0x90, 0x0b, 127]);
    session.tick(&mut orch, 64.0);
    session.take_midi_out();
    session.shutdown(&mut orch);
    assert_eq!(
        session.take_midi_out(),
        vec![vec![0x90, 0x0b, 0x00]],
        "LEDs off at the end"
    );

    let report = session.report();
    assert_eq!(
        (report.inputs, report.outputs, report.script_inputs),
        (10, 1, 0)
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert!(
        report.unknown_controls.is_empty(),
        "{:?}",
        report.unknown_controls
    );
}

#[test]
fn relative_encoder_options_follow_the_mixxx_rules() {
    let with = |set: fn(&mut InputOptions)| {
        let mut options = InputOptions::default();
        set(&mut options);
        options
    };
    assert_eq!(compute_value(&InputOptions::default(), 10.0, 99.0), 99.0);
    assert_eq!(compute_value(&with(|o| o.invert = true), 0.0, 27.0), 100.0);
    assert_eq!(compute_value(&with(|o| o.diff = true), 50.0, 3.0), 53.0);
    assert_eq!(compute_value(&with(|o| o.diff = true), 50.0, 125.0), 47.0);
    assert_eq!(
        compute_value(&with(|o| o.select_knob = true), 0.0, 127.0),
        -1.0
    );
    assert_eq!(compute_value(&with(|o| o.button = true), 0.0, 5.0), 1.0);
    assert_eq!(compute_value(&with(|o| o.spread64 = true), 0.0, 60.0), -4.0);
    assert_eq!(
        compute_value(&with(|o| o.rot64 = true), 50.0, 65.0),
        50.0625
    );
    assert_eq!(compute_value(&with(|o| o.rot64 = true), 50.0, 68.0), 53.0);
    assert_eq!(
        compute_value(&with(|o| o.rot64_inv = true), 50.0, 68.0),
        47.0
    );
    assert_eq!(
        compute_value(&with(|o| o.rot64_fast = true), 120.0, 70.0),
        127.0
    );
}

#[cfg(not(feature = "controller-scripts"))]
#[test]
fn without_script_support_the_report_says_so() {
    let xml = mapping_xml(
        "<file filename=\"x.js\" functionprefix=\"X\"/>",
        &[control(
            "[Channel1]",
            "X.play",
            0x90,
            1,
            "<script-binding/>",
        )],
        "",
    );
    let mut session = ScriptSession::from_mapping(mapping::parse_mapping(&xml), &[]);
    let mut orch = mixer();
    assert!(session.handle_midi(&mut orch, &[0x90, 1, 127]).is_empty());
    let report = session.report();
    assert!(!report.scripts_running);
    assert!(report.problems[0].contains("cannot run controller scripts"));
}

#[cfg(feature = "controller-scripts")]
mod scripted {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("djcraft-ctrl-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("temp dir");
            Self(dir)
        }

        fn write(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, text).expect("write");
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const SCRIPT: &str = r#"
var Demo = {};
Demo.shift = false;
Demo.init = function (id, debugging) {
    midi.sendShortMsg(0x90, 0x7f, 0x01);
    Demo.playLed = engine.makeConnection("[Channel1]", "play_indicator", function (value) {
        midi.sendShortMsg(0x90, 0x0b, value ? 0x7f : 0x00);
    });
    Demo.playLed.trigger();
};
Demo.shutdown = function () {
    midi.sendShortMsg(0x90, 0x7f, 0x00);
};
Demo.shiftButton = function (channel, control, value) {
    Demo.shift = value > 0;
};
Demo.play = function (channel, control, value, status, group) {
    if (!value) { return; }
    if (Demo.shift) {
        engine.setValue(group, "cue_gotoandplay", 1);
    } else {
        script.toggleControl(group, "play");
    }
};
Demo.wheelTouch = function (channel, control, value, status, group) {
    var deck = script.deckFromGroup(group);
    if (value) {
        engine.scratchEnable(deck, 600, 33 + 1 / 3, 1 / 8, 1 / 8 / 32, false);
    } else {
        engine.scratchDisable(deck, false);
    }
};
Demo.wheelTurn = function (channel, control, value, status, group) {
    var deck = script.deckFromGroup(group);
    var ticks = value - 64;
    if (engine.isScratching(deck)) {
        engine.scratchTick(deck, ticks);
    } else {
        engine.setValue(group, "jog", ticks);
    }
};
"#;

    /// Stands in for Mixxx's helper script, which a real installation provides.
    const HELPERS: &str = r#"
var script = {
    toggleControl: function (group, key) { engine.setValue(group, key, !engine.getValue(group, key)); },
    deckFromGroup: function (group) { return parseInt(group.substring(8, group.length - 1), 10); },
};
"#;

    fn session(dir: &TempDir) -> ScriptSession {
        // A folder of its own, as the Mixxx installation is.
        let helpers = dir.0.join("helpers");
        std::fs::create_dir_all(&helpers).expect("helpers dir");
        std::fs::write(helpers.join("common-controller-scripts.js"), HELPERS).expect("write");
        dir.write("Demo-scripts.js", SCRIPT);
        let xml = mapping_xml(
            "<file filename=\"common-controller-scripts.js\" functionprefix=\"\"/>\
             <file filename=\"Demo-scripts.js\" functionprefix=\"Demo\"/>",
            &[
                control("[Channel1]", "Demo.play", 0x90, 0x0b, "<Script-Binding/>"),
                control(
                    "[Channel1]",
                    "Demo.shiftButton",
                    0x90,
                    0x20,
                    "<script-binding/>",
                ),
                control(
                    "[Channel1]",
                    "Demo.shiftButton",
                    0x80,
                    0x20,
                    "<script-binding/>",
                ),
                control(
                    "[Channel1]",
                    "Demo.wheelTouch",
                    0x90,
                    0x36,
                    "<script-binding/>",
                ),
                control(
                    "[Channel1]",
                    "Demo.wheelTouch",
                    0x80,
                    0x36,
                    "<script-binding/>",
                ),
                control(
                    "[Channel1]",
                    "Demo.wheelTurn",
                    0xb0,
                    0x22,
                    "<script-binding/>",
                ),
                control("[Channel1]", "volume", 0xb0, 0x07, "<normal/>"),
            ],
            "",
        );
        let path = dir.write("Demo.midi.xml", &xml);
        // The helper folder is searched after the mapping's own folder.
        ScriptSession::load(&path, &[helpers]).expect("load")
    }

    #[test]
    fn a_scripted_mapping_runs_init_buttons_shift_and_leds() {
        let dir = TempDir::new("buttons");
        let mut session = session(&dir);
        let mut orch = mixer();
        let report = session.report();
        assert!(report.scripts_running);
        assert_eq!(
            report.scripts_loaded,
            vec!["common-controller-scripts.js", "Demo-scripts.js"]
        );
        assert_eq!(report.script_inputs, 6);
        assert!(report.problems.is_empty(), "{:?}", report.problems);

        session.tick(&mut orch, 0.0);
        assert_eq!(
            session.take_midi_out(),
            vec![vec![0x90, 0x7f, 0x01], vec![0x90, 0x0b, 0x00]],
            "init lit the power LED and showed the play state"
        );

        session.handle_midi(&mut orch, &[0x90, 0x0b, 127]);
        assert!(orch.deck_a.is_playing);
        assert_eq!(
            session.take_midi_out(),
            vec![vec![0x90, 0x0b, 0x7f]],
            "LED follows at once"
        );
        session.handle_midi(&mut orch, &[0x90, 0x0b, 127]);
        assert!(!orch.deck_a.is_playing);
        session.take_midi_out();

        // Shift + play: back to the start and play.
        orch.deck_a.position_seconds = 40.0;
        session.handle_midi(&mut orch, &[0x90, 0x20, 127]);
        session.handle_midi(&mut orch, &[0x90, 0x0b, 127]);
        assert_eq!(orch.deck_a.position_seconds, 0.0);
        assert!(orch.deck_a.is_playing);
        session.handle_midi(&mut orch, &[0x80, 0x20, 0]);
        session.handle_midi(&mut orch, &[0x90, 0x0b, 127]);
        assert!(!orch.deck_a.is_playing, "without shift it toggles again");

        // A change made in the application reaches the script's LED too.
        orch.deck_a.is_playing = true;
        session.take_midi_out();
        session.tick(&mut orch, 16.0);
        assert_eq!(session.take_midi_out(), vec![vec![0x90, 0x0b, 0x7f]]);

        session.handle_midi(&mut orch, &[0xb0, 0x07, 0]);
        assert_eq!(
            orch.deck_a.volume_fader, 0.0,
            "plain bindings work next to scripts"
        );

        session.shutdown(&mut orch);
        assert_eq!(session.take_midi_out(), vec![vec![0x90, 0x7f, 0x00]]);
        let report = session.report();
        assert!(report.problems.is_empty(), "{:?}", report.problems);
        assert!(report.log.is_empty(), "{:?}", report.log);
    }

    #[test]
    fn the_jog_wheel_nudges_and_scratches() {
        let dir = TempDir::new("jog");
        let mut session = session(&dir);
        let mut orch = mixer();
        orch.deck_a.is_playing = true;
        session.tick(&mut orch, 0.0);

        // Not touched: turning the wheel nudges the tempo for a moment.
        session.handle_midi(&mut orch, &[0xb0, 0x22, 69]);
        session.tick(&mut orch, 16.0);
        assert_eq!(orch.deck_a.pitch_bend_pct, 3.0);
        session.tick(&mut orch, 32.0);
        assert_eq!(orch.deck_a.pitch_bend_pct, 0.0);

        // Touched: the wheel moves the audio.
        session.handle_midi(&mut orch, &[0x90, 0x36, 127]);
        assert_eq!(
            orch.deck_a.scratch_velocity,
            Some(0.0),
            "hand on the platter stops it"
        );
        let mut now = 32.0;
        for _ in 0..12 {
            session.handle_midi(&mut orch, &[0xb0, 0x22, 64 - 5]);
            now += 16.0;
            session.tick(&mut orch, now);
        }
        let speed = orch.deck_a.scratch_velocity.expect("still scratching");
        // 5 intervals per 16 ms backwards is a little under normal speed in reverse.
        assert!((-1.0..-0.85).contains(&speed), "speed {speed}");
        session.handle_midi(&mut orch, &[0x80, 0x36, 0]);
        assert_eq!(orch.deck_a.scratch_velocity, None);
        assert_eq!(orch.deck_a.pitch_bend_pct, 0.0);
        assert!(session.report().problems.is_empty());
    }

    #[test]
    fn missing_scripts_and_broken_bindings_are_reported() {
        let dir = TempDir::new("missing");
        let xml = mapping_xml(
            "<file filename=\"not-there.js\" functionprefix=\"Gone\"/>",
            &[control(
                "[Channel1]",
                "Gone.play",
                0x90,
                1,
                "<script-binding/>",
            )],
            "",
        );
        let path = dir.write("Gone.midi.xml", &xml);
        let mut session = ScriptSession::load(&path, &[]).expect("load");
        let mut orch = mixer();
        session.handle_midi(&mut orch, &[0x90, 1, 127]);
        let report = session.report();
        assert!(
            report
                .problems
                .iter()
                .any(|p| p.contains("not-there.js not found")),
            "{:?}",
            report.problems
        );
        assert!(
            report.log.iter().any(|line| line.contains("Gone")),
            "the failing binding is in the log: {:?}",
            report.log
        );
    }
}
