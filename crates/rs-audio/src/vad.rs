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

/// Streaming per-frame voice decisions (20 ms frames).
pub struct VadFrames {
    p: VadParams,
    sr: u32,
    frame: usize,
    hp: Biquad,
    lp: Biquad,
    total: f64,
    band: f64,
    n: usize,
    /// Per frame: RMS in dBFS and whether most of the energy is in the speech band.
    frames: Vec<(f32, bool)>,
}

impl VadFrames {
    pub fn new(sr: u32, p: &VadParams) -> Self {
        VadFrames {
            p: *p,
            sr,
            frame: (sr / 50) as usize,
            hp: Biquad::highpass(sr, 300.0),
            lp: Biquad::lowpass(sr, 3400.0),
            total: 0.0,
            band: 0.0,
            n: 0,
            frames: Vec::new(),
        }
    }

    pub fn push(&mut self, samples: &[f32]) {
        for &x in samples {
            let y = self.lp.run(self.hp.run(x));
            self.total += (x as f64) * (x as f64);
            self.band += (y as f64) * (y as f64);
            self.n += 1;
            if self.n == self.frame {
                self.end_frame();
            }
        }
    }

    fn end_frame(&mut self) {
        let rms_db = 10.0 * (self.total / self.n.max(1) as f64).max(1e-20).log10();
        self.frames.push((rms_db as f32, self.band > 0.5 * self.total));
        (self.total, self.band, self.n) = (0.0, 0.0, 0);
    }

    /// Voice ranges over everything pushed (`len` = total samples pushed), with the fixed
    /// threshold.
    pub fn finish(self, len: usize) -> Vec<Range<usize>> {
        self.finish_with_gain(len, 0.0)
    }

    /// Like `finish`, but the input is first brought up by `input_gain_db` of the frame levels
    /// (a quiet microphone still meets the threshold). Returns the ranges and the gain in dB.
    pub fn finish_adaptive(mut self, len: usize) -> (Vec<Range<usize>>, f32) {
        if self.n > 0 {
            self.end_frame();
        }
        let levels: Vec<f32> = self.frames.iter().map(|f| f.0).collect();
        let g = input_gain_db(&levels, self.p.threshold_db);
        (self.finish_with_gain(len, g), g)
    }

    fn finish_with_gain(mut self, len: usize, gain_db: f32) -> Vec<Range<usize>> {
        if self.n > 0 {
            self.end_frame();
        }
        let th = self.p.threshold_db;
        let flags: Vec<bool> = self
            .frames
            .iter()
            .map(|&(db, band)| db + gain_db > th && band)
            .collect();
        let hang = (self.p.hangover_ms as usize * self.sr as usize / 1000).div_ceil(self.frame);
        let min_frames = (self.p.min_speech_ms as usize * self.sr as usize / 1000).div_ceil(self.frame);
        // runs of voiced frames, bridging gaps shorter than the hangover
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for (i, &v) in flags.iter().enumerate() {
            if !v {
                continue;
            }
            match runs.last_mut() {
                Some(r) if i - r.1 <= hang => r.1 = i + 1,
                _ => runs.push((i, i + 1)),
            }
        }
        let frame = self.frame;
        runs.into_iter()
            .filter(|&(a, b)| b - a >= min_frames)
            .map(|(a, b)| a * frame..((b + hang) * frame).min(len))
            .collect()
    }
}

/// Sample ranges containing voice (end includes the hangover, clamped to the input).
pub fn detect_voice(samples: &[f32], sr: u32, p: &VadParams) -> Vec<Range<usize>> {
    let mut v = VadFrames::new(sr, p);
    v.push(samples);
    v.finish(samples.len())
}

/// Frames quieter than this are digital silence (gaps the audio driver filled with zeros), not
/// the room's noise floor.
const DIGITAL_SILENCE_DB: f32 = -100.0;
/// The gain brings the speech level (95th percentile frame) up to this.
const SPEECH_TARGET_DB: f32 = -25.0;
pub const MAX_INPUT_GAIN_DB: f32 = 30.0;
/// After the gain the noise floor (25th percentile frame) stays this far below the threshold.
const FLOOR_MARGIN_DB: f32 = 12.0;

/// Gain (dB, 0..=30) that lifts a quiet microphone's speech to a normal level without lifting
/// its noise floor (25th percentile frame) closer than 12 dB to `threshold_db`. `frame_db` are
/// 20 ms frame levels in dBFS; digital silence is left out. A normal microphone gets 0.
pub fn input_gain_db(frame_db: &[f32], threshold_db: f32) -> f32 {
    let mut v: Vec<f32> = frame_db
        .iter()
        .copied()
        .filter(|d| *d > DIGITAL_SILENCE_DB)
        .collect();
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f32::total_cmp);
    let pct = |p: usize| v[(v.len() - 1) * p / 100];
    let (speech, floor) = (pct(95), pct(25));
    let want = SPEECH_TARGET_DB - speech;
    let room = threshold_db - FLOOR_MARGIN_DB - floor;
    want.min(room).clamp(0.0, MAX_INPUT_GAIN_DB)
}

/// `detect_voice` after the input gain (`input_gain_db`); returns the ranges and the gain.
pub fn detect_voice_adaptive(samples: &[f32], sr: u32, p: &VadParams) -> (Vec<Range<usize>>, f32) {
    let mut v = VadFrames::new(sr, p);
    v.push(samples);
    v.finish_adaptive(samples.len())
}
