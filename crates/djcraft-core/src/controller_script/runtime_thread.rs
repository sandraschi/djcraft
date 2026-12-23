//! Runs the script engine on a thread of its own.
//!
//! Scripts are other people's code. A script that calls itself without end needs far more
//! stack than an application's main thread has, and a stack overflow ends the whole process.
//! The engine thread has a large stack, and a fault in the engine stops this thread only: the
//! mapping goes quiet and the mixer keeps playing.

use std::sync::mpsc::{channel, Sender};

use super::Engine;

/// Stack for the engine thread. Reserved address space; memory is used only as far as a script
/// really recurses.
const STACK_BYTES: usize = 256 * 1024 * 1024;

type Job = Box<dyn FnOnce(&mut Engine) + Send>;

/// Handle to the engine thread. Calls without a result are queued; calls with a result wait
/// for everything queued before them.
pub(in crate::controller_script) struct Runtime {
    jobs: Sender<Job>,
}

impl Runtime {
    pub(in crate::controller_script) fn new() -> Result<Self, String> {
        let (jobs, inbox) = channel::<Job>();
        let (ready, started) = channel::<Result<(), String>>();
        std::thread::Builder::new()
            .name("djcraft-controller-script".to_string())
            .stack_size(STACK_BYTES)
            .spawn(move || {
                let mut engine = match Engine::new() {
                    Ok(engine) => {
                        let _ = ready.send(Ok(()));
                        engine
                    }
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                while let Ok(job) = inbox.recv() {
                    job(&mut engine);
                }
            })
            .map_err(|e| e.to_string())?;
        started
            .recv()
            .map_err(|_| "the script engine thread stopped".to_string())??;
        Ok(Self { jobs })
    }

    fn post(&self, job: impl FnOnce(&mut Engine) + Send + 'static) {
        let _ = self.jobs.send(Box::new(job));
    }

    /// `None` when the engine thread is gone.
    fn ask<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Engine) -> T + Send + 'static,
    ) -> Option<T> {
        let (answer, result) = channel();
        self.post(move |engine| {
            let _ = answer.send(job(engine));
        });
        result.recv().ok()
    }

    fn ask_result<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Engine) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        self.ask(job)
            .unwrap_or_else(|| Err("the script engine stopped".to_string()))
    }

    /// False once the engine thread has stopped after a fault.
    pub(in crate::controller_script) fn alive(&self) -> bool {
        self.ask(|_| ()).is_some()
    }

    pub(in crate::controller_script) fn load_script(&mut self, source: &str) -> Result<(), String> {
        let source = source.to_string();
        self.ask_result(move |e| e.load_script(&source))
    }

    pub(in crate::controller_script) fn set_setting(
        &mut self,
        name: &str,
        json: &str,
    ) -> Result<(), String> {
        let (name, json) = (name.to_string(), json.to_string());
        self.ask_result(move |e| e.set_setting(&name, &json))
    }

    pub(in crate::controller_script) fn bind(&mut self, expression: &str) -> Result<usize, String> {
        let expression = expression.to_string();
        self.ask_result(move |e| e.bind(&expression))
    }

    pub(in crate::controller_script) fn call(
        &mut self,
        prefix: &str,
        name: &str,
        first: &str,
    ) -> Result<bool, String> {
        let (prefix, name, first) = (prefix.to_string(), name.to_string(), first.to_string());
        self.ask_result(move |e| e.call(&prefix, &name, &first))
    }

    pub(in crate::controller_script) fn input(
        &mut self,
        handler: usize,
        status: u8,
        control: u8,
        value: u8,
        group: &str,
    ) {
        let group = group.to_string();
        self.post(move |e| e.input(handler, status, control, value, &group));
    }

    pub(in crate::controller_script) fn set_external(
        &mut self,
        group: &str,
        key: &str,
        value: f64,
    ) {
        let (group, key) = (group.to_string(), key.to_string());
        self.post(move |e| e.set_external(&group, &key, value));
    }

    pub(in crate::controller_script) fn tick(&mut self, now_ms: f64) {
        self.post(move |e| e.tick(now_ms));
    }

    /// Runs the listeners of changed controls and returns whether any ran, with what the
    /// scripts wrote and sent since the last call.
    #[allow(clippy::type_complexity)]
    pub(in crate::controller_script) fn flush_all(
        &mut self,
    ) -> (bool, Vec<(String, String, f64)>, Vec<Vec<u8>>) {
        self.ask(|e| (e.flush(), e.take_writes(), e.take_midi()))
            .unwrap_or_default()
    }

    pub(in crate::controller_script) fn log(&self) -> Vec<String> {
        self.ask(|e| e.log()).unwrap_or_default()
    }

    #[cfg(test)]
    pub(in crate::controller_script) fn flush(&mut self) -> bool {
        self.ask(|e| e.flush()).unwrap_or_default()
    }

    #[cfg(test)]
    pub(in crate::controller_script) fn take_writes(&mut self) -> Vec<(String, String, f64)> {
        self.ask(|e| e.take_writes()).unwrap_or_default()
    }

    #[cfg(test)]
    pub(in crate::controller_script) fn take_midi(&mut self) -> Vec<Vec<u8>> {
        self.ask(|e| e.take_midi()).unwrap_or_default()
    }

    #[cfg(test)]
    pub(in crate::controller_script) fn error_count(&self) -> usize {
        self.ask(|e| e.error_count()).unwrap_or_default()
    }

    #[cfg(test)]
    pub(super) fn host<T: Default + Send + 'static>(
        &self,
        action: impl FnOnce(&mut super::Host) -> T + Send + 'static,
    ) -> T {
        self.ask(move |e| e.host(action)).unwrap_or_default()
    }
}
