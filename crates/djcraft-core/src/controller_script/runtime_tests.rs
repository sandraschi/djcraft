//! Tests for the script runtime.

use super::*;

fn runtime(script: &str) -> Runtime {
    let mut rt = Runtime::new().expect("runtime");
    rt.load_script(script).expect("script");
    rt
}

#[test]
fn scripts_read_and_write_controls() {
    let mut rt = runtime(
        "var T = {};
         T.toggle = function (channel, control, value, status, group) {
             if (value) { engine.setValue(group, 'play', !engine.getValue(group, 'play')); }
             midi.sendShortMsg(0x90 + channel, control, engine.getValue(group, 'play') ? 127 : 0);
         };
         T.fader = function (channel, control, value, status, group) {
             engine.setParameter(group, 'rate', value / 127);
         };",
    );
    let toggle = rt.bind("T.toggle").expect("bind");
    let fader = rt.bind("T.fader").expect("bind");
    rt.set_external("[Channel2]", "play", 0.0);
    rt.input(toggle, 0x91, 0x0b, 127, "[Channel2]");
    assert_eq!(
        rt.take_writes(),
        vec![("[Channel2]".into(), "play".into(), 1.0)]
    );
    assert_eq!(rt.take_midi(), vec![vec![0x91, 0x0b, 127]]);
    rt.input(toggle, 0x91, 0x0b, 127, "[Channel2]");
    assert_eq!(rt.take_writes()[0].2, 0.0, "it reads back its own write");

    rt.input(fader, 0xb0, 0x09, 127, "[Channel1]");
    assert_eq!(
        rt.take_writes(),
        vec![("[Channel1]".into(), "rate".into(), 1.0)]
    );
    assert_eq!(rt.error_count(), 0, "{:?}", rt.log());
}

#[test]
fn connections_fire_on_change_and_can_be_removed() {
    let mut rt = runtime(
        "var seen = [];
         var conn = engine.makeConnection('[Channel1]', 'play_indicator', function (value, group, key) {
             seen.push(group + key + value);
             midi.sendShortMsg(0x90, 1, value ? 127 : 0);
         });
         function legacy(value) { midi.sendShortMsg(0x90, 2, value); }
         engine.connectControl('[Channel1]', 'volume', 'legacy');",
    );
    rt.set_external("[Channel1]", "play_indicator", 1.0);
    rt.set_external("[Channel1]", "volume", 5.0);
    rt.set_external("[Channel1]", "bpm", 120.0);
    assert!(rt.flush());
    assert_eq!(rt.take_midi(), vec![vec![0x90, 1, 127], vec![0x90, 2, 5]]);
    assert!(!rt.flush(), "nothing changed since");
    rt.set_external("[Channel1]", "play_indicator", 1.0);
    assert!(!rt.flush(), "the same value again is no change");

    rt.load_script("conn.trigger(); engine.trigger('[Channel1]', 'volume');")
        .expect("trigger");
    assert_eq!(rt.take_midi().len(), 2);
    rt.load_script(
        "conn.disconnect(); engine.connectControl('[Channel1]', 'volume', 'legacy', true);",
    )
    .expect("disconnect");
    rt.set_external("[Channel1]", "play_indicator", 0.0);
    rt.set_external("[Channel1]", "volume", 0.0);
    rt.flush();
    assert!(rt.take_midi().is_empty());
    assert_eq!(rt.error_count(), 0, "{:?}", rt.log());
}

#[test]
fn timers_fire_when_due() {
    let mut rt = runtime(
        "var count = 0;
         var repeating = engine.beginTimer(100, function () { count++; midi.sendShortMsg(0x90, 1, count); });
         engine.beginTimer(50, 'midi.sendShortMsg(0x90, 9, 9)', true);",
    );
    rt.tick(40.0);
    assert!(rt.take_midi().is_empty());
    rt.tick(60.0);
    assert_eq!(rt.take_midi(), vec![vec![0x90, 9, 9]], "the one-shot fired");
    rt.tick(120.0);
    rt.tick(230.0);
    assert_eq!(rt.take_midi(), vec![vec![0x90, 1, 1], vec![0x90, 1, 2]]);
    rt.load_script("engine.stopTimer(repeating);")
        .expect("stop");
    rt.tick(1000.0);
    assert!(rt.take_midi().is_empty());
}

#[test]
fn jog_wheel_ticks_become_a_scratch_speed() {
    let mut rt = runtime(
        "var J = {};
         J.touch = function (c, n, value) {
             if (value) { engine.scratchEnable(1, 600, 33 + 1 / 3, 0.125, 0.004, false); }
             else { engine.scratchDisable(1, false); }
         };
         J.turn = function (c, n, value) {
             if (engine.isScratching(1)) { engine.scratchTick(1, value - 64); }
         };",
    );
    let (touch, turn) = (
        rt.bind("J.touch").expect("bind"),
        rt.bind("J.turn").expect("bind"),
    );
    rt.tick(0.0);
    rt.input(turn, 0xb0, 1, 70, "[Channel1]");
    assert!(
        rt.take_writes().is_empty(),
        "no scratching before the touch"
    );
    rt.input(touch, 0x90, 2, 127, "[Channel1]");
    let writes = rt.take_writes();
    assert_eq!(
        writes.last().map(|w| (w.1.as_str(), w.2)),
        Some(("scratch2_enable", 1.0))
    );

    // 600 intervals per turn at 33 1/3 rpm: 333.3 intervals a second is normal speed.
    // Ten frames of 16 ms with 5.33 intervals each is normal speed forward.
    let mut speed = 0.0;
    for frame in 1..=10 {
        for _ in 0..4 {
            rt.input(turn, 0xb0, 1, 65, "[Channel1]");
        }
        rt.host(|h| h.scratch[0].intervals += 1.33);
        rt.tick(f64::from(frame) * 16.0);
        speed = rt.take_writes().last().map(|w| w.2).unwrap_or(0.0);
    }
    assert!((speed - 1.0).abs() < 0.05, "speed {speed}");

    rt.input(touch, 0x90, 2, 0, "[Channel1]");
    let writes = rt.take_writes();
    assert_eq!(
        writes.last().map(|w| (w.1.as_str(), w.2)),
        Some(("scratch2_enable", 0.0))
    );
    assert_eq!(rt.error_count(), 0, "{:?}", rt.log());
}

#[test]
fn script_errors_are_logged_and_do_not_stop_the_runtime() {
    let mut rt = runtime(
        "var B = { broken: function () { undefinedThing.x = 1; }, fine: function () { midi.sendShortMsg(1, 2, 3); } };
         B.init = function (id) { console.log('hello', id, {a: 1}); };",
    );
    assert!(rt.call("B", "init", "Test").expect("init"));
    assert!(!rt.call("B", "shutdown", "").expect("no shutdown"));
    assert!(!rt.call("Nowhere", "init", "").expect("no object"));
    let (broken, fine) = (
        rt.bind("B.broken").expect("bind"),
        rt.bind("B.fine").expect("bind"),
    );
    let missing = rt.bind("B.notThere").expect("binds lazily");
    rt.input(broken, 0x90, 1, 1, "[Channel1]");
    rt.input(missing, 0x90, 1, 1, "[Channel1]");
    rt.input(fine, 0x90, 1, 1, "[Channel1]");
    assert_eq!(rt.take_midi(), vec![vec![1, 2, 3]]);
    assert_eq!(rt.error_count(), 2);
    let log = rt.log().join("\n");
    assert!(log.contains("log: hello Test {\"a\":1}"), "{log}");
    assert!(log.contains("undefinedThing"), "{log}");
    assert!(
        rt.load_script("while (true) {}").is_err(),
        "endless loops are stopped"
    );
    assert!(rt.load_script("this is not javascript").is_err());
}

#[test]
fn colour_mapper_picks_the_nearest_pad_colour() {
    let mut rt = runtime(
        "var m = new ColorMapper({0xFF0000: 1, 0x00FF00: 2, 0x0000FF: 3});
         midi.sendShortMsg(m.getValueForNearestColor(0xEE1010), m.getValueForNearestColor(0x10F020), m.getNearestColor(0x0000EE).blue);",
    );
    assert_eq!(rt.take_midi(), vec![vec![1, 2, 255]]);
}

#[test]
fn settings_reach_the_script() {
    let mut rt = Runtime::new().expect("runtime");
    rt.set_setting("layout", "\"hotcue\"").expect("set");
    rt.set_setting("delay", "100").expect("set");
    rt.load_script(
        "midi.sendShortMsg(engine.getSetting('layout') === 'hotcue' ? 1 : 0, engine.getSetting('delay'), engine.getSetting('unknown') === undefined ? 1 : 0);",
    )
    .expect("script");
    assert_eq!(rt.take_midi(), vec![vec![1, 100, 1]]);
}

#[test]
fn an_error_in_a_triggered_callback_does_not_stop_the_caller() {
    let mut rt = runtime(
        "var c = engine.makeConnection('[Channel1]', 'play', function () { nothing.here = 1; });
         c.trigger();
         engine.trigger('[Channel1]', 'play');
         midi.sendShortMsg(1, 2, 3);",
    );
    assert_eq!(rt.take_midi(), vec![vec![1, 2, 3]]);
    assert_eq!(rt.error_count(), 2);
}

#[test]
fn runaway_recursion_ends_in_an_error_on_a_small_stack() {
    // The application runs scripts on its main thread, which has 1 MB of stack on Windows.
    let outcome = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let mut rt = Runtime::new().expect("runtime");
            let failed = rt.load_script("function again(n) { return again(n + 1) + 1; } again(0);");
            let alive = rt.load_script("midi.sendShortMsg(1, 2, 3);");
            (failed.is_err(), alive.is_ok())
        })
        .expect("thread")
        .join()
        .expect("no crash");
    assert_eq!(outcome, (true, true));
}
