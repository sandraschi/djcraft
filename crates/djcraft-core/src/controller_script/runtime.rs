#![forbid(unsafe_code)]
//! Runs the JavaScript part of a controller mapping.
//!
//! The scripts see the interface from `prelude.js`. Everything they touch lives in [`Host`]:
//! a copy of the control values, the writes they made, the MIDI bytes they sent, their timers
//! and the jog wheel state. The session moves data between the host and the mixer; scripts
//! never reach the mixer themselves.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use boa_engine::object::ObjectInitializer;
use boa_engine::property::Attribute;
use boa_engine::{js_string, Context, JsArgs, JsResult, JsValue, NativeFunction, Source};

use super::controls::{parameter_to_value, value_to_parameter};

/// Lines of script output kept for the report.
const MAX_LOG: usize = 200;
/// A script that loops longer than this is stopped, so it cannot freeze the application.
const LOOP_LIMIT: u64 = 20_000_000;
/// Shortest timer interval in milliseconds, as in Mixxx.
const MIN_TIMER_MS: f64 = 20.0;

type ControlKey = (String, String);

struct Timer {
    id: u32,
    interval_ms: f64,
    one_shot: bool,
    due_ms: f64,
}

/// Jog wheel scratching for one deck.
#[derive(Default, Clone, Copy)]
struct Scratch {
    active: bool,
    /// Seconds of audio one wheel interval stands for at normal speed.
    seconds_per_interval: f64,
    intervals: f64,
    velocity: f64,
    /// Set while the platter is released and the speed returns to this value.
    ramp_to: Option<f64>,
}

#[derive(Default)]
struct Host {
    values: HashMap<ControlKey, f64>,
    writes: Vec<(String, String, f64)>,
    /// Controls a script listens to.
    watched: HashSet<ControlKey>,
    /// Watched controls whose value changed since the last flush.
    changed: Vec<ControlKey>,
    midi_out: Vec<Vec<u8>>,
    timers: Vec<Timer>,
    scratch: [Scratch; 4],
    log: Vec<String>,
    errors: usize,
    now_ms: f64,
}

impl Host {
    fn get(&self, group: &str, key: &str) -> f64 {
        self.values
            .get(&(group.to_string(), key.to_string()))
            .copied()
            .unwrap_or(0.0)
    }

    /// Stores a value; returns whether it changed.
    fn store(&mut self, group: &str, key: &str, value: f64) -> bool {
        let slot = (group.to_string(), key.to_string());
        if self.values.get(&slot) == Some(&value) {
            return false;
        }
        if self.watched.contains(&slot) {
            self.changed.push(slot.clone());
        }
        self.values.insert(slot, value);
        true
    }

    /// A write by a script: stored, and queued for the mixer.
    fn write(&mut self, group: &str, key: &str, value: f64) {
        if value.is_finite() {
            self.store(group, key, value);
            self.writes
                .push((group.to_string(), key.to_string(), value));
        }
    }

    fn say(&mut self, level: &str, text: &str) {
        if level == "error" {
            self.errors += 1;
        }
        if self.log.len() < MAX_LOG {
            self.log.push(format!("{level}: {text}"));
        }
    }
}

struct HostCell(RefCell<Host>);

/// Where a control rests: knobs with a middle in the middle, level faders open, the rest at 0.
fn default_value(group: &str, key: &str) -> f64 {
    let middle = parameter_to_value(group, key, 0.5);
    match key {
        "volume" | "pregain" | "gain" => 1.0,
        "super1" => 0.5,
        _ if middle != 0.5 => middle,
        _ => 0.0,
    }
}

fn text_arg(args: &[JsValue], index: usize, ctx: &mut Context) -> JsResult<String> {
    Ok(args
        .get_or_undefined(index)
        .to_string(ctx)?
        .to_std_string_lossy())
}

fn number_arg(args: &[JsValue], index: usize, ctx: &mut Context) -> JsResult<f64> {
    args.get_or_undefined(index).to_number(ctx)
}

/// Runs `action` on the host of this context.
fn with_host<T: Default>(ctx: &Context, action: impl FnOnce(&mut Host) -> T) -> T {
    match ctx.get_data::<HostCell>() {
        Some(cell) => match cell.0.try_borrow_mut() {
            Ok(mut host) => action(&mut host),
            Err(_) => T::default(),
        },
        None => T::default(),
    }
}

fn deck_slot(deck: f64) -> Option<usize> {
    (1.0..=4.0).contains(&deck).then(|| deck as usize - 1)
}

fn n_get(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (group, key) = (text_arg(args, 0, ctx)?, text_arg(args, 1, ctx)?);
    Ok(with_host(ctx, |h| h.get(&group, &key)).into())
}

fn n_set(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (group, key) = (text_arg(args, 0, ctx)?, text_arg(args, 1, ctx)?);
    let value = number_arg(args, 2, ctx)?;
    with_host(ctx, |h| h.write(&group, &key, value));
    Ok(JsValue::undefined())
}

fn n_get_parameter(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (group, key) = (text_arg(args, 0, ctx)?, text_arg(args, 1, ctx)?);
    let value = with_host(ctx, |h| h.get(&group, &key));
    Ok(value_to_parameter(&group, &key, value).into())
}

fn n_set_parameter(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (group, key) = (text_arg(args, 0, ctx)?, text_arg(args, 1, ctx)?);
    let parameter = number_arg(args, 2, ctx)?;
    if parameter.is_finite() {
        let value = parameter_to_value(&group, &key, parameter);
        with_host(ctx, |h| h.write(&group, &key, value));
    }
    Ok(JsValue::undefined())
}

fn n_parameter_for_value(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (group, key) = (text_arg(args, 0, ctx)?, text_arg(args, 1, ctx)?);
    let value = number_arg(args, 2, ctx)?;
    Ok(value_to_parameter(&group, &key, value).into())
}

fn n_default_value(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (group, key) = (text_arg(args, 0, ctx)?, text_arg(args, 1, ctx)?);
    Ok(default_value(&group, &key).into())
}

fn n_reset(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (group, key) = (text_arg(args, 0, ctx)?, text_arg(args, 1, ctx)?);
    let value = default_value(&group, &key);
    with_host(ctx, |h| h.write(&group, &key, value));
    Ok(JsValue::undefined())
}

fn n_watch(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let slot = (text_arg(args, 0, ctx)?, text_arg(args, 1, ctx)?);
    with_host(ctx, |h| {
        h.watched.insert(slot);
    });
    Ok(JsValue::undefined())
}

fn n_midi(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let mut bytes = Vec::with_capacity(args.len());
    for index in 0..args.len() {
        let value = number_arg(args, index, ctx)?;
        if !(0.0..=255.0).contains(&value) {
            return Ok(JsValue::undefined());
        }
        bytes.push(value as u8);
    }
    if !bytes.is_empty() {
        with_host(ctx, |h| h.midi_out.push(bytes));
    }
    Ok(JsValue::undefined())
}

fn n_timer_start(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = number_arg(args, 0, ctx)? as u32;
    let interval_ms = number_arg(args, 1, ctx)?.max(MIN_TIMER_MS);
    let one_shot = args.get_or_undefined(2).to_boolean();
    if interval_ms.is_finite() {
        with_host(ctx, |h| {
            let due_ms = h.now_ms + interval_ms;
            h.timers.push(Timer {
                id,
                interval_ms,
                one_shot,
                due_ms,
            });
        });
    }
    Ok(JsValue::undefined())
}

fn n_timer_stop(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let id = number_arg(args, 0, ctx)? as u32;
    with_host(ctx, |h| h.timers.retain(|t| t.id != id));
    Ok(JsValue::undefined())
}

fn n_scratch_enable(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let deck = number_arg(args, 0, ctx)?;
    let per_second = number_arg(args, 1, ctx)? * number_arg(args, 2, ctx)? / 60.0;
    let ramp = args.get_or_undefined(3).to_boolean();
    if let Some(i) = deck_slot(deck).filter(|_| per_second.is_finite() && per_second > 0.0) {
        with_host(ctx, |h| {
            let group = format!("[Channel{}]", i + 1);
            let playing = h.get(&group, "play") > 0.0;
            h.scratch[i] = Scratch {
                active: true,
                seconds_per_interval: 1.0 / per_second,
                intervals: 0.0,
                velocity: if ramp && playing { 1.0 } else { 0.0 },
                ramp_to: None,
            };
            let velocity = h.scratch[i].velocity;
            h.write(&group, "scratch2", velocity);
            h.write(&group, "scratch2_enable", 1.0);
        });
    }
    Ok(JsValue::undefined())
}

fn n_scratch_tick(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (deck, intervals) = (number_arg(args, 0, ctx)?, number_arg(args, 1, ctx)?);
    if let Some(i) = deck_slot(deck).filter(|_| intervals.is_finite()) {
        with_host(ctx, |h| h.scratch[i].intervals += intervals);
    }
    Ok(JsValue::undefined())
}

fn n_scratch_disable(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let deck = number_arg(args, 0, ctx)?;
    let ramp = args.get_or_undefined(1).to_boolean();
    if let Some(i) = deck_slot(deck) {
        with_host(ctx, |h| {
            if !h.scratch[i].active {
                return;
            }
            let group = format!("[Channel{}]", i + 1);
            if ramp {
                let playing = h.get(&group, "play") > 0.0;
                h.scratch[i].ramp_to = Some(if playing { 1.0 } else { 0.0 });
            } else {
                h.scratch[i].active = false;
                h.write(&group, "scratch2_enable", 0.0);
            }
        });
    }
    Ok(JsValue::undefined())
}

fn n_is_scratching(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let deck = number_arg(args, 0, ctx)?;
    let active = deck_slot(deck).is_some_and(|i| with_host(ctx, |h| h.scratch[i].active));
    Ok(active.into())
}

fn n_log(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let (level, text) = (text_arg(args, 0, ctx)?, text_arg(args, 1, ctx)?);
    with_host(ctx, |h| h.say(&level, &text));
    Ok(JsValue::undefined())
}

/// A JavaScript string literal for `text`.
fn literal(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string())
}

/// The JavaScript context. It lives on the engine thread; see [`Runtime`].
struct Engine {
    ctx: Context,
}

impl Engine {
    fn new() -> Result<Self, String> {
        let mut ctx = Context::default();
        ctx.runtime_limits_mut()
            .set_loop_iteration_limit(LOOP_LIMIT);
        ctx.insert_data(HostCell(RefCell::new(Host::default())));
        let natives: [(
            &str,
            boa_engine::native_function::NativeFunctionPointer,
            usize,
        ); 17] = [
            ("get", n_get, 2),
            ("set", n_set, 3),
            ("getParameter", n_get_parameter, 2),
            ("setParameter", n_set_parameter, 3),
            ("parameterForValue", n_parameter_for_value, 3),
            ("defaultValue", n_default_value, 2),
            ("reset", n_reset, 2),
            ("watch", n_watch, 2),
            ("midi", n_midi, 3),
            ("timerStart", n_timer_start, 3),
            ("timerStop", n_timer_stop, 1),
            ("scratchEnable", n_scratch_enable, 4),
            ("scratchTick", n_scratch_tick, 2),
            ("scratchDisable", n_scratch_disable, 2),
            ("isScratching", n_is_scratching, 1),
            ("log", n_log, 2),
            ("say", n_log, 2),
        ];
        let object = {
            let mut init = ObjectInitializer::new(&mut ctx);
            for (name, function, length) in natives {
                init.function(
                    NativeFunction::from_fn_ptr(function),
                    js_string!(name),
                    length,
                );
            }
            init.build()
        };
        ctx.register_global_property(js_string!("__djNative"), object, Attribute::all())
            .map_err(|e| e.to_string())?;
        let mut engine = Self { ctx };
        engine.run(include_str!("prelude.js"))?;
        Ok(engine)
    }

    fn run(&mut self, code: &str) -> Result<JsValue, String> {
        let result = self
            .ctx
            .eval(Source::from_bytes(code))
            .map_err(|e| e.to_string());
        // Promise reactions and the like.
        let _ = self.ctx.run_jobs();
        result
    }

    fn host<T: Default>(&self, action: impl FnOnce(&mut Host) -> T) -> T {
        with_host(&self.ctx, action)
    }

    /// Evaluates one script file in the shared global scope.
    pub(super) fn load_script(&mut self, source: &str) -> Result<(), String> {
        self.run(source).map(|_| ())
    }

    /// Gives a mapping setting its value; `json` is a JSON value.
    pub(super) fn set_setting(&mut self, name: &str, json: &str) -> Result<(), String> {
        self.run(&format!("__dj.setSetting({}, {json})", literal(name)))
            .map(|_| ())
    }

    /// Prepares a handler for a script binding; `expression` must give a function when called.
    pub(super) fn bind(&mut self, expression: &str) -> Result<usize, String> {
        let index = self.run(&format!("__dj.bind({})", literal(expression)))?;
        index
            .as_number()
            .map(|n| n as usize)
            .ok_or_else(|| "no handler index".to_string())
    }

    /// Calls `prefix.name(first, second)` if it exists. `Ok(false)` when there is no such
    /// function.
    pub(super) fn call(&mut self, prefix: &str, name: &str, first: &str) -> Result<bool, String> {
        let code = format!(
            "__dj.call({}, {}, {}, false)",
            literal(prefix),
            literal(name),
            literal(first)
        );
        let outcome = self.run(&code)?;
        let outcome = outcome
            .as_string()
            .map(|s| s.to_std_string_lossy())
            .unwrap_or_default();
        match outcome.as_str() {
            "ok" => Ok(true),
            "missing" => Ok(false),
            _ => Err(format!("{prefix}.{name} failed")),
        }
    }

    /// Passes one MIDI message to a bound handler.
    pub(super) fn input(
        &mut self,
        handler: usize,
        status: u8,
        control: u8,
        value: u8,
        group: &str,
    ) {
        let code = format!(
            "__dj.input({handler}, {}, {control}, {value}, {status}, {})",
            status & 0x0f,
            literal(group)
        );
        if let Err(error) = self.run(&code) {
            self.host(|h| h.say("error", &error));
        }
    }

    /// Tells the scripts about a value that changed in the mixer.
    pub(super) fn set_external(&mut self, group: &str, key: &str, value: f64) {
        self.host(|h| {
            h.store(group, key, value);
        });
    }

    /// Advances the clock: jog wheel scratching, then the timers that are due.
    pub(super) fn tick(&mut self, now_ms: f64) {
        let due: Vec<u32> = self.host(|h| {
            let dt = ((now_ms - h.now_ms) / 1000.0).clamp(0.001, 0.25);
            h.now_ms = now_ms;
            for i in 0..4 {
                let mut s = h.scratch[i];
                if !s.active {
                    continue;
                }
                let group = format!("[Channel{}]", i + 1);
                match s.ramp_to {
                    Some(target) => {
                        s.velocity += (target - s.velocity) * (dt * 10.0).min(1.0);
                        if (target - s.velocity).abs() < 0.02 {
                            s.active = false;
                        }
                    }
                    None => {
                        let observed = s.seconds_per_interval * s.intervals / dt;
                        s.intervals = 0.0;
                        s.velocity += (observed - s.velocity) * 0.6;
                    }
                }
                h.scratch[i] = s;
                h.write(&group, "scratch2", s.velocity);
                if !s.active {
                    h.write(&group, "scratch2_enable", 0.0);
                }
            }
            let mut due = Vec::new();
            for timer in &mut h.timers {
                if timer.due_ms <= now_ms && due.len() < 64 {
                    due.push(timer.id);
                    timer.due_ms = (timer.due_ms + timer.interval_ms).max(now_ms);
                }
            }
            h.timers.retain(|t| !(t.one_shot && due.contains(&t.id)));
            due
        });
        for id in due {
            if let Err(error) = self.run(&format!("__dj.timer({id})")) {
                self.host(|h| h.say("error", &error));
            }
        }
    }

    /// Calls the scripts' listeners for every watched control that changed. Returns whether
    /// anything was called.
    pub(super) fn flush(&mut self) -> bool {
        let changed: Vec<(ControlKey, f64)> = self.host(|h| {
            let mut seen = HashSet::new();
            std::mem::take(&mut h.changed)
                .into_iter()
                .filter(|slot| seen.insert(slot.clone()))
                .map(|slot| {
                    let value = h.values.get(&slot).copied().unwrap_or(0.0);
                    (slot, value)
                })
                .collect()
        });
        for ((group, key), value) in &changed {
            let code = format!("__dj.fire({}, {}, {value})", literal(group), literal(key));
            if let Err(error) = self.run(&code) {
                self.host(|h| h.say("error", &error));
            }
        }
        !changed.is_empty()
    }

    pub(super) fn take_writes(&mut self) -> Vec<(String, String, f64)> {
        self.host(|h| std::mem::take(&mut h.writes))
    }

    pub(super) fn take_midi(&mut self) -> Vec<Vec<u8>> {
        self.host(|h| std::mem::take(&mut h.midi_out))
    }

    pub(super) fn log(&self) -> Vec<String> {
        self.host(|h| h.log.clone())
    }

    #[cfg(test)]
    pub(super) fn error_count(&self) -> usize {
        self.host(|h| h.errors)
    }
}

#[path = "runtime_thread.rs"]
mod thread;
pub(super) use thread::Runtime;

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;
