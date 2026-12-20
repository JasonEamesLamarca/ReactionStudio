//! Voice processing (spec §9): filters, clipping, dynamics, noise reduction, echo cancellation and
//! the chain, on synthetic signals with known answers.
use rs_audio::aec::{EchoCanceller, estimate_delay};
use rs_audio::clip::{ClipReport, detect_clipping};
use rs_audio::denoise::Denoiser;
use rs_audio::dynamics::{Agc, AgcParams, Compressor, CompressorParams};
use rs_audio::filters::{Eq, EqParams, HighPass};
use rs_audio::vad::VadParams;
use rs_audio::voice::{VoiceChain, VoiceSettings, process_voice};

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
    assert!(
        rms_db(&low[secs(1.0)..]) <= -40.0,
        "30 Hz: {}",
        rms_db(&low[secs(1.0)..])
    );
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
    let p = EqParams {
        presence_db: 6.0,
        ..EqParams::default()
    };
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

// ---------------------------------------------------------------- Task 2: compressor, AGC

fn peak_db(x: &[f32]) -> f32 {
    db(x.iter().fold(0.0f32, |m, v| m.max(v.abs())))
}

/// 1 kHz sine with a −40 dBFS peak for 1 s, then a −4 dBFS peak (20 dB over −24) for 1 s.
fn step() -> Vec<f32> {
    let amp = |d: f32| 10f32.powf(d / 20.0);
    (0..secs(2.0))
        .map(|i| {
            let a = if i < secs(1.0) { amp(-40.0) } else { amp(-4.0) };
            a * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / SR as f32).sin()
        })
        .collect()
}

fn hard_knee() -> CompressorParams {
    CompressorParams {
        knee_db: 0.0,
        ratio: 3.0,
        threshold_db: -24.0,
        ..CompressorParams::default()
    }
}

#[test]
fn compressor_ratio() {
    let x = step();
    let mut y = x.clone();
    Compressor::new(SR, &hard_knee()).process(&mut y);
    let steady = peak_db(&y[secs(1.5)..]);
    assert!((steady - (-24.0 + 20.0 / 3.0)).abs() <= 0.5, "steady {steady}");
    let below = peak_db(&y[secs(0.5)..secs(1.0)]);
    assert!((below + 40.0).abs() <= 0.1, "below threshold {below}");
}

#[test]
fn compressor_attack() {
    let mut y = step();
    Compressor::new(SR, &hard_knee()).process(&mut y);
    let steady = peak_db(&y[secs(1.5)..]);
    let at50 = peak_db(&y[secs(1.045)..secs(1.055)]);
    assert!((at50 - steady).abs() <= 3.0, "at 50 ms {at50} vs {steady}");
}

/// Speech-like bursts of 0.8 s with 0.4 s pauses over `len_s`, at `level_db` within the bursts.
fn bursts(len_s: f32, level_db: f32, seed: u32) -> Vec<f32> {
    let x = speech_like(len_s, 0.0, len_s, level_db, seed);
    x.iter()
        .enumerate()
        .map(|(i, v)| {
            if (i as f32 / SR as f32) % 1.2 < 0.8 {
                *v
            } else {
                0.0
            }
        })
        .collect()
}

#[test]
fn agc_brings_quiet_voice_up() {
    let mut x = bursts(10.0, -40.0, 3);
    Agc::new(SR, &AgcParams::default(), &VadParams::default()).process(&mut x);
    // the bursts within 6–10 s: 6.0–6.8, 7.2–8.0, 8.4–9.2
    let r = rms_db(
        &[
            &x[secs(6.0)..secs(6.8)],
            &x[secs(7.2)..secs(8.0)],
            &x[secs(8.4)..secs(9.2)],
        ]
        .concat(),
    );
    assert!((r + 20.0).abs() <= 2.0, "voiced RMS {r}");
}

#[test]
fn agc_caps_gain_and_ignores_silence() {
    let mut quiet = noise(5.0, -70.0, 9);
    let mut agc = Agc::new(SR, &AgcParams::default(), &VadParams::default());
    agc.process(&mut quiet);
    assert!(agc.gain_db().abs() <= 0.1, "gain on silence {}", agc.gain_db());

    // a VAD threshold of -70 makes the -60 dBFS voice count as voiced; it would need +40 dB
    let vad = VadParams {
        threshold_db: -70.0,
        ..VadParams::default()
    };
    let mut agc = Agc::new(SR, &AgcParams::default(), &vad);
    let mut v = bursts(20.0, -60.0, 4);
    let mut max = f32::MIN;
    for c in v.chunks_mut(960) {
        agc.process(c);
        max = max.max(agc.gain_db());
    }
    assert!(max <= 24.0 + 1e-3, "gain {max}");
    assert!(max >= 23.0, "gain did not reach the cap: {max}");
}

// ---------------------------------------------------------------- Task 3: noise reduction

/// Run `x` through a denoiser in blocks of `block`, flush, drop the latency: same length as `x`.
fn denoise(x: &[f32], block: usize) -> Vec<f32> {
    let mut d = Denoiser::new(SR, 12.0);
    let mut out = Vec::new();
    for c in x.chunks(block) {
        out.extend(d.process(c));
    }
    out.extend(d.flush());
    let lat = d.latency();
    assert_eq!(out.len(), x.len() + lat, "output length");
    out.drain(..lat);
    out
}

#[test]
fn denoise_lowers_steady_noise() {
    let n = noise(6.0, -50.0, 21);
    let v = add(
        &speech_like(6.0, 2.0, 3.0, -20.0, 22),
        &speech_like(6.0, 4.0, 5.0, -20.0, 23),
    );
    let x = add(&n, &v);
    let y = denoise(&x, 4800);
    let (nin, nout) = (rms_db(&x[secs(5.5)..]), rms_db(&y[secs(5.5)..]));
    assert!(nin - nout >= 9.0, "noise {nin} -> {nout}");
    for (a, b) in [(2.0, 3.0), (4.0, 5.0)] {
        let (vin, vout) = (rms_db(&x[secs(a)..secs(b)]), rms_db(&y[secs(a)..secs(b)]));
        assert!((vin - vout).abs() <= 3.0, "voice {vin} -> {vout}");
    }
}

#[test]
fn denoise_length_exact() {
    let x = noise(1.0, -30.0, 5)[..12_345].to_vec();
    assert_eq!(denoise(&x, 1000).len(), 12_345);
    assert_eq!(denoise(&x[..7], 1000).len(), 7);
    assert_eq!(denoise(&[], 1000).len(), 0);
}

#[test]
fn denoise_silence_no_nan() {
    let y = denoise(&vec![0.0; 30_000], 4096);
    assert!(y.iter().all(|v| *v == 0.0));
}

// ---------------------------------------------------------------- Task 4: echo cancellation

/// What a microphone hears of `reference` from a speaker: the direct sound `delay_ms` late at
/// `gain_db`, plus 8 decaying reflections over the next 40 ms.
fn room_echo(reference: &[f32], delay_ms: f32, gain_db: f32) -> Vec<f32> {
    let g = 10f32.powf(gain_db / 20.0);
    let taps: Vec<(usize, f32)> = (0..9)
        .map(|i| {
            let d = delay_ms + 5.0 * i as f32;
            let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
            (((d / 1000.0) * SR as f32) as usize, sign * g * 0.6f32.powi(i))
        })
        .collect();
    let mut y = vec![0.0f32; reference.len()];
    for (d, a) in taps {
        for n in d..y.len() {
            y[n] += a * reference[n - d];
        }
    }
    y
}

fn cancel(mic: &[f32], reference: &[f32], delay: usize) -> (Vec<f32>, rs_audio::aec::EchoReport) {
    let mut c = EchoCanceller::new(SR, 200, delay);
    let mut out = Vec::new();
    for (m, r) in mic.chunks(4800).zip(reference.chunks(4800)) {
        out.extend(c.process(m, r));
    }
    out.extend(c.flush());
    assert_eq!(out.len(), mic.len());
    (out, c.report())
}

#[test]
fn delay_found() {
    let r = speech_like(8.0, 0.0, 8.0, -20.0, 31);
    let mic = room_echo(&r, 30.0, -6.0);
    let (d, corr) = estimate_delay(&mic, &r, SR, 500).expect("a delay");
    let ms = d as f32 * 1000.0 / SR as f32;
    assert!((ms - 30.0).abs() <= 1.0, "delay {ms} ms");
    assert!(corr >= 0.3, "correlation {corr}");
}

#[test]
fn echo_removed() {
    let r = speech_like(8.0, 0.0, 8.0, -20.0, 31);
    let voice = speech_like(8.0, 4.0, 5.0, -20.0, 32);
    let mic = add(&room_echo(&r, 30.0, -6.0), &voice);
    let (d, _) = estimate_delay(&mic, &r, SR, 500).expect("a delay");
    let (out, rep) = cancel(&mic, &r, d);
    let (min, mout) = (rms_db(&mic[secs(6.0)..]), rms_db(&out[secs(6.0)..]));
    assert!(min - mout >= 20.0, "echo {min} -> {mout}");
    let (vin, vout) = (
        rms_db(&voice[secs(4.0)..secs(5.0)]),
        rms_db(&out[secs(4.0)..secs(5.0)]),
    );
    assert!((vin - vout).abs() <= 3.0, "voice {vin} -> {vout}");
    assert!(
        rep.detected && rep.erle_db >= 20.0 && !rep.needs_headphones(),
        "{rep:?}"
    );
    assert!((rep.delay_ms - 30.0).abs() <= 1.0, "{rep:?}");
}

#[test]
fn silent_reference_passes_voice_through() {
    let voice = speech_like(3.0, 0.5, 2.5, -20.0, 33);
    assert!(estimate_delay(&voice, &vec![0.0; voice.len()], SR, 500).is_none());
}

#[test]
fn unrelated_reference_not_detected() {
    let mic = speech_like(6.0, 0.0, 6.0, -20.0, 34);
    let r = speech_like(6.0, 0.0, 6.0, -20.0, 35);
    assert!(estimate_delay(&mic, &r, SR, 500).is_none_or(|(_, c)| c < 0.3));
}

// ---------------------------------------------------------------- Task 5: the chain

#[test]
fn chain_off_is_bit_exact() {
    let mut mic = speech_like(2.0, 0.0, 2.0, -20.0, 41);
    mic[100] = 1.0;
    let off = VoiceSettings {
        enabled: false,
        ..VoiceSettings::default()
    };
    let (y, rep) = process_voice(&mic, None, SR, &off, &VadParams::default());
    assert_eq!(y, mic);
    assert_eq!(rep.clipping.samples, 1);
    assert!(rep.echo.is_none());
}

#[test]
fn chain_defaults_improve_echoey_noisy_voice() {
    let r = speech_like(10.0, 0.0, 10.0, -20.0, 42);
    let voice = add(
        &speech_like(10.0, 2.0, 3.5, -35.0, 43),
        &speech_like(10.0, 5.0, 6.5, -35.0, 44),
    );
    let echo = room_echo(&r, 30.0, -6.0);
    let mic = add(&add(&echo, &noise(10.0, -50.0, 45)), &voice);
    let (y, rep) = process_voice(
        &mic,
        Some(&r),
        SR,
        &VoiceSettings::default(),
        &VadParams::default(),
    );
    assert_eq!(y.len(), mic.len());
    // voice over echo before (from the separate components) and after (voice window over an
    // echo-only window of the output, so the chain's gain cancels out)
    let before = rms_db(&voice[secs(5.0)..secs(6.5)]) - rms_db(&echo[secs(8.0)..]);
    let after = rms_db(&y[secs(5.0)..secs(6.5)]) - rms_db(&y[secs(8.0)..]);
    assert!(after - before >= 20.0, "voice/echo {before} -> {after}");
    let v = rms_db(&y[secs(5.0)..secs(6.5)]);
    assert!((v + 20.0).abs() <= 3.0, "voice level {v}");
    assert!(rep.echo.is_some_and(|e| e.detected), "{rep:?}");
}

#[test]
fn chain_unrelated_reference_keeps_voice() {
    let mic = speech_like(6.0, 1.0, 5.0, -25.0, 46);
    let r = speech_like(6.0, 0.0, 6.0, -20.0, 47);
    let s = VoiceSettings::default();
    let (with, rep) = process_voice(&mic, Some(&r), SR, &s, &VadParams::default());
    let (without, _) = process_voice(&mic, None, SR, &s, &VadParams::default());
    assert!(rep.echo.is_none(), "{rep:?}");
    assert_eq!(with, without);
}

#[test]
fn chain_handles_silence_and_tiny_input() {
    for n in [0usize, 1, 100, 48_000] {
        let z = vec![0.0f32; n];
        let (y, rep) = process_voice(&z, Some(&z), SR, &VoiceSettings::default(), &VadParams::default());
        assert_eq!(y.len(), n);
        assert!(y.iter().all(|v| *v == 0.0), "n = {n}");
        assert_eq!(rep.clipping.samples, 0);
    }
}

#[test]
fn chain_streaming_equals_whole() {
    let r = speech_like(6.0, 0.0, 6.0, -20.0, 48);
    let mic = add(&room_echo(&r, 20.0, -6.0), &speech_like(6.0, 3.0, 4.0, -30.0, 49));
    let (s, vad) = (VoiceSettings::default(), VadParams::default());
    let (whole, _) = process_voice(&mic, Some(&r), SR, &s, &vad);
    let e = estimate_delay(&mic, &r, SR, 500).expect("delay");
    let mut c = VoiceChain::new(SR, &s, &vad, Some(e));
    c.warm_up(&mic, &r);
    let mut y = Vec::new();
    for (m, rr) in mic.chunks(4800).zip(r.chunks(4800)) {
        y.extend(c.process(m, rr));
    }
    let (tail, _) = c.finish();
    y.extend(tail);
    assert_eq!(y.len(), whole.len());
    let worst = y
        .iter()
        .zip(&whole)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(worst <= 1e-6, "max difference {worst}");
}

#[test]
fn warm_up_removes_echo_from_the_start() {
    let r = speech_like(8.0, 0.0, 8.0, -20.0, 50);
    let mic = room_echo(&r, 30.0, -6.0);
    let s = VoiceSettings {
        noise_reduction: false,
        agc: false,
        compressor: false,
        ..VoiceSettings::default()
    };
    let (y, rep) = process_voice(&mic, Some(&r), SR, &s, &VadParams::default());
    let (a, b) = (rms_db(&mic[..secs(2.0)]), rms_db(&y[..secs(2.0)]));
    assert!(a - b >= 15.0, "first 2 s: {a} -> {b}");
    assert!(rep.echo.is_some_and(|e| e.erle_db >= 20.0), "{rep:?}");
}

#[test]
fn inverted_echo_delay_found() {
    // a speaker or microphone that inverts the polarity (review I3)
    let r = speech_like(8.0, 0.0, 8.0, -20.0, 31);
    let mic: Vec<f32> = room_echo(&r, 30.0, -6.0).iter().map(|v| -v).collect();
    let (d, corr) = estimate_delay(&mic, &r, SR, 500).expect("a delay");
    let ms = d as f32 * 1000.0 / SR as f32;
    assert!((ms - 30.0).abs() <= 1.0, "delay {ms} ms");
    assert!(corr >= 0.3, "correlation {corr}");
}

#[test]
fn echo_that_stays_brings_headphones_advice() {
    // a speaker driven into distortion: the linear canceller removes little of it, and the
    // export must say so (spec §9: headphones when echo cannot be removed; review I2)
    let r = speech_like(10.0, 0.0, 10.0, -20.0, 41);
    let mic: Vec<f32> = room_echo(&r, 30.0, -6.0)
        .iter()
        .map(|v| v.clamp(-0.02, 0.02))
        .collect();
    let (_, rep) = process_voice(
        &mic,
        Some(&r),
        SR,
        &VoiceSettings::default(),
        &VadParams::default(),
    );
    let e = rep.echo.expect("echo cancellation ran");
    assert!(e.needs_headphones(), "{e:?}");
}
