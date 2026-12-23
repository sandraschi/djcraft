#![forbid(unsafe_code)]
//! Runs Mixxx controller mappings: the plain bindings and LED outputs of the `.midi.xml` file
//! and, with the `controller-scripts` feature, the JavaScript file that carries jog wheels,
//! shift layers and LED logic.
//!
//! A [`ScriptSession`] sits between the MIDI port and the mixer. Each incoming message goes to
//! [`ScriptSession::handle_midi`]; once per frame [`ScriptSession::tick`] brings the control
//! values up to date, runs timers and collects the MIDI bytes to send.
//!
//! Mixxx's own helper scripts (`common-controller-scripts.js`, `midi-components-0.0.js`,
//! `lodash.mixxx.js`) are not part of DJCraft. They are read from the user's Mixxx
//! installation when a mapping asks for them.

pub mod controls;
pub mod mapping;
#[cfg(feature = "controller-scripts")]
mod runtime;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub use controls::{ControlBridge, ControlKind, Effect, HostAction};
pub use mapping::{InputBinding, InputOptions, OutputBinding, ScriptFile, ScriptMapping};

use crate::{DjError, DjOrchestrator};

/// Mixxx's helper script, which mappings rely on without naming it.
#[cfg(feature = "controller-scripts")]
const COMMON_SCRIPT: &str = "common-controller-scripts.js";

/// Whether this build can run the JavaScript part of a mapping.
pub const SCRIPTS_SUPPORTED: bool = cfg!(feature = "controller-scripts");

/// Folders where Mixxx keeps controller mappings and its helper scripts on this computer.
pub fn mixxx_controller_dirs() -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let mut dirs = Vec::new();
    if let Some(local) = var("LOCALAPPDATA") {
        dirs.push(local.join("Mixxx").join("controllers"));
    }
    if let Some(home) = var("HOME") {
        dirs.push(home.join(".mixxx").join("controllers"));
        dirs.push(home.join(
            "Library/Containers/org.mixxx.mixxx/Data/Library/Application Support/Mixxx/controllers",
        ));
    }
    for program_files in ["ProgramFiles", "ProgramW6432"] {
        if let Some(base) = var(program_files) {
            dirs.push(base.join("Mixxx").join("controllers"));
        }
    }
    dirs.push(PathBuf::from("/usr/share/mixxx/controllers"));
    dirs.push(PathBuf::from("/usr/local/share/mixxx/controllers"));
    dirs.push(PathBuf::from(
        "/Applications/Mixxx.app/Contents/Resources/controllers",
    ));
    dirs.dedup();
    dirs.retain(|d| d.is_dir());
    dirs
}

/// What a session loaded and what went wrong, for the user.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct SessionReport {
    pub name: String,
    pub inputs: usize,
    pub outputs: usize,
    /// Bindings that call a script function.
    pub script_inputs: usize,
    pub scripts_loaded: Vec<String>,
    /// False when this build cannot run scripts, or the mapping has none.
    pub scripts_running: bool,
    /// Missing files, script errors and the like.
    pub problems: Vec<String>,
    /// Control names the mapping wrote that DJCraft has no counterpart for.
    pub unknown_controls: Vec<String>,
    /// What the scripts printed.
    pub log: Vec<String>,
}

/// One loaded mapping, connected to a mixer.
pub struct ScriptSession {
    mapping: ScriptMapping,
    bridge: ControlBridge,
    values: HashMap<(String, String), f64>,
    /// (status, number) -> indices into `mapping.inputs`.
    by_message: HashMap<(u8, u8), Vec<usize>>,
    /// Script handler per input binding.
    #[cfg_attr(not(feature = "controller-scripts"), allow(dead_code))]
    handlers: Vec<Option<usize>>,
    /// First half of a 14-bit value, per control.
    pending_14bit: HashMap<(String, String), (bool, u8)>,
    last_led: Vec<Option<u8>>,
    midi_out: Vec<Vec<u8>>,
    problems: Vec<String>,
    scripts_loaded: Vec<String>,
    started: bool,
    #[cfg(feature = "controller-scripts")]
    runtime: Option<runtime::Runtime>,
}

/// Mixxx's rules for turning the data byte of a plain binding into a 0..=127 value.
fn compute_value(options: &InputOptions, previous: f64, new: f64) -> f64 {
    let signed = |v: f64| if v >= 64.0 { v - 128.0 } else { v };
    if options.invert {
        return 127.0 - new;
    }
    if options.rot64 || options.rot64_inv {
        let mut diff = new - 64.0;
        if diff.abs() == 1.0 {
            diff /= 16.0;
        } else {
            diff += if diff > 0.0 { -1.0 } else { 1.0 };
        }
        let moved = if options.rot64 {
            previous + diff
        } else {
            previous - diff
        };
        return moved.clamp(0.0, 127.0);
    }
    if options.rot64_fast {
        return (previous + (new - 64.0) * 1.5).clamp(0.0, 127.0);
    }
    let mut value = new;
    if options.diff {
        value = previous + signed(value);
    }
    if options.select_knob {
        value = signed(value);
    }
    if options.button {
        value = f64::from(value != 0.0);
    }
    if options.switch {
        value = 1.0;
    }
    if options.spread64 {
        value -= 64.0;
    }
    if options.herc_jog {
        value = previous + if value > 64.0 { value - 128.0 } else { value };
    }
    if options.herc_jog_fast {
        value = previous + if value > 64.0 { value - 128.0 } else { value } * 3.0;
    }
    value
}

impl ScriptSession {
    /// Loads a mapping file. Its scripts are looked for next to it, then in `script_dirs`
    /// (see [`mixxx_controller_dirs`]). Problems do not fail the load; they are in the report.
    pub fn load(mapping_path: &Path, script_dirs: &[PathBuf]) -> Result<Self, DjError> {
        let mapping = mapping::read_mapping(mapping_path)?;
        Ok(Self::from_mapping(mapping, script_dirs))
    }

    /// Like [`ScriptSession::load`] for a mapping that is already parsed.
    pub fn from_mapping(mapping: ScriptMapping, script_dirs: &[PathBuf]) -> Self {
        let mut by_message: HashMap<(u8, u8), Vec<usize>> = HashMap::new();
        for (index, input) in mapping.inputs.iter().enumerate() {
            by_message
                .entry((input.status, input.midino))
                .or_default()
                .push(index);
        }
        let mut session = Self {
            handlers: vec![None; mapping.inputs.len()],
            last_led: vec![None; mapping.outputs.len()],
            by_message,
            bridge: ControlBridge::new(),
            values: HashMap::new(),
            pending_14bit: HashMap::new(),
            midi_out: Vec::new(),
            problems: Vec::new(),
            scripts_loaded: Vec::new(),
            started: false,
            #[cfg(feature = "controller-scripts")]
            runtime: None,
            mapping,
        };
        session.load_scripts(script_dirs);
        session
    }

    fn problem(&mut self, text: String) {
        if self.problems.len() < 100 && !self.problems.contains(&text) {
            self.problems.push(text);
        }
    }

    #[cfg(not(feature = "controller-scripts"))]
    fn load_scripts(&mut self, _script_dirs: &[PathBuf]) {
        if !self.mapping.scripts.is_empty() {
            self.problem(
                "This build of DJCraft cannot run controller scripts; only the plain bindings \
                 and LED outputs of the mapping are active."
                    .to_string(),
            );
        }
    }

    #[cfg(feature = "controller-scripts")]
    fn load_scripts(&mut self, script_dirs: &[PathBuf]) {
        if self.mapping.scripts.is_empty() {
            return;
        }
        let mut rt = match runtime::Runtime::new() {
            Ok(rt) => rt,
            Err(error) => {
                self.problem(format!("The script engine did not start: {error}"));
                return;
            }
        };
        for (name, value) in self.mapping.settings.clone() {
            if let Err(error) = rt.set_setting(&name, &value) {
                self.problem(format!("Setting {name}: {error}"));
            }
        }
        // Mixxx loads its helper script for every mapping, listed or not.
        let mut scripts = self.mapping.scripts.clone();
        if !scripts.iter().any(|s| s.filename == COMMON_SCRIPT) {
            scripts.insert(
                0,
                ScriptFile {
                    filename: COMMON_SCRIPT.to_string(),
                    prefix: String::new(),
                },
            );
        }
        for script in scripts {
            let found = std::iter::once(&self.mapping.folder)
                .chain(script_dirs)
                .map(|dir| dir.join(&script.filename))
                .find(|path| path.is_file());
            let Some(path) = found else {
                self.problem(format!(
                    "Script file {} not found (looked next to the mapping and in the Mixxx \
                     controller folders)",
                    script.filename
                ));
                continue;
            };
            match std::fs::read(&path) {
                Ok(bytes) => match rt.load_script(&String::from_utf8_lossy(&bytes)) {
                    Ok(()) => self.scripts_loaded.push(script.filename.clone()),
                    Err(error) => self.problem(format!("{}: {error}", script.filename)),
                },
                Err(error) => self.problem(format!("{}: {error}", path.display())),
            }
        }
        for index in 0..self.mapping.inputs.len() {
            let input = &self.mapping.inputs[index];
            if !input.options.script {
                continue;
            }
            match rt.bind(&input.key) {
                Ok(handler) => self.handlers[index] = Some(handler),
                Err(error) => {
                    let text = format!("Binding {}: {error}", input.key);
                    self.problem(text);
                }
            }
        }
        self.runtime = Some(rt);
    }

    /// Reads the mixer once and runs every script's `init`. Called by the first `tick` if not
    /// before.
    pub fn start(&mut self, orch: &mut DjOrchestrator) -> Vec<HostAction> {
        if self.started {
            return Vec::new();
        }
        self.started = true;
        self.refresh(orch);
        #[cfg(feature = "controller-scripts")]
        {
            let name = self.mapping.name.clone();
            for script in self.mapping.scripts.clone() {
                if script.prefix.is_empty() {
                    continue;
                }
                let outcome = match &mut self.runtime {
                    Some(rt) => rt.call(&script.prefix, "init", &name),
                    None => Ok(false),
                };
                if let Err(error) = outcome {
                    self.problem(error);
                }
            }
        }
        self.settle(orch)
    }

    /// Runs every script's `shutdown`, which usually switches the LEDs off. The bytes to send
    /// are in [`ScriptSession::take_midi_out`] afterwards.
    pub fn shutdown(&mut self, orch: &mut DjOrchestrator) {
        #[cfg(feature = "controller-scripts")]
        {
            for script in self.mapping.scripts.clone() {
                if script.prefix.is_empty() {
                    continue;
                }
                if let Some(rt) = &mut self.runtime {
                    let _ = rt.call(&script.prefix, "shutdown", "");
                }
            }
        }
        let _ = self.settle(orch);
        for (index, output) in self.mapping.outputs.iter().enumerate() {
            if self.last_led[index].is_some_and(|byte| byte != output.off) {
                self.midi_out
                    .push(vec![output.status, output.midino, output.off]);
                self.last_led[index] = Some(output.off);
            }
        }
        self.started = false;
    }

    fn stored(&self, group: &str, key: &str) -> f64 {
        self.values
            .get(&(group.to_string(), key.to_string()))
            .copied()
            .unwrap_or(0.0)
    }

    /// Copies the mixer state into the control values.
    fn refresh(&mut self, orch: &DjOrchestrator) {
        let mut changed = Vec::new();
        let values = &self.values;
        self.bridge.read_all(orch, |group, key, value| {
            let slot = (group.to_string(), key.to_string());
            if values.get(&slot) != Some(&value) {
                changed.push((slot, value));
            }
        });
        for ((group, key), value) in changed {
            #[cfg(feature = "controller-scripts")]
            if let Some(rt) = &mut self.runtime {
                rt.set_external(&group, &key, value);
            }
            self.values.insert((group, key), value);
        }
    }

    /// Writes one control into the mixer.
    fn write(
        &mut self,
        orch: &mut DjOrchestrator,
        group: &str,
        key: &str,
        value: f64,
        actions: &mut Vec<HostAction>,
    ) {
        self.values
            .insert((group.to_string(), key.to_string()), value);
        for effect in self.bridge.apply(orch, group, key, value) {
            match effect {
                Effect::Command(command) => {
                    if let Err(error) = orch.dispatch(command) {
                        self.problem(format!("{group} {key}: {error}"));
                    }
                }
                Effect::Host(action) => actions.push(action),
            }
        }
    }

    /// Lets the scripts react to changes until nothing moves any more, and applies what they
    /// wrote.
    #[cfg_attr(not(feature = "controller-scripts"), allow(unused_mut))]
    fn settle(&mut self, orch: &mut DjOrchestrator) -> Vec<HostAction> {
        let mut actions = Vec::new();
        #[cfg(feature = "controller-scripts")]
        for _round in 0..8 {
            let Some(rt) = &mut self.runtime else {
                break;
            };
            let (fired, writes, midi) = rt.flush_all();
            self.midi_out.extend(midi);
            if !fired && writes.is_empty() {
                break;
            }
            for (group, key, value) in writes {
                self.write(orch, &group, &key, value, &mut actions);
            }
            self.refresh(orch);
        }
        #[cfg(not(feature = "controller-scripts"))]
        let _ = &orch;
        actions
    }

    /// Handles one incoming MIDI message.
    pub fn handle_midi(&mut self, orch: &mut DjOrchestrator, message: &[u8]) -> Vec<HostAction> {
        let Some(&status) = message.first().filter(|s| (0x80..0xf0).contains(*s)) else {
            return Vec::new();
        };
        let mut actions = self.start(orch);
        let data1 = message.get(1).copied().unwrap_or(0) & 0x7f;
        let data2 = message.get(2).copied().unwrap_or(0) & 0x7f;
        let pitch_bend = status & 0xf0 == 0xe0;
        let bound: Vec<usize> = if pitch_bend {
            // A pitch bend message has no control number; its two bytes are the value.
            (0..self.mapping.inputs.len())
                .filter(|i| self.mapping.inputs[*i].status == status)
                .collect()
        } else {
            self.by_message
                .get(&(status, data1))
                .cloned()
                .unwrap_or_default()
        };
        for index in bound {
            let input = self.mapping.inputs[index].clone();
            if input.options.script {
                #[cfg(feature = "controller-scripts")]
                if let (Some(rt), Some(handler)) = (&mut self.runtime, self.handlers[index]) {
                    rt.input(handler, status, data1, data2, &input.group);
                }
                continue;
            }
            self.plain_input(orch, &input, status, data1, data2, &mut actions);
        }
        actions.extend(self.settle(orch));
        actions
    }

    /// A binding that names a control directly.
    fn plain_input(
        &mut self,
        orch: &mut DjOrchestrator,
        input: &InputBinding,
        status: u8,
        data1: u8,
        data2: u8,
        actions: &mut Vec<HostAction>,
    ) {
        let (group, key) = (input.group.as_str(), input.key.as_str());
        let options = &input.options;
        let current = self.stored(group, key);
        let previous = controls::value_to_parameter(group, key, current) * 127.0;
        let released = status & 0xf0 == 0x80;
        let midi_value = if options.fourteen_bit_msb || options.fourteen_bit_lsb {
            let slot = (group.to_string(), key.to_string());
            match self.pending_14bit.remove(&slot) {
                Some((was_msb, other)) if was_msb != options.fourteen_bit_msb => {
                    let (msb, lsb) = if was_msb {
                        (other, data2)
                    } else {
                        (data2, other)
                    };
                    (f64::from((u16::from(msb) << 7) | u16::from(lsb)) / 128.0).min(127.0)
                }
                _ => {
                    self.pending_14bit
                        .insert(slot, (options.fourteen_bit_msb, data2));
                    return;
                }
            }
        } else if status & 0xf0 == 0xe0 {
            (f64::from((u16::from(data2) << 7) | u16::from(data1)) / 128.0).min(127.0)
        } else {
            compute_value(options, previous, f64::from(data2))
        };
        let pressed = !released && midi_value > 0.0;
        let value = match controls::control_kind(key) {
            ControlKind::Toggle => {
                if !pressed {
                    return;
                }
                f64::from(current <= 0.0)
            }
            ControlKind::Push => f64::from(pressed),
            ControlKind::Pot => {
                // 64 is the exact middle of a 7-bit knob, 127 its end.
                let parameter = if midi_value > 64.0 {
                    (midi_value - 1.0) / 126.0
                } else {
                    midi_value / 128.0
                };
                controls::parameter_to_value(group, key, parameter)
            }
            ControlKind::Raw => {
                let byte = f64::from(data2);
                if options.diff || options.select_knob || options.herc_jog {
                    if byte >= 64.0 {
                        byte - 128.0
                    } else {
                        byte
                    }
                } else if options.spread64 || options.rot64 || options.rot64_inv {
                    byte - 64.0
                } else {
                    midi_value
                }
            }
        };
        #[cfg(feature = "controller-scripts")]
        if let Some(rt) = &mut self.runtime {
            rt.set_external(group, key, value);
        }
        self.write(orch, group, key, value, actions);
    }

    /// Call once per frame with a monotonic clock in milliseconds.
    pub fn tick(&mut self, orch: &mut DjOrchestrator, now_ms: f64) -> Vec<HostAction> {
        let mut actions = self.start(orch);
        self.bridge.tick(orch);
        self.refresh(orch);
        #[cfg(feature = "controller-scripts")]
        if let Some(rt) = &mut self.runtime {
            rt.tick(now_ms);
        }
        #[cfg(not(feature = "controller-scripts"))]
        let _ = now_ms;
        actions.extend(self.settle(orch));
        self.refresh(orch);
        for (index, output) in self.mapping.outputs.iter().enumerate() {
            let value = self
                .values
                .get(&(output.group.clone(), output.key.clone()))
                .copied()
                .unwrap_or(0.0);
            let byte = if value >= output.minimum && value <= output.maximum {
                output.on
            } else {
                output.off
            };
            if self.last_led[index] != Some(byte) && byte != 0xff {
                self.midi_out.push(vec![output.status, output.midino, byte]);
                self.last_led[index] = Some(byte);
            }
        }
        actions
    }

    /// MIDI messages to send to the controller since the last call.
    pub fn take_midi_out(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.midi_out)
    }

    /// Operates every bound control once (buttons pressed and released, knobs turned through
    /// their range), lets a second of timers run and shuts down. For checking a mapping without
    /// the controller. Returns how many messages went in and how many came out.
    pub fn exercise(&mut self, orch: &mut DjOrchestrator) -> (usize, usize) {
        let mut now_ms = 0.0;
        let (mut sent, mut received) = (0, 0);
        self.tick(orch, now_ms);
        let mut bound: Vec<(u8, u8)> = self.by_message.keys().copied().collect();
        bound.sort_unstable();
        for (status, number) in bound {
            let values: &[u8] = match status & 0xf0 {
                0x90 => &[127, 0],
                0xb0 => &[1, 127, 64, 65, 63, 0],
                0xe0 => &[64],
                _ => &[0],
            };
            for value in values {
                let _ = self.handle_midi(orch, &[status, number, *value]);
                sent += 1;
            }
            now_ms += 20.0;
            self.tick(orch, now_ms);
            received += self.take_midi_out().len();
        }
        for _ in 0..50 {
            now_ms += 20.0;
            self.tick(orch, now_ms);
        }
        self.shutdown(orch);
        received += self.take_midi_out().len();
        (sent, received)
    }

    pub fn mapping(&self) -> &ScriptMapping {
        &self.mapping
    }

    #[cfg_attr(not(feature = "controller-scripts"), allow(unused_mut))]
    pub fn report(&self) -> SessionReport {
        let mut report = SessionReport {
            name: self.mapping.name.clone(),
            inputs: self.mapping.inputs.len(),
            outputs: self.mapping.outputs.len(),
            script_inputs: self
                .mapping
                .inputs
                .iter()
                .filter(|i| i.options.script)
                .count(),
            scripts_loaded: self.scripts_loaded.clone(),
            scripts_running: false,
            problems: self.problems.clone(),
            unknown_controls: self.bridge.unknown_controls(),
            log: Vec::new(),
        };
        #[cfg(feature = "controller-scripts")]
        if let Some(rt) = &self.runtime {
            report.scripts_running = rt.alive();
            report.log = rt.log();
            if !report.scripts_running {
                report.problems.push(
                    "The script engine stopped after a fault. Load the mapping again to restart it."
                        .to_string(),
                );
            }
        }
        report
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
