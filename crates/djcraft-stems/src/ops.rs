//! Stem operations shared by `djcraft-cli` and `djcraft-mcp`, so both surfaces behave the same.
//! Every function returns JSON for direct printing / MCP tool results.

use crate::shared::{library::stems_path, paths, SAMPLE_RATE};
use crate::{audio, cache, live, Quality, Separator};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Cross-process lock file (`<data_dir>/heavy.lock`) serializing GPU/heavy stem separation
/// across the desktop app, CLI, and MCP server so DirectML VRAM never collides.
pub struct HeavyLock {
    path: PathBuf,
}

impl HeavyLock {
    /// Acquire `heavy.lock` (blocking briefly up to `timeout` if another process holds it).
    pub fn acquire(timeout: Duration) -> Result<Self> {
        let dir = paths::data_dir();
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("heavy.lock");
        let deadline = Instant::now() + timeout;
        loop {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut f) => {
                    let _ = writeln!(f, "pid={}", std::process::id());
                    return Ok(Self { path });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    // Recover stale lock files older than 15 minutes (crashed process)
                    if let Ok(meta) = std::fs::metadata(&path) {
                        if let Ok(modified) = meta.modified() {
                            if modified.elapsed().unwrap_or_default() > Duration::from_secs(900) {
                                let _ = std::fs::remove_file(&path);
                                continue;
                            }
                        }
                    }
                    if Instant::now() >= deadline {
                        anyhow::bail!(
                            "Another DJCraft process holds {} (GPU separation busy)",
                            path.display()
                        );
                    }
                    std::thread::sleep(Duration::from_millis(120));
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
}

impl Drop for HeavyLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Where the models are looked for and whether separation can run.
pub fn models_status() -> Value {
    let dir = paths::models_dir();
    let mut files: Vec<Value> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    let size = e.metadata().ok()?.len();
                    Some(json!({ "file": name, "bytes": size }))
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort_by(|a, b| a["file"].as_str().cmp(&b["file"].as_str()));
    // models-v2 and later carry PACK.json; a pack without it is v1 (DirectML computes it wrongly,
    // so separation falls back to the CPU on Windows).
    let pack: Option<Value> = std::fs::read_to_string(dir.join("PACK.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());
    let directml_safe = pack
        .as_ref()
        .and_then(|p| p.get("directml_safe"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    json!({
        "models_dir": dir,
        "installed": paths::has_models(&dir),
        "pack": pack.as_ref().and_then(|p| p.get("pack")).cloned().unwrap_or_else(|| json!("models-v1 or unknown")),
        "directml_safe": directml_safe,
        "note": if directml_safe { "GPU (DirectML) separation available on Windows" } else { "Install models-v2 for GPU separation; this pack runs on the CPU only" },
        "files": files,
        "download": "https://github.com/sandraschi/djcraft/releases/tag/models-v2",
        "override_env": "DJCRAFT_MODELS",
    })
}

/// Cache state of one audio file.
pub fn stems_status(path: &Path) -> Result<Value> {
    let hash = live::content_hash(path)?;
    let cache_path = stems_path(&hash);
    let exists = cache_path.is_file();
    let partial = if exists {
        cache::read_partial_chunks(&cache_path).ok().flatten()
    } else {
        None
    };
    let model = if exists {
        cache::read_model_name(&cache_path).ok().flatten()
    } else {
        None
    };
    Ok(json!({
        "file": path,
        "content_hash": hash,
        "cache_path": cache_path,
        "cached": exists && partial.is_none(),
        "partial_chunks": partial.map(|c| c.len()),
        "model": model,
    }))
}

/// Separate a file completely (blocking) and cache the stems. A complete cache is reused unless
/// `force` is set. `progress` receives 0..1 and returns false to cancel.
pub fn separate_file(
    path: &Path,
    quality: Quality,
    force: bool,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<Value> {
    let hash = live::content_hash(path)?;
    let cache_path = stems_path(&hash);
    if !force && cache_path.is_file() && matches!(cache::read_partial_chunks(&cache_path), Ok(None))
    {
        return Ok(json!({
            "file": path,
            "cache_path": cache_path,
            "cached": true,
            "model": cache::read_model_name(&cache_path).ok().flatten(),
        }));
    }
    let _lock = HeavyLock::acquire(Duration::from_secs(30))?;
    let t0 = Instant::now();
    let input = audio::decode_file(path, SAMPLE_RATE)
        .with_context(|| format!("decode {}", path.display()))?;
    let t_decode = t0.elapsed().as_secs_f64();
    let t1 = Instant::now();
    let sep = Separator::new(quality)?;
    let t_load = t1.elapsed().as_secs_f64();
    let t2 = Instant::now();
    let stems = sep.separate(&input, progress)?;
    let t_sep = t2.elapsed().as_secs_f64();
    std::fs::create_dir_all(paths::stems_dir())?;
    cache::save_stems_with_model(&cache_path, &stems, sep.model_name())?;
    let seconds = input.duration();
    Ok(json!({
        "file": path,
        "cache_path": cache_path,
        "cached": false,
        "model": sep.model_name(),
        "backend": sep.backend_name(),
        "audio_seconds": seconds,
        "decode_seconds": t_decode,
        "model_load_seconds": t_load,
        "separate_seconds": t_sep,
        "realtime_factor": if t_sep > 0.0 { seconds / t_sep } else { 0.0 },
    }))
}

/// Parse a quality name (`fast`, `high`, `ultra`, `best`).
pub fn parse_quality(s: &str) -> Result<Quality> {
    Quality::parse(s).with_context(|| format!("unknown quality '{s}' (fast, high, ultra, best)"))
}

/// Summary returned by native DirectML/CPU batch stemming (replaces Python `demucs` batch path).
#[derive(Debug, Clone, Default)]
pub struct NativeBatchStemSummary {
    pub total: usize,
    pub stemmed: usize,
    pub skipped_existing: usize,
    pub failed: usize,
    pub backend: String,
    pub errors: Vec<String>,
}

const AUDIO_EXTS: &[&str] = &["mp3", "wav", "flac", "ogg", "m4a", "aac", "aiff", "aif"];

fn is_audio_file(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|ext| AUDIO_EXTS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Natively separate a list of audio files into the FLAC stem cache using `djcraft-stems`
/// (reuses one loaded `Separator` across the entire batch for maximum DirectML throughput).
pub fn batch_separate_files(paths: &[PathBuf], quality: Quality) -> Result<NativeBatchStemSummary> {
    let mut sum = NativeBatchStemSummary {
        total: paths.len(),
        ..Default::default()
    };
    if paths.is_empty() {
        return Ok(sum);
    }
    let _lock = HeavyLock::acquire(Duration::from_secs(30))?;
    std::fs::create_dir_all(paths::stems_dir())?;
    let mut sep: Option<Separator> = None;

    for p in paths {
        if !p.is_file() {
            sum.failed += 1;
            sum.errors.push(format!("Missing file: {}", p.display()));
            continue;
        }
        let hash = match live::content_hash(p) {
            Ok(h) => h,
            Err(e) => {
                sum.failed += 1;
                sum.errors.push(format!("{}: {e}", p.display()));
                continue;
            }
        };
        let cache_path = stems_path(&hash);
        if cache_path.is_file() && matches!(cache::read_partial_chunks(&cache_path), Ok(None)) {
            sum.skipped_existing += 1;
            continue;
        }
        let s = match sep.as_ref() {
            Some(existing) => existing,
            None => {
                let created = Separator::new(quality)?;
                sum.backend = created.backend_name().to_string();
                sep = Some(created);
                sep.as_ref().expect("just set")
            }
        };
        match audio::decode_file(p, SAMPLE_RATE)
            .and_then(|input| s.separate(&input, &mut |_| true))
            .and_then(|stems| cache::save_stems_with_model(&cache_path, &stems, s.model_name()))
        {
            Ok(()) => sum.stemmed += 1,
            Err(e) => {
                sum.failed += 1;
                sum.errors.push(format!("{}: {e}", p.display()));
            }
        }
    }
    Ok(sum)
}

/// Natively separate all audio files inside `dir` (non-recursive) via `djcraft-stems`.
pub fn batch_separate_folder(dir: &Path, quality: Quality) -> Result<NativeBatchStemSummary> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| format!("read dir {}", dir.display()))? {
        let path = entry?.path();
        if path.is_file() && is_audio_file(&path) {
            files.push(path);
        }
    }
    files.sort();
    batch_separate_files(&files, quality)
}

/// Copy `.onnx` model files and `PACK.json` from a user-selected directory into `models_dir()`.
pub fn install_model_pack_from_dir(src_dir: &Path) -> Result<usize> {
    let dst_dir = paths::models_dir();
    std::fs::create_dir_all(&dst_dir)?;
    let mut copied = 0usize;
    for entry in
        std::fs::read_dir(src_dir).with_context(|| format!("read {}", src_dir.display()))?
    {
        let p = entry?.path();
        if !p.is_file() {
            continue;
        }
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if name.ends_with(".onnx")
            || name.eq_ignore_ascii_case("PACK.json")
            || name.eq_ignore_ascii_case("SHA256SUMS.txt")
        {
            std::fs::copy(&p, dst_dir.join(name))
                .with_context(|| format!("copy {name} into {}", dst_dir.display()))?;
            copied += 1;
        }
    }
    if copied == 0 {
        anyhow::bail!(
            "No .onnx model files or PACK.json found in {}",
            src_dir.display()
        );
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heavy_lock_blocks_reentry_and_releases_on_drop() {
        let guard = HeavyLock::acquire(Duration::from_millis(50)).expect("first lock");
        let second = HeavyLock::acquire(Duration::from_millis(150));
        assert!(second.is_err(), "second lock must fail while first is held");
        drop(guard);
        let third = HeavyLock::acquire(Duration::from_millis(50));
        assert!(third.is_ok(), "lock must be acquirable after drop");
    }
}
