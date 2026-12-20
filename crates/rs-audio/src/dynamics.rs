//! Voice dynamics: a feed-forward compressor and an automatic gain control driven by voiced frames.
use crate::vad::VadParams;
use serde::{Deserialize, Serialize};

fn coef(ms: f32, sr: u32) -> f32 {
    if ms <= 0.0 {
        0.0
    } else {
        (-1000.0 / (ms * sr as f32)).exp()
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct CompressorParams {
    pub threshold_db: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub knee_db: f32,
}

impl Default for CompressorParams {
    fn default() -> Self {
        CompressorParams {
            // the detector reads peaks: AGC'd speech at −20 dBFS RMS peaks around −9
            threshold_db: -12.0,
            ratio: 3.0,
            attack_ms: 10.0,
            release_ms: 150.0,
            knee_db: 6.0,
        }
    }
}

/// Feed-forward compressor: a 12 ms peak hold (so one waveform period reads as its peak), smoothed
/// by one-pole attack/release, a soft-knee gain computer, no make-up gain (the AGC and the loudness
/// stage set the level).
#[derive(Clone, Debug)]
pub struct Compressor {
    p: CompressorParams,
    a_att: f32,
    a_rel: f32,
    hold_len: usize,
    hold: f32,
    left: usize,
    env: f32,
}

impl Compressor {
    pub fn new(sr: u32, p: &CompressorParams) -> Self {
        Compressor {
            p: *p,
            a_att: coef(p.attack_ms, sr),
            a_rel: coef(p.release_ms, sr),
            hold_len: (sr as usize * 12) / 1000,
            hold: 0.0,
            left: 0,
            env: 0.0,
        }
    }

    /// Gain change in dB (≤ 0) for a detector level in dB.
    fn reduction_db(&self, x_db: f32) -> f32 {
        let (t, r, w) = (
            self.p.threshold_db,
            self.p.ratio.max(1.0),
            self.p.knee_db.max(0.0),
        );
        let over = x_db - t;
        let slope = 1.0 / r - 1.0;
        if 2.0 * over <= -w {
            0.0
        } else if w > 0.0 && 2.0 * over.abs() < w {
            slope * (over + w / 2.0).powi(2) / (2.0 * w)
        } else {
            slope * over
        }
    }

    pub fn process(&mut self, x: &mut [f32]) {
        for v in x.iter_mut() {
            let x = v.abs();
            if x >= self.hold || self.left == 0 {
                (self.hold, self.left) = (x, self.hold_len);
            } else {
                self.left -= 1;
            }
            let a = self.hold;
            let k = if a > self.env { self.a_att } else { self.a_rel };
            self.env = a + (self.env - a) * k;
            if self.env > 1e-6 {
                let gr = self.reduction_db(20.0 * self.env.log10());
                if gr < 0.0 {
                    *v *= 10f32.powf(gr / 20.0);
                }
            }
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct AgcParams {
    /// RMS of the voiced frames after the gain (dBFS).
    pub target_db: f32,
    pub min_gain_db: f32,
    pub max_gain_db: f32,
    /// Fastest gain change once settled (the first second of voice may move 10× faster).
    pub max_slew_db_per_s: f32,
}

impl Default for AgcParams {
    fn default() -> Self {
        AgcParams {
            target_db: -20.0,
            min_gain_db: -12.0,
            max_gain_db: 24.0,
            max_slew_db_per_s: 3.0,
        }
    }
}

/// Automatic gain control: per 20 ms frame, frames at or above the VAD threshold and 6 dB above the
/// background floor update a 1 s
/// average of the voice level, and the gain moves toward `target − level` within the gain range
/// and the slew limit. Unvoiced frames (pauses, room noise) hold the gain.
#[derive(Clone, Debug)]
pub struct Agc {
    p: AgcParams,
    threshold_db: f32,
    sr: u32,
    frame: usize,
    n: usize,
    sum: f64,
    level_db: Option<f32>,
    floor_db: Option<f32>,
    voiced_s: f32,
    target_gain_db: f32,
    gain_db: f32,
}

/// Seconds of voice during which the gain may move fast (first impression of a quiet mic).
const FAST_START_S: f32 = 1.0;
/// How fast the background floor may rise, and how far above it a frame must be to count as voice.
const FLOOR_RISE_DB_PER_S: f32 = 3.0;
const ABOVE_FLOOR_DB: f32 = 6.0;

impl Agc {
    pub fn new(sr: u32, p: &AgcParams, vad: &VadParams) -> Self {
        Agc {
            p: *p,
            threshold_db: vad.threshold_db,
            sr,
            frame: (sr / 50) as usize,
            n: 0,
            sum: 0.0,
            level_db: None,
            floor_db: None,
            voiced_s: 0.0,
            target_gain_db: 0.0,
            gain_db: 0.0,
        }
    }

    /// The gain applied to the last sample, in dB.
    pub fn gain_db(&self) -> f32 {
        self.gain_db
    }

    fn end_frame(&mut self) {
        let frame_s = self.n as f32 / self.sr as f32;
        let db = 10.0 * (self.sum / self.n.max(1) as f64).max(1e-20).log10() as f32;
        (self.n, self.sum) = (0, 0.0);
        // a frame is voice when it clears the VAD threshold and stands out of the background (room
        // noise, echo the canceller has not removed yet): the floor follows the quietest frames
        let floor = self.floor_db;
        self.floor_db = Some(floor.map_or(db, |f| db.min(f + FLOOR_RISE_DB_PER_S * frame_s)));
        if db < self.threshold_db || floor.is_none_or(|f| db < f + ABOVE_FLOOR_DB) {
            return;
        }
        let level = match self.level_db {
            None => db,
            Some(l) => l + (db - l) * (frame_s / 1.0).min(1.0),
        };
        self.level_db = Some(level);
        self.voiced_s += frame_s;
        self.target_gain_db = (self.p.target_db - level).clamp(self.p.min_gain_db, self.p.max_gain_db);
    }

    pub fn process(&mut self, x: &mut [f32]) {
        for v in x.iter_mut() {
            let slew = if self.voiced_s < FAST_START_S {
                10.0 * self.p.max_slew_db_per_s
            } else {
                self.p.max_slew_db_per_s
            } / self.sr as f32;
            let d = (self.target_gain_db - self.gain_db).clamp(-slew, slew);
            self.gain_db += d;
            self.sum += (*v as f64) * (*v as f64);
            self.n += 1;
            if self.gain_db != 0.0 {
                *v *= 10f32.powf(self.gain_db / 20.0);
            }
            if self.n == self.frame {
                self.end_frame();
            }
        }
    }
}
