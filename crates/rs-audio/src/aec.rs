//! Acoustic echo cancellation with the played original as the reference (spec §9).
//!
//! The microphone and the reference (track 1, the original exactly as played) are on the same output
//! timeline; what is left is the acoustic and output-buffer delay, found by GCC-PHAT
//! ([`estimate_delay`]). [`EchoCanceller`] then removes the echo with a partitioned-block
//! frequency-domain NLMS filter (overlap-save, one partition constrained per block), adapting only
//! while the reference plays and the microphone is not dominated by the voice.
use crate::filters::Biquad;
use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::Arc;

/// Below this normalised correlation the microphone is taken not to hear the reference.
pub const ECHO_CORR_MIN: f32 = 0.3;
/// A reference quieter than this (dBFS RMS) counts as silent.
const SILENT_DB: f32 = -70.0;
const SEARCH_SR: u32 = 16_000;

fn rms_db(x: &[f32]) -> f32 {
    let p = x.iter().map(|v| (*v as f64) * (*v as f64)).sum::<f64>() / x.len().max(1) as f64;
    10.0 * p.max(1e-20).log10() as f32
}

fn decimate(x: &[f32], f: usize, sr: u32) -> Vec<f32> {
    if f <= 1 {
        return x.to_vec();
    }
    let cut = 0.45 * sr as f32 / f as f32;
    let (mut a, mut b) = (Biquad::lowpass(sr, cut), Biquad::lowpass(sr, cut));
    x.iter().map(|v| b.run(a.run(*v))).step_by(f).collect()
}

/// Delay (samples at `sr`) by which `mic` hears `reference`, searched over 0..=`max_ms`, and the
/// normalised correlation at that delay (absolute: a speaker or microphone may invert the polarity).
/// `None` when the reference (or the microphone) is silent.
pub fn estimate_delay(mic: &[f32], reference: &[f32], sr: u32, max_ms: u32) -> Option<(usize, f32)> {
    let n = mic.len().min(reference.len());
    if n == 0 || rms_db(&reference[..n]) < SILENT_DB || rms_db(&mic[..n]) < SILENT_DB - 20.0 {
        return None;
    }
    let f = (sr / SEARCH_SR).max(1) as usize;
    let m = decimate(&mic[..n], f, sr);
    let r = decimate(&reference[..n], f, sr);
    let l = m.len();
    let size = (2 * l).next_power_of_two();
    let mut p = RealFftPlanner::<f32>::new();
    let (fwd, inv) = (p.plan_fft_forward(size), p.plan_fft_inverse(size));
    let spectrum = |x: &[f32]| {
        let mut buf = fwd.make_input_vec();
        buf[..x.len()].copy_from_slice(x);
        let mut s = fwd.make_output_vec();
        let _ = fwd.process(&mut buf, &mut s);
        s
    };
    let (xm, xr) = (spectrum(&m), spectrum(&r));
    // generalised cross-correlation, partly whitened (PHAT-β, β = 0.8)
    let mut c: Vec<Complex<f32>> = xm
        .iter()
        .zip(&xr)
        .map(|(a, b)| {
            let v = a * b.conj();
            v / (v.norm() + 1e-20).powf(0.8)
        })
        .collect();
    c[0].im = 0.0;
    let last = c.len() - 1;
    c[last].im = 0.0;
    let mut cc = inv.make_output_vec();
    let _ = inv.process(&mut c, &mut cc);
    let max_lag = ((max_ms as usize * SEARCH_SR as usize) / 1000).min(l.saturating_sub(1));
    let d = (0..=max_lag).max_by(|&a, &b| cc[a].abs().total_cmp(&cc[b].abs()))?;
    let (mut sxy, mut sxx, mut syy) = (0.0f64, 0.0f64, 0.0f64);
    for i in d..l {
        let (x, y) = (m[i] as f64, r[i - d] as f64);
        sxy += x * y;
        sxx += x * x;
        syy += y * y;
    }
    let corr = (sxy / (sxx * syy).sqrt().max(1e-30)).abs() as f32;
    Some((d * f, corr))
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub struct EchoReport {
    /// The microphone heard the original and the canceller removed a meaningful part of it.
    pub detected: bool,
    /// The microphone clearly heard the original (delay-search correlation at least
    /// [`ECHO_CORR_MIN`]), however much of it could be removed.
    pub heard: bool,
    pub delay_ms: f32,
    /// Echo return loss enhancement over the blocks where only the echo was heard.
    pub erle_db: f32,
}

impl EchoReport {
    /// Echo was there and less than 15 dB of it could be removed (also when almost none could).
    pub fn needs_headphones(&self) -> bool {
        (self.detected || self.heard) && self.erle_db < 15.0
    }
}

const B: usize = 256;
const MU: f32 = 0.5;
/// The voice dominates a block when the microphone has this much more energy than the echo estimate.
const DOUBLE_TALK: f32 = 2.0;
/// The filter counts as converged above this smoothed ERLE (dB).
const CONVERGED_DB: f32 = 6.0;
/// ERLE is measured after this much reference playback (s), once the filter has had time to adapt.
const SETTLE_S: f32 = 2.0;
const HIST_FROM: f32 = -20.0;
const HIST_STEP: f32 = 0.5;
const HIST_BINS: usize = 200;

pub struct EchoCanceller {
    sr: u32,
    parts: usize,
    delay: usize,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    line: VecDeque<f32>,
    mic_buf: Vec<f32>,
    ref_buf: Vec<f32>,
    prev: Vec<f32>,
    xs: VecDeque<Vec<Complex<f32>>>,
    w: Vec<Vec<Complex<f32>>>,
    tbuf: Vec<f32>,
    sbuf: Vec<Complex<f32>>,
    next_constrain: usize,
    erle_s: Option<f32>,
    double_talk_blocks: usize,
    active_blocks: usize,
    /// Histogram of per-block ERLE (0.5 dB bins from −20 dB) over the echo-only blocks.
    erle_hist: Vec<u32>,
    taken: usize,
    emitted: usize,
    /// Correlation the delay search found (0 when not given).
    corr: f32,
}

impl EchoCanceller {
    /// The correlation [`estimate_delay`] found: with at least [`ECHO_CORR_MIN`] the report says
    /// the echo was heard, so echo that could not be removed still brings the headphones advice.
    pub fn with_correlation(mut self, corr: f32) -> Self {
        self.corr = corr;
        self
    }

    /// `filter_ms`: echo tail covered; `delay`: from [`estimate_delay`] (samples at `sr`).
    pub fn new(sr: u32, filter_ms: u32, delay: usize) -> Self {
        let mut p = RealFftPlanner::<f32>::new();
        let (fwd, inv) = (p.plan_fft_forward(2 * B), p.plan_fft_inverse(2 * B));
        let parts = ((filter_ms as usize * sr as usize / 1000).div_ceil(B)).max(1);
        // start the filter 5 ms before the found delay, so the direct sound is inside it
        let pre = delay.saturating_sub(sr as usize / 200);
        EchoCanceller {
            sr,
            parts,
            delay,
            tbuf: fwd.make_input_vec(),
            sbuf: fwd.make_output_vec(),
            w: vec![vec![Complex::new(0.0, 0.0); B + 1]; parts],
            fwd,
            inv,
            line: std::iter::repeat_n(0.0, pre).collect(),
            mic_buf: Vec::new(),
            ref_buf: Vec::new(),
            prev: vec![0.0; B],
            xs: VecDeque::new(),
            next_constrain: 0,
            erle_s: None,
            double_talk_blocks: 0,
            active_blocks: 0,
            erle_hist: vec![0; HIST_BINS],
            taken: 0,
            emitted: 0,
            corr: 0.0,
        }
    }

    /// Echo-cancelled microphone. Over a whole call sequence, `process` + [`Self::flush`] return
    /// exactly as many samples as `mic` had in total. `reference` has the same length as `mic`.
    pub fn process(&mut self, mic: &[f32], reference: &[f32]) -> Vec<f32> {
        self.taken += mic.len();
        self.mic_buf.extend_from_slice(mic);
        for (i, _) in mic.iter().enumerate() {
            self.line.push_back(reference.get(i).copied().unwrap_or(0.0));
            let r = self.line.pop_front().unwrap_or(0.0);
            self.ref_buf.push(r);
        }
        let mut out = Vec::with_capacity(mic.len() + B);
        while self.mic_buf.len() >= B {
            self.block(&mut out);
        }
        self.emitted += out.len();
        out
    }

    pub fn flush(&mut self) -> Vec<f32> {
        let mut out = Vec::new();
        if !self.mic_buf.is_empty() {
            self.mic_buf.resize(B, 0.0);
            self.ref_buf.resize(B, 0.0);
            self.block(&mut out);
        }
        out.truncate(self.taken - self.emitted);
        self.emitted += out.len();
        out
    }

    /// Offline head start: adapt the filter over `mic`/`reference` (e.g. the first seconds of the
    /// recording), then forget everything but the filter and its convergence, so the real pass
    /// cancels the echo from its first sample.
    pub fn warm_up(&mut self, mic: &[f32], reference: &[f32]) {
        let _ = self.process(mic, reference);
        let _ = self.flush();
        let pre = self.line.len();
        self.line = std::iter::repeat_n(0.0, pre).collect();
        self.mic_buf.clear();
        self.ref_buf.clear();
        self.prev.fill(0.0);
        self.xs.clear();
        self.double_talk_blocks = 0;
        self.active_blocks = 0;
        self.erle_hist.fill(0);
        self.taken = 0;
        self.emitted = 0;
    }

    pub fn report(&self) -> EchoReport {
        // the median block: robust to convergence time and to voice the double-talk check missed
        let total: u32 = self.erle_hist.iter().sum();
        let mut acc = 0u32;
        let erle = self
            .erle_hist
            .iter()
            .position(|c| {
                acc += c;
                total > 0 && 2 * acc >= total
            })
            .map_or(0.0, |i| HIST_FROM + (i as f32 + 0.5) * HIST_STEP);
        let settled = self.active_blocks as f32 * B as f32 / self.sr as f32 >= SETTLE_S;
        EchoReport {
            detected: settled && erle >= CONVERGED_DB,
            heard: settled && self.corr >= ECHO_CORR_MIN,
            delay_ms: self.delay as f32 * 1000.0 / self.sr as f32,
            erle_db: erle,
        }
    }

    fn fft(&mut self) -> Vec<Complex<f32>> {
        let _ = self.fwd.process(&mut self.tbuf, &mut self.sbuf);
        self.sbuf.clone()
    }

    fn ifft(&mut self, s: &mut [Complex<f32>]) -> Vec<f32> {
        s[0].im = 0.0;
        s[B].im = 0.0;
        let mut out = self.inv.make_output_vec();
        let _ = self.inv.process(s, &mut out);
        let k = 1.0 / (2 * B) as f32;
        out.iter_mut().for_each(|v| *v *= k);
        out
    }

    fn block(&mut self, out: &mut Vec<f32>) {
        let m: Vec<f32> = self.mic_buf.drain(..B).collect();
        let x: Vec<f32> = self.ref_buf.drain(..B).collect();

        // newest reference spectrum: [previous block, this block]
        self.tbuf[..B].copy_from_slice(&self.prev);
        self.tbuf[B..].copy_from_slice(&x);
        let xf = self.fft();
        self.prev.copy_from_slice(&x);
        self.xs.push_front(xf);
        self.xs.truncate(self.parts);

        // echo estimate
        let mut yf = vec![Complex::new(0.0f32, 0.0); B + 1];
        for (wp, xp) in self.w.iter().zip(&self.xs) {
            for k in 0..=B {
                yf[k] += wp[k] * xp[k];
            }
        }
        let y = self.ifft(&mut yf);
        let e: Vec<f32> = m.iter().zip(&y[B..]).map(|(a, b)| a - b).collect();

        let energy = |v: &[f32]| v.iter().map(|s| (*s as f64) * (*s as f64)).sum::<f64>();
        let (em, ey, ee, ex) = (energy(&m), energy(&y[B..]), energy(&e), energy(&x));
        let active = ex / B as f64 > 10f64.powf(SILENT_DB as f64 / 10.0);
        let converged = self.erle_s.is_some_and(|v| v > CONVERGED_DB);
        let double_talk = converged && em > DOUBLE_TALK as f64 * ey;
        if double_talk {
            self.double_talk_blocks += 1;
        } else {
            self.double_talk_blocks = 0;
        }

        if active && !double_talk && em > 0.0 && ee > 0.0 {
            let v = 10.0 * (em / ee).log10() as f32;
            self.erle_s = Some(self.erle_s.map_or(v, |s| 0.95 * s + 0.05 * v));
        }
        if active {
            self.active_blocks += 1;
            let t = self.active_blocks as f32 * B as f32 / self.sr as f32;
            if t >= SETTLE_S && !double_talk && em > 0.0 {
                let v = 10.0 * (em / ee.max(1e-30)).log10() as f32;
                let i = ((v - HIST_FROM) / HIST_STEP)
                    .floor()
                    .clamp(0.0, (HIST_BINS - 1) as f32);
                self.erle_hist[i as usize] += 1;
            }
        }

        // adapt (a long double-talk run may be an echo path change: adapt slowly then)
        let stuck = self.double_talk_blocks as f32 * B as f32 / self.sr as f32 > 2.0;
        let mu = if !active {
            0.0
        } else if !double_talk {
            MU
        } else if stuck {
            0.25 * MU
        } else {
            0.0
        };
        if mu > 0.0 {
            self.tbuf[..B].fill(0.0);
            self.tbuf[B..].copy_from_slice(&e);
            let ef = self.fft();
            let mut pow = vec![0.0f32; B + 1];
            for xp in &self.xs {
                for k in 0..=B {
                    pow[k] += xp[k].norm_sqr();
                }
            }
            let delta = 1e-6 * (2 * B) as f32 * self.parts as f32;
            for (wp, xp) in self.w.iter_mut().zip(&self.xs) {
                for k in 0..=B {
                    wp[k] += xp[k].conj() * ef[k] * (mu / (pow[k] + delta));
                }
            }
            // gradient constraint, one partition per block: keep the first B taps only
            let p = self.next_constrain % self.parts;
            self.next_constrain += 1;
            let mut wp = self.w[p].clone();
            let mut h = self.ifft(&mut wp);
            h[B..].fill(0.0);
            self.tbuf.copy_from_slice(&h);
            self.w[p] = self.fft();
        }
        out.extend_from_slice(&e);
    }
}
