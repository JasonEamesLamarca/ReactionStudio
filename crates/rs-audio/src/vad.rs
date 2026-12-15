//! Energy + speech-band voice activity detection (20 ms frames).
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VadParams {
    /// Frame RMS above this (dBFS) can be speech.
    pub threshold_db: f32,
    /// Shorter voiced runs are ignored.
    pub min_speech_ms: u32,
    /// Voice is held this long after the last voiced frame; gaps shorter than this are bridged.
    pub hangover_ms: u32,
}

impl Default for VadParams {
    fn default() -> Self {
        VadParams {
            threshold_db: -45.0,
            min_speech_ms: 200,
            hangover_ms: 300,
        }
    }
}

/// RBJ biquad.
#[derive(Clone, Copy)]
pub(crate) struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    pub(crate) fn highpass(sr: u32, hz: f32) -> Self {
        Self::rbj(sr, hz, true)
    }
    pub(crate) fn lowpass(sr: u32, hz: f32) -> Self {
        Self::rbj(sr, hz, false)
    }
    fn rbj(sr: u32, hz: f32, high: bool) -> Self {
        let w = 2.0 * std::f32::consts::PI * hz / sr as f32;
        let (c, s) = (w.cos(), w.sin());
        let alpha = s * std::f32::consts::FRAC_1_SQRT_2; // sin(w) / (2Q), Q = 1/sqrt(2)
        let a0 = 1.0 + alpha;
        let b = if high {
            [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0]
        } else {
            [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0]
        };
        Biquad {
            b: b.map(|v| v / a0),
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }
    pub(crate) fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Sample ranges containing voice (end includes the hangover, clamped to the input).
pub fn detect_voice(samples: &[f32], sr: u32, p: &VadParams) -> Vec<Range<usize>> {
    let frame = (sr / 50) as usize;
    let (mut hp, mut lp) = (Biquad::highpass(sr, 300.0), Biquad::lowpass(sr, 3400.0));
    let mut voiced = Vec::with_capacity(samples.len() / frame + 1);
    for chunk in samples.chunks(frame) {
        let (mut total, mut band) = (0.0f64, 0.0f64);
        for &x in chunk {
            let y = lp.run(hp.run(x));
            total += (x as f64) * (x as f64);
            band += (y as f64) * (y as f64);
        }
        let rms_db = 10.0 * (total / chunk.len() as f64).max(1e-20).log10();
        voiced.push(rms_db > p.threshold_db as f64 && band > 0.5 * total);
    }
    let hang = (p.hangover_ms as usize * sr as usize / 1000).div_ceil(frame);
    let min_frames = (p.min_speech_ms as usize * sr as usize / 1000).div_ceil(frame);
    // runs of voiced frames, bridging gaps shorter than the hangover
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (i, &v) in voiced.iter().enumerate() {
        if !v {
            continue;
        }
        match runs.last_mut() {
            Some(r) if i - r.1 <= hang => r.1 = i + 1,
            _ => runs.push((i, i + 1)),
        }
    }
    runs.into_iter()
        .filter(|&(a, b)| b - a >= min_frames)
        .map(|(a, b)| a * frame..((b + hang) * frame).min(samples.len()))
        .collect()
}
