//! Master-bus insert from storytold `craft-audio-dsp`.
//!
//! `simple_eq` (flat at its defaults) then `compressor`, then a BS.1770 meter
//! on the signal the caller passes to [`StorytoldMaster::meter_frame`].
//! Effects are built in [`StorytoldMaster::new`]. The per-frame methods do not allocate.

use craft_audio_dsp::{create_effect, AudioEffect, LoudnessMeter};

pub struct StorytoldMaster {
    eq: Option<Box<dyn AudioEffect>>,
    compressor: Option<Box<dyn AudioEffect>>,
    meter: LoudnessMeter,
    integrated_lufs: f64,
}

impl StorytoldMaster {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(1_000.0);
        let mut compressor = create_effect("compressor", sr, 2);
        if let Some(comp) = compressor.as_mut() {
            // Peak catcher. A -20 dB default would squash deck tones the mixer tests measure.
            let _ = comp.set_param("threshold", -3.0);
            let _ = comp.set_param("knee", 0.0);
            let _ = comp.set_param("ratio", 4.0);
        }
        Self {
            eq: create_effect("simple_eq", sr, 2),
            compressor,
            meter: LoudnessMeter::new(f64::from(sr), 2),
            integrated_lufs: f64::NEG_INFINITY,
        }
    }

    /// One stereo frame through the flat EQ and the compressor. Does not allocate.
    pub fn process_frame(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut l = [left];
        let mut r = [right];
        if let Some(eq) = self.eq.as_mut() {
            eq.process(&mut [&mut l[..], &mut r[..]]);
        }
        if let Some(comp) = self.compressor.as_mut() {
            comp.process(&mut [&mut l[..], &mut r[..]]);
        }
        (l[0], r[0])
    }

    /// Feed the post-limiter master into the loudness meter. Does not allocate.
    pub fn meter_frame(&mut self, left: f32, right: f32) {
        let l = [left];
        let r = [right];
        self.meter.process(&[&l[..], &r[..]]);
        self.integrated_lufs = self.meter.integrated();
    }

    pub fn integrated_lufs(&self) -> f64 {
        self.integrated_lufs
    }
}

#[cfg(test)]
mod tests {
    use super::StorytoldMaster;

    #[test]
    fn loud_sine_peak_falls() {
        let mut bus = StorytoldMaster::new(48_000.0);
        let mut dry_peak = 0.0f32;
        let mut wet_peak = 0.0f32;
        for n in 0..9_600 {
            let x = (n as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.9;
            dry_peak = dry_peak.max(x.abs());
            let (l, r) = bus.process_frame(x, x);
            if n > 4_800 {
                wet_peak = wet_peak.max(l.abs().max(r.abs()));
            }
            assert!(l.is_finite() && r.is_finite());
        }
        assert!(wet_peak < dry_peak);
    }

    #[test]
    fn silence_stays_near_silence() {
        let mut bus = StorytoldMaster::new(48_000.0);
        for _ in 0..256 {
            let (l, r) = bus.process_frame(0.0, 0.0);
            bus.meter_frame(l, r);
            assert!(l.abs() < 1.0e-5 && r.abs() < 1.0e-5);
            assert!(bus.integrated_lufs().is_finite() || bus.integrated_lufs().is_infinite());
        }
    }
}
