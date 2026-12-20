//! Noise reduction for the voice: an STFT Wiener filter with a minimum-statistics noise estimate
//! (steady noise such as fans, hiss and hum goes down; speech, which comes and goes, stays).
use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::collections::VecDeque;
use std::sync::Arc;

const N: usize = 1024;
const HOP: usize = N / 2;
const BINS: usize = N / 2 + 1;
/// Frames per sub-window of the minimum search, and sub-windows kept (16 × 8 × 512 / 48 kHz ≈ 1.4 s).
const SUB: usize = 16;
const SUBS: usize = 8;
/// The minimum of a smoothed periodogram sits below the noise mean; this brings it back up.
const BIAS: f32 = 2.0;
/// Decision-directed a-priori SNR smoothing.
const DD: f32 = 0.98;
/// Periodogram smoothing for the minimum search.
const SMOOTH: f32 = 0.8;

pub struct Denoiser {
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    win: Vec<f32>,
    min_gain: f32,
    inbuf: Vec<f32>,
    acc: Vec<f32>,
    frame: Vec<f32>,
    spec: Vec<Complex<f32>>,
    out: Vec<f32>,
    smoothed: Vec<f32>,
    sub_min: Vec<f32>,
    sub_n: usize,
    mins: VecDeque<Vec<f32>>,
    prev_clean: Vec<f32>,
    gain: Vec<f32>,
    started: bool,
    taken: u64,
    emitted: u64,
}

impl Denoiser {
    /// `sr` is not used by the frame size (1024 samples ≈ 21 ms at 48 kHz) but kept for the API.
    pub fn new(_sr: u32, max_reduction_db: f32) -> Self {
        let mut p = RealFftPlanner::<f32>::new();
        let fwd = p.plan_fft_forward(N);
        let inv = p.plan_fft_inverse(N);
        // periodic sqrt-Hann: analysis × synthesis = Hann, which sums to 1 at 50 % overlap
        let win = (0..N)
            .map(|i| (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N as f32).cos()).sqrt())
            .collect();
        Denoiser {
            frame: fwd.make_input_vec(),
            spec: fwd.make_output_vec(),
            out: inv.make_output_vec(),
            fwd,
            inv,
            win,
            min_gain: 10f32.powf(-max_reduction_db.abs() / 20.0),
            inbuf: vec![0.0; N - HOP],
            acc: vec![0.0; N],
            smoothed: vec![0.0; BINS],
            sub_min: vec![f32::MAX; BINS],
            sub_n: 0,
            mins: VecDeque::new(),
            prev_clean: vec![0.0; BINS],
            gain: vec![1.0; BINS],
            started: false,
            taken: 0,
            emitted: 0,
        }
    }

    /// Samples of delay: output sample `k + latency()` belongs to input sample `k`.
    pub fn latency(&self) -> usize {
        N - HOP
    }

    pub fn process(&mut self, x: &[f32]) -> Vec<f32> {
        self.taken += x.len() as u64;
        self.inbuf.extend_from_slice(x);
        let mut y = Vec::with_capacity(x.len() + HOP);
        while self.inbuf.len() >= N {
            self.run_frame(&mut y);
        }
        self.emitted += y.len() as u64;
        y
    }

    /// The rest: after this, everything returned adds up to the input length plus `latency()`.
    pub fn flush(&mut self) -> Vec<f32> {
        let want = self.taken + self.latency() as u64;
        let mut y = Vec::new();
        while self.emitted + (y.len() as u64) < want {
            self.inbuf.resize(self.inbuf.len().max(N), 0.0);
            self.run_frame(&mut y);
        }
        y.truncate((want - self.emitted) as usize);
        self.emitted += y.len() as u64;
        y
    }

    fn noise(&self, k: usize) -> f32 {
        let m = self.mins.iter().map(|v| v[k]).fold(self.sub_min[k], f32::min);
        (m * BIAS).max(1e-12)
    }

    fn run_frame(&mut self, y: &mut Vec<f32>) {
        for i in 0..N {
            self.frame[i] = self.inbuf[i] * self.win[i];
        }
        self.inbuf.drain(..HOP);
        // the input buffer is scratch for realfft; lengths are fixed, so it cannot fail
        let _ = self.fwd.process(&mut self.frame, &mut self.spec);

        for k in 0..BINS {
            let p = self.spec[k].norm_sqr();
            self.smoothed[k] = if self.started {
                SMOOTH * self.smoothed[k] + (1.0 - SMOOTH) * p
            } else {
                p
            };
            self.sub_min[k] = self.sub_min[k].min(self.smoothed[k]);
        }
        self.started = true;
        self.sub_n += 1;
        if self.sub_n == SUB {
            self.mins
                .push_back(std::mem::replace(&mut self.sub_min, vec![f32::MAX; BINS]));
            if self.mins.len() > SUBS {
                self.mins.pop_front();
            }
            self.sub_n = 0;
        }

        let mut g = vec![0.0f32; BINS];
        for (k, gk) in g.iter_mut().enumerate() {
            let p = self.spec[k].norm_sqr();
            let nk = self.noise(k);
            let post = p / nk;
            let prio = DD * self.prev_clean[k] / nk + (1.0 - DD) * (post - 1.0).max(0.0);
            *gk = (prio / (1.0 + prio)).max(self.min_gain);
        }
        for k in 0..BINS {
            let l = g[k.saturating_sub(1)];
            let r = g[(k + 1).min(BINS - 1)];
            self.gain[k] = (0.25 * l + 0.5 * g[k] + 0.25 * r).max(self.min_gain);
            self.spec[k] *= self.gain[k];
            self.prev_clean[k] = self.spec[k].norm_sqr();
        }
        self.spec[0].im = 0.0;
        self.spec[BINS - 1].im = 0.0;
        let _ = self.inv.process(&mut self.spec, &mut self.out);

        for i in 0..N {
            self.acc[i] += self.out[i] * self.win[i] / N as f32;
        }
        y.extend_from_slice(&self.acc[..HOP]);
        self.acc.copy_within(HOP.., 0);
        self.acc[N - HOP..].fill(0.0);
    }
}
