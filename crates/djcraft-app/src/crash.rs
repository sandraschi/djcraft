//! Crash log. A panic on any thread is written to disk before the default handler runs, so a
//! crash at a gig leaves evidence, and the next start can say where the log is.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

/// A panicking audio callback is caught and retried, so it can fire many times a second.
const MAX_LOGS_PER_RUN: u32 = 20;
const MARKER: &str = "last_crash.txt";

static LOGS_WRITTEN: AtomicU32 = AtomicU32::new(0);

fn crash_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)?;
    Some(base.join("djcraft").join("crash"))
}

fn panic_message(info: &std::panic::PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic payload".to_string()
    }
}

fn write_log(info: &std::panic::PanicHookInfo<'_>) -> Option<PathBuf> {
    let n = LOGS_WRITTEN.fetch_add(1, Ordering::Relaxed);
    if n >= MAX_LOGS_PER_RUN {
        return None;
    }
    let dir = crash_dir()?;
    fs::create_dir_all(&dir).ok()?;
    let now = chrono::Local::now();
    let path = dir.join(format!("crash-{}-{n:02}.log", now.format("%Y%m%d_%H%M%S")));
    let thread = std::thread::current();
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_else(|| "unknown location".to_string());
    let mut file = fs::File::create(&path).ok()?;
    writeln!(file, "DJCraft {} crash log", env!("CARGO_PKG_VERSION")).ok()?;
    writeln!(file, "time:     {}", now.to_rfc3339()).ok()?;
    writeln!(file, "os:       {}", std::env::consts::OS).ok()?;
    writeln!(file, "thread:   {}", thread.name().unwrap_or("unnamed")).ok()?;
    writeln!(file, "location: {location}").ok()?;
    writeln!(file, "message:  {}", panic_message(info)).ok()?;
    writeln!(file).ok()?;
    writeln!(file, "{}", std::backtrace::Backtrace::force_capture()).ok()?;
    let _ = fs::write(dir.join(MARKER), path.to_string_lossy().as_bytes());
    Some(path)
}

/// Install the crash-log panic hook. The previous hook still runs afterwards.
pub fn install() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(path) = write_log(info) {
            eprintln!("[djcraft] crash log written to {}", path.display());
        }
        previous(info);
    }));
}

/// Path of the crash log the previous run left, if any. Reported once: the marker is removed.
pub fn take_last_crash() -> Option<String> {
    let marker = crash_dir()?.join(MARKER);
    let path = fs::read_to_string(&marker).ok()?;
    let _ = fs::remove_file(&marker);
    let path = path.trim().to_string();
    (!path.is_empty()).then_some(path)
}
