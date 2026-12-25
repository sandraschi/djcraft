#![forbid(unsafe_code)]
//! `--frame-times <n>`: draws `n` frames, prints how long the processor worked on each, and
//! closes. For comparing skins and layouts; use a release build.

/// Frames at the start that are left out: fonts, textures and first layout are made there.
const WARM_UP: usize = 60;

pub(crate) struct FrameTimes {
    wanted: usize,
    seen: usize,
    millis: Vec<f32>,
    done: bool,
}

impl FrameTimes {
    pub(crate) fn new(wanted: usize) -> Self {
        Self {
            wanted: wanted.max(1),
            seen: 0,
            millis: Vec::new(),
            done: false,
        }
    }

    /// Notes the time of the frame before this one; a line of figures once enough are in.
    pub(crate) fn note(&mut self, seconds: Option<f32>) -> Option<String> {
        self.seen += 1;
        if self.seen > WARM_UP {
            self.millis.extend(seconds.map(|s| s * 1000.0));
        }
        if self.done || self.millis.len() < self.wanted {
            return None;
        }
        self.done = true;
        Some(summary(&mut self.millis))
    }
}

fn summary(millis: &mut [f32]) -> String {
    millis.sort_by(f32::total_cmp);
    let at = |share: f32| {
        let last = millis.len().saturating_sub(1);
        millis
            .get((last as f32 * share).round() as usize)
            .copied()
            .unwrap_or(0.0)
    };
    let mean = millis.iter().sum::<f32>() / millis.len().max(1) as f32;
    format!(
        "frames {} | mean {mean:.2} ms | median {:.2} | p95 {:.2} | p99 {:.2} | max {:.2}",
        millis.len(),
        at(0.5),
        at(0.95),
        at(0.99),
        at(1.0)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_frames_are_left_out_and_the_figures_are_right() {
        let mut times = FrameTimes::new(100);
        for _ in 0..WARM_UP {
            assert!(times.note(Some(9.0)).is_none());
        }
        for ms in 1..100 {
            assert!(times.note(Some(ms as f32 / 1000.0)).is_none());
        }
        let line = times.note(Some(0.1)).expect("enough frames");
        assert!(times.note(Some(0.1)).is_none(), "said only once");
        assert_eq!(
            line,
            "frames 100 | mean 50.50 ms | median 51.00 | p95 95.00 | p99 99.00 | max 100.00"
        );
    }
}
