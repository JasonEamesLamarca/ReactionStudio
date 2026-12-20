//! Clipping detection on the raw microphone signal.
use serde::Serialize;
use std::ops::Range;

/// A sample at or above this magnitude counts as clipped.
pub const CLIP_LEVEL: f32 = 0.999;
/// Clipped runs closer than this (samples at 48 kHz: 10 ms) are reported as one.
const MERGE: usize = 480;

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct ClipReport {
    /// Clipped samples.
    pub samples: u64,
    /// Where (sample ranges from the start of the signal), nearby runs merged.
    pub runs: Vec<Range<usize>>,
}

/// Add the clipped samples of `x`, which starts at sample `offset` of the signal, to `r`.
pub fn detect_clipping(x: &[f32], offset: usize, r: &mut ClipReport) {
    for (i, v) in x.iter().enumerate() {
        if v.abs() < CLIP_LEVEL {
            continue;
        }
        let k = offset + i;
        r.samples += 1;
        match r.runs.last_mut() {
            Some(last) if k <= last.end + MERGE => last.end = k + 1,
            _ => r.runs.push(k..k + 1),
        }
    }
}
