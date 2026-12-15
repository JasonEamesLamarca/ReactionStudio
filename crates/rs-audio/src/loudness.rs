//! EBU R128 loudness measurement, gain normalisation and a streaming true-peak limiter.
use ebur128::{EbuR128, Mode};
use rs_core::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LoudnessTarget {
    /// Integrated loudness target (spec default -16 LUFS for stereo export).
    pub lufs: f64,
    /// True-peak ceiling (spec default -1 dBTP).
    pub true_peak_dbtp: f64,
}

impl Default for LoudnessTarget {
    fn default() -> Self {
        LoudnessTarget {
            lufs: -16.0,
            true_peak_dbtp: -1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loudness {
    pub integrated_lufs: f64,
    pub true_peak_dbtp: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoudnessReport {
    pub input: Loudness,
    pub gain_db: f64,
}

fn rerr(e: ebur128::Error) -> Error {
    Error::Media(format!("loudness: {e:?}"))
}

/// Incremental EBU R128 meter (integrated loudness + true peak).
pub struct Meter {
    m: EbuR128,
    ch: u16,
}

impl Meter {
    pub fn new(ch: u16, sr: u32) -> Result<Self> {
        Ok(Meter {
            m: EbuR128::new(ch as u32, sr, Mode::I | Mode::TRUE_PEAK).map_err(rerr)?,
            ch,
        })
    }
    pub fn add(&mut self, interleaved: &[f32]) -> Result<()> {
        self.m.add_frames_f32(interleaved).map_err(rerr)
    }
    pub fn result(&self) -> Result<Loudness> {
        let integrated_lufs = self.m.loudness_global().map_err(rerr)?;
        let mut tp: f64 = 0.0;
        for c in 0..self.ch as u32 {
            tp = tp.max(self.m.true_peak(c).map_err(rerr)?);
        }
        Ok(Loudness {
            integrated_lufs,
            true_peak_dbtp: 20.0 * tp.max(1e-12).log10(),
        })
    }
}

/// Measure a whole interleaved buffer.
pub fn measure(interleaved: &[f32], ch: u16, sr: u32) -> Result<Loudness> {
    let mut m = Meter::new(ch, sr)?;
    m.add(interleaved)?;
    m.result()
}

const TAPS: i64 = 8; // interpolation reaches TAPS frames into the future and TAPS-1 into the past

fn interp_weights() -> [[f32; 16]; 3] {
    // value at n + f = sum_k x[n + k] * h(f - k), k in -7..=8, Hann-windowed sinc
    let mut w = [[0.0f32; 16]; 3];
    for (p, f) in [0.25f64, 0.5, 0.75].iter().enumerate() {
        let mut sum = 0.0;
        for (i, k) in (-7..=8).enumerate() {
            let d = f - k as f64;
            let sinc = if d == 0.0 {
                1.0
            } else {
                (std::f64::consts::PI * d).sin() / (std::f64::consts::PI * d)
            };
            let win = 0.5 + 0.5 * (std::f64::consts::PI * d / 8.5).cos();
            w[p][i] = (sinc * win) as f32;
            sum += sinc * win;
        }
        w[p].iter_mut().for_each(|v| *v /= sum as f32);
    }
    w
}

/// Streaming lookahead brick-wall limiter on 4x-oversampled peaks.
///
/// Required gain r[n] = min(1, ceiling / peak[n]); m[k] = min r over k±L; g[n] = mean m over n±H with
/// H < L, so every m in the averaging window already includes r[n] and g[n] <= r[n] for every sample.
pub struct Limiter {
    ch: usize,
    ceiling: f32,
    l: usize,
    h: usize,
    w: [[f32; 16]; 3],
    x: VecDeque<f32>, // interleaved frames starting at absolute frame `x_base`
    x_base: i64,
    total: i64, // frames received
    r_end: i64, // r computed for frames < r_end
    min_q: VecDeque<(i64, f32)>,
    m_hist: VecDeque<f32>, // last 2H+1 m values
    m_sum: f64,
    m_end: i64,    // m computed for k < m_end
    out_next: i64, // next frame to output
    primed: bool,
}

impl Limiter {
    pub fn new(ch: u16, sr: u32, ceiling_dbtp: f64) -> Self {
        let l = (sr as usize * 5 / 1000).max(2);
        Limiter {
            ch: ch as usize,
            ceiling: 10f64.powf(ceiling_dbtp / 20.0) as f32,
            l,
            h: l / 2,
            w: interp_weights(),
            x: VecDeque::new(),
            x_base: 0,
            total: 0,
            r_end: 0,
            min_q: VecDeque::new(),
            m_hist: VecDeque::new(),
            m_sum: 0.0,
            m_end: 0,
            out_next: 0,
            primed: false,
        }
    }

    /// Frames of delay between input and output.
    pub fn latency(&self) -> usize {
        TAPS as usize + self.l + self.h
    }

    fn sample(&self, frame: i64, c: usize) -> f32 {
        if frame < self.x_base || frame >= self.total {
            return 0.0;
        }
        self.x[((frame - self.x_base) as usize) * self.ch + c]
    }

    fn peak(&self, n: i64) -> f32 {
        let mut p = 0.0f32;
        for c in 0..self.ch {
            p = p.max(self.sample(n, c).abs());
            for w in &self.w {
                let v: f32 = (0..16).map(|i| self.sample(n + i as i64 - 7, c) * w[i]).sum();
                p = p.max(v.abs());
            }
        }
        p
    }

    fn advance(&mut self, out: &mut Vec<f32>, final_frames: Option<i64>) {
        let l = self.l as i64;
        let ready = final_frames.unwrap_or(self.total - TAPS);
        while self.r_end < ready.max(0) {
            let n = self.r_end;
            let pk = self.peak(n);
            let r = if pk > self.ceiling { self.ceiling / pk } else { 1.0 };
            // sliding minimum over r[k-L ..= k+L]; adding r[n] completes the window of k = n - L
            while self.min_q.back().is_some_and(|&(_, v)| v >= r) {
                self.min_q.pop_back();
            }
            self.min_q.push_back((n, r));
            self.r_end += 1;
            let k = n - l;
            if k >= 0 {
                while self.min_q.front().is_some_and(|&(j, _)| j < k - l) {
                    self.min_q.pop_front();
                }
                self.push_m(self.min_q.front().map(|&(_, v)| v).unwrap_or(1.0), out);
            }
        }
        if let Some(end) = final_frames {
            // flush: windows beyond the end see r = 1 (no more signal)
            while self.m_end < end {
                let k = self.m_end;
                while self.min_q.front().is_some_and(|&(j, _)| j < k - l) {
                    self.min_q.pop_front();
                }
                self.push_m(self.min_q.front().map(|&(_, v)| v).unwrap_or(1.0), out);
            }
            while self.out_next < end {
                self.push_m(1.0, out);
            }
        }
    }

    fn push_m(&mut self, m: f32, out: &mut Vec<f32>) {
        let h = self.h;
        if !self.primed {
            // virtual m values before frame 0 equal the first one (<= r[n] for n <= L)
            for _ in 0..h {
                self.m_hist.push_back(m);
                self.m_sum += m as f64;
            }
            self.primed = true;
        }
        self.m_hist.push_back(m);
        self.m_sum += m as f64;
        self.m_end += 1;
        if self.m_hist.len() == 2 * h + 1 {
            let g = (self.m_sum / (2 * h + 1) as f64) as f32;
            let n = self.out_next;
            for c in 0..self.ch {
                out.push(self.sample(n, c) * g);
            }
            self.out_next += 1;
            let old = self.m_hist.pop_front().unwrap_or(1.0);
            self.m_sum -= old as f64;
            // drop input no longer needed (oversampling looks TAPS frames back)
            let keep_from = self.out_next - TAPS;
            while self.x_base < keep_from && !self.x.is_empty() {
                self.x.drain(..self.ch);
                self.x_base += 1;
            }
        }
    }

    /// Feed interleaved frames; returns limited frames available so far (delayed by `latency`).
    pub fn process(&mut self, interleaved: &[f32]) -> Vec<f32> {
        self.x.extend(interleaved.iter().copied());
        self.total += (interleaved.len() / self.ch) as i64;
        let mut out = Vec::with_capacity(interleaved.len());
        self.advance(&mut out, None);
        out
    }

    /// Finish: returns the remaining frames, so total output length equals total input length.
    pub fn flush(&mut self) -> Vec<f32> {
        let mut out = Vec::new();
        let end = self.total;
        self.advance(&mut out, Some(end));
        out
    }
}

/// Normalise a whole buffer to `t` in place: gain to the loudness target, then true-peak limiting.
pub fn normalize(interleaved: &mut [f32], ch: u16, sr: u32, t: &LoudnessTarget) -> Result<LoudnessReport> {
    let input = measure(interleaved, ch, sr)?;
    if !input.integrated_lufs.is_finite() {
        return Ok(LoudnessReport { input, gain_db: 0.0 }); // silence: nothing to normalise
    }
    let gain_db = t.lufs - input.integrated_lufs;
    let g = 10f64.powf(gain_db / 20.0) as f32;
    interleaved.iter_mut().for_each(|v| *v *= g);
    let mut lim = Limiter::new(ch, sr, t.true_peak_dbtp - 0.2);
    let mut out = lim.process(interleaved);
    out.extend(lim.flush());
    debug_assert_eq!(out.len(), interleaved.len());
    interleaved.copy_from_slice(&out[..interleaved.len()]);
    Ok(LoudnessReport { input, gain_db })
}
