//! Voice processing (spec §9): filters, clipping, dynamics, noise reduction, echo cancellation and
//! the chain, on synthetic signals with known answers.
use rs_audio::clip::{ClipReport, detect_clipping};
use rs_audio::filters::{Eq, EqParams, HighPass};

const SR: u32 = 48_000;

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

fn rms_db(x: &[f32]) -> f32 {
    let p = x.iter().map(|v| (*v as f64) * (*v as f64)).sum::<f64>() / x.len().max(1) as f64;
    10.0 * (p.max(1e-20)).log10() as f32
}

fn secs(t: f32) -> usize {
    (t * SR as f32) as usize
}

/// A sine at `level_db` RMS.
fn sine(hz: f32, len_s: f32, level_db: f32) -> Vec<f32> {
    let a = 10f32.powf(level_db / 20.0) * std::f32::consts::SQRT_2;
    (0..secs(len_s))
        .map(|i| a * (2.0 * std::f32::consts::PI * hz * i as f32 / SR as f32).sin())
        .collect()
}

/// Deterministic white noise in [-1, 1) scaled to `level_db` RMS.
fn noise(len_s: f32, level_db: f32, seed: u32) -> Vec<f32> {
    let mut s = seed;
    let k = 10f32.powf(level_db / 20.0) * 3f32.sqrt();
    (0..secs(len_s))
        .map(|_| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            k * ((s >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0)
        })
        .collect()
}

/// Band-limited (~300 Hz–3 kHz) noise at `level_db` RMS inside [from, to) seconds, zero elsewhere.
fn speech_like(len_s: f32, from: f32, to: f32, level_db: f32, seed: u32) -> Vec<f32> {
    let w = noise(len_s, 0.0, seed);
    let (mut lp1, mut lp2, mut hi, mut ho) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut out: Vec<f32> = w
        .iter()
        .enumerate()
        .map(|(i, &x)| {
            lp1 += 0.33 * (x - lp1);
            lp2 += 0.33 * (lp1 - lp2);
            let hp = 0.96 * (ho + lp2 - hi);
            hi = lp2;
            ho = hp;
            let t = i as f32 / SR as f32;
            if t >= from && t < to { hp } else { 0.0 }
        })
        .collect();
    let r = rms_db(&out[secs(from)..secs(to).min(out.len())]);
    let k = 10f32.powf((level_db - r) / 20.0);
    out.iter_mut().for_each(|v| *v *= k);
    out
}

fn add(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(x, y)| x + y).collect()
}

// ---------------------------------------------------------------- Task 1: filters, clipping

#[test]
fn highpass_removes_rumble() {
    let mut low = sine(30.0, 2.0, -20.0);
    HighPass::new(SR, 80.0).process(&mut low);
    assert!(rms_db(&low[secs(1.0)..]) <= -40.0, "30 Hz: {}", rms_db(&low[secs(1.0)..]));
    let mut mid = sine(1000.0, 2.0, -20.0);
    HighPass::new(SR, 80.0).process(&mut mid);
    let m = rms_db(&mid[secs(1.0)..]);
    assert!((m + 20.0).abs() <= 0.5, "1 kHz: {m}");
}

#[test]
fn eq_flat_is_bit_exact() {
    let x = speech_like(1.0, 0.0, 1.0, -20.0, 7);
    let mut y = x.clone();
    let mut eq = Eq::new(SR, &EqParams::default());
    assert!(eq.is_flat());
    eq.process(&mut y);
    assert_eq!(x, y);
}

#[test]
fn eq_presence_boost() {
    let p = EqParams { presence_db: 6.0, ..EqParams::default() };
    let mut hi = sine(3000.0, 2.0, -20.0);
    Eq::new(SR, &p).process(&mut hi);
    let h = rms_db(&hi[secs(1.0)..]);
    assert!((h + 14.0).abs() <= 0.5, "3 kHz: {h}");
    let mut lo = sine(200.0, 2.0, -20.0);
    Eq::new(SR, &p).process(&mut lo);
    let l = rms_db(&lo[secs(1.0)..]);
    assert!((l + 20.0).abs() <= 0.5, "200 Hz: {l}");
}

#[test]
fn clipping_runs_found() {
    let mut x = vec![0.0f32; SR as usize * 2];
    x[1000..1010].fill(1.0);
    x[1100..1105].fill(-1.0);
    x[48000] = 1.0;
    let mut r = ClipReport::default();
    // streaming: two calls with the right offsets
    detect_clipping(&x[..1050], 0, &mut r);
    detect_clipping(&x[1050..], 1050, &mut r);
    assert_eq!(r.samples, 16);
    assert_eq!(r.runs, vec![1000..1105, 48000..48001]);

    let mut clean = ClipReport::default();
    let s = sine(440.0, 1.0, -4.0); // peak -1 dBFS
    detect_clipping(&s, 0, &mut clean);
    assert_eq!(clean.samples, 0);
    assert!(clean.runs.is_empty());
    let _ = db(1.0);
    let _ = add(&[0.0], &[0.0]);
}
