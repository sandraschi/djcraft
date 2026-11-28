//! Compare GPU (DirectML) and CPU separation of the same real audio.
//!
//! ```text
//! cargo run --release -p djcraft-stems --example gpu_compare -- <audio file> [seconds] [fast|high]
//! ```
//! Prints per-stem SDR of the DirectML stems against the CPU stems, peaks, non-finite counts and
//! timings. Unlike the built-in DirectML self-check (random tensors), this uses real music.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // developer tool

use anyhow::{Context, Result};
use djcraft_stems::{BackendKind, Quality, Separator};
use std::time::Instant;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let input = args
        .next()
        .context("usage: gpu_compare <audio file> [seconds] [fast|high]")?;
    let seconds: f64 = args.next().map(|s| s.parse()).transpose()?.unwrap_or(20.0);
    let quality = args
        .next()
        .and_then(|q| Quality::parse(&q))
        .unwrap_or(Quality::Fast);

    let mut audio = djcraft_stems::audio::decode_file(input.as_ref(), 44_100)?;
    let n = ((seconds * 44_100.0) as usize).min(audio.frames());
    audio.left.truncate(n);
    audio.right.truncate(n);
    println!("input: {input}, {seconds} s, {quality:?}");

    let dir = djcraft_stems::shared::paths::models_dir();
    let mut results = Vec::new();
    for kind in [BackendKind::Ort, BackendKind::DirectMl] {
        let mut opts = quality.options();
        opts.backend = kind;
        let t = Instant::now();
        let sep = match Separator::with_options(&dir, opts) {
            Ok(s) => s,
            Err(e) => {
                println!("{kind:?}: load failed: {e:#}");
                continue;
            }
        };
        let load = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let stems = sep.separate(&audio, &mut |_| true)?;
        let run = t.elapsed().as_secs_f64();
        println!(
            "{kind:?} [{}]: load {load:.2} s, separate {run:.2} s ({:.1}x realtime)",
            sep.backend_name(),
            seconds / run
        );
        results.push((kind, stems));
    }
    if results.len() == 2 {
        let names = ["drums", "bass", "other", "vocals"];
        let (cpu, gpu) = (&results[0].1, &results[1].1);
        for s in 0..4 {
            let (cl, cr) = &cpu.stems[s];
            let (gl, gr) = &gpu.stems[s];
            let mut sig = 0f64;
            let mut err = 0f64;
            let mut nonfinite = 0usize;
            let mut gpeak = 0f32;
            let mut cpeak = 0f32;
            for i in 0..cl.len().min(gl.len()) {
                for (c, g) in [(cl[i], gl[i]), (cr[i], gr[i])] {
                    if !g.is_finite() {
                        nonfinite += 1;
                        continue;
                    }
                    sig += (c as f64).powi(2);
                    err += (c as f64 - g as f64).powi(2);
                    gpeak = gpeak.max(g.abs());
                    cpeak = cpeak.max(c.abs());
                }
            }
            let sdr = 10.0 * (sig / err.max(1e-30)).log10();
            println!("  {:<6} SDR gpu-vs-cpu {sdr:7.1} dB   peak cpu {cpeak:.3} gpu {gpeak:.3}   non-finite {nonfinite}", names[s]);
        }
    }
    Ok(())
}
