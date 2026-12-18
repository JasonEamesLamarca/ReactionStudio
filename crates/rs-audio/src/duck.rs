//! Sidechain ducking: the original track's gain follows commentary voice activity.
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DuckParams {
    /// Attenuation applied to the original audio while commentary is detected (spec: ~12-18 dB).
    pub attenuation_db: f32,
    /// One-pole time constants of the gain (in dB) going down / coming back up.
    pub attack_ms: f32,
    pub release_ms: f32,
}

impl Default for DuckParams {
    fn default() -> Self {
        DuckParams {
            // the top of the spec's 12–18 dB: the voice clearly in front (owner, 2026-12-17)
            attenuation_db: 18.0,
            attack_ms: 120.0,
            release_ms: 600.0,
        }
    }
}

/// Streaming gain computer: one call per sample.
#[derive(Debug, Clone)]
pub struct Ducker {
    cur_db: f32,
    a_att: f32,
    a_rel: f32,
    target_db: f32,
}

impl Ducker {
    pub fn new(sr: u32, p: &DuckParams) -> Self {
        let coef = |ms: f32| {
            if ms <= 0.0 {
                0.0
            } else {
                (-1000.0 / (ms * sr as f32)).exp()
            }
        };
        Ducker {
            cur_db: 0.0,
            a_att: coef(p.attack_ms),
            a_rel: coef(p.release_ms),
            target_db: -p.attenuation_db.abs(),
        }
    }

    /// Linear gain for the next sample.
    pub fn next(&mut self, voiced: bool) -> f32 {
        let tgt = if voiced { self.target_db } else { 0.0 };
        let a = if tgt < self.cur_db { self.a_att } else { self.a_rel };
        self.cur_db = tgt + (self.cur_db - tgt) * a;
        if self.cur_db == 0.0 {
            1.0
        } else {
            10f32.powf(self.cur_db / 20.0)
        }
    }
}

/// Gain curve of `len` samples for the given voice ranges.
pub fn duck_gain(voice: &[Range<usize>], len: usize, sr: u32, p: &DuckParams) -> Vec<f32> {
    let mut d = Ducker::new(sr, p);
    let mut it = voice.iter().peekable();
    (0..len)
        .map(|n| {
            while it.peek().is_some_and(|r| r.end <= n) {
                it.next();
            }
            d.next(it.peek().is_some_and(|r| r.start <= n))
        })
        .collect()
}
