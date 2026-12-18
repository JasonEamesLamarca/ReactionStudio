use rs_audio::duck::{DuckParams, duck_gain};
use rs_audio::loudness::{LoudnessTarget, measure, normalize};
use rs_audio::vad::{VadParams, detect_voice, detect_voice_adaptive};

const SR: u32 = 48_000;

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// Deterministic noise band-limited to roughly the speech band, at `level_db` RMS, in [from, to) seconds.
fn speech_like(len_s: f32, from: f32, to: f32, level_db: f32) -> Vec<f32> {
    let n = (len_s * SR as f32) as usize;
    let mut seed: u32 = 12345;
    let mut out = vec![0.0f32; n];
    let (mut lp1, mut lp2, mut hp_prev_in, mut hp_prev_out) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for (i, o) in out.iter_mut().enumerate() {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let w = (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
        // two one-pole low-passes (~3 kHz) then a one-pole high-pass (~300 Hz)
        lp1 += 0.33 * (w - lp1);
        lp2 += 0.33 * (lp1 - lp2);
        let hp = 0.96 * (hp_prev_out + lp2 - hp_prev_in);
        hp_prev_in = lp2;
        hp_prev_out = hp;
        let t = i as f32 / SR as f32;
        *o = if t >= from && t < to { hp } else { 0.0 };
    }
    // scale to the requested RMS over the burst
    let burst: Vec<f32> = out.iter().copied().filter(|v| *v != 0.0).collect();
    let rms = (burst.iter().map(|v| v * v).sum::<f32>() / burst.len().max(1) as f32).sqrt();
    let k = 10f32.powf(level_db / 20.0) / rms.max(1e-9);
    out.iter_mut().for_each(|v| *v *= k);
    out
}

fn at(g: &[f32], t: f32) -> f32 {
    db(g[(t * SR as f32) as usize])
}

#[test]
fn vad_finds_the_burst() {
    let mic = speech_like(8.0, 2.0, 4.0, -20.0);
    let v = detect_voice(&mic, SR, &VadParams::default());
    assert_eq!(v.len(), 1, "{v:?}");
    let (a, b) = (v[0].start as f32 / SR as f32, v[0].end as f32 / SR as f32);
    assert!((a - 2.0).abs() < 0.04, "start {a}");
    assert!((b - 4.3).abs() < 0.05, "end {b} (burst end + 300 ms hangover)");
}

#[test]
fn ducks_during_speech() {
    let mic = speech_like(8.0, 2.0, 4.0, -20.0);
    let g = duck_gain(
        &detect_voice(&mic, SR, &VadParams::default()),
        mic.len(),
        SR,
        &DuckParams::default(),
    );
    // the default depth: 18 dB since 2026-12-17 (owner: original in the background)
    assert!((at(&g, 3.0) + 18.0).abs() < 0.5, "gain at 3 s: {}", at(&g, 3.0));
    assert!(at(&g, 1.0).abs() < 0.01);
}

#[test]
fn smooth_transitions() {
    let mic = speech_like(8.0, 2.0, 4.0, -20.0);
    let g = duck_gain(
        &detect_voice(&mic, SR, &VadParams::default()),
        mic.len(),
        SR,
        &DuckParams::default(),
    );
    let step = (SR / 100) as usize; // 10 ms
    let worst = (0..g.len() - step)
        .map(|i| (db(g[i + step]) - db(g[i])).abs())
        .fold(0.0f32, f32::max);
    assert!(worst <= 1.5, "largest change in 10 ms: {worst} dB");
}

#[test]
fn restores_after_speech() {
    let p = DuckParams::default();
    let mic = speech_like(10.0, 2.0, 4.0, -20.0);
    let g = duck_gain(&detect_voice(&mic, SR, &VadParams::default()), mic.len(), SR, &p);
    let t = 4.0 + 0.3 + 5.0 * p.release_ms / 1000.0;
    assert!(at(&g, t).abs() < 0.5, "gain at {t}: {}", at(&g, t));
}

#[test]
fn silence_never_ducks() {
    let mut seed = 7u32;
    let quiet: Vec<f32> = (0..SR as usize * 5)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.0006 // about -70 dBFS
        })
        .collect();
    let v = detect_voice(&quiet, SR, &VadParams::default());
    assert!(v.is_empty(), "{v:?}");
    let g = duck_gain(&v, quiet.len(), SR, &DuckParams::default());
    assert!(g.iter().all(|&x| x == 1.0));
}

#[test]
fn normalize_hits_target() {
    // stereo 1 kHz tone at about -30 LUFS with sharp 0.9 transients every second
    let n = SR as usize * 20;
    let mut x = vec![0.0f32; n * 2];
    for i in 0..n {
        let t = i as f32 / SR as f32;
        let mut v = 0.04 * (2.0 * std::f32::consts::PI * 1000.0 * t).sin();
        if i % SR as usize == 0 {
            v = 0.9;
        }
        x[2 * i] = v;
        x[2 * i + 1] = v;
    }
    let target = LoudnessTarget::default();
    assert_eq!((target.lufs, target.true_peak_dbtp), (-16.0, -1.0));
    let rep = normalize(&mut x, 2, SR, &target).unwrap();
    let m = measure(&x, 2, SR).unwrap();
    assert!(
        (m.integrated_lufs + 16.0).abs() <= 0.5,
        "integrated {} ({rep:?})",
        m.integrated_lufs
    );
    assert!(m.true_peak_dbtp <= -1.0, "true peak {}", m.true_peak_dbtp);
}

/// White noise at `level_db` RMS (a room/preamp noise floor), deterministic.
fn white(len_s: f32, level_db: f32, seed: u32) -> Vec<f32> {
    let n = (len_s * SR as f32) as usize;
    let mut s = seed;
    let k = 10f32.powf(level_db / 20.0) * 3f32.sqrt(); // uniform [-1, 1) has RMS 1/sqrt(3)
    (0..n)
        .map(|_| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((s >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0) * k
        })
        .collect()
}

fn add(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(x, y)| x + y).collect()
}

/// A quiet laptop microphone (the winarm-laptop recording: speech around -50 to -36 dBFS) is still
/// found: the level is measured first and the threshold applied after the gain.
#[test]
fn quiet_speech_is_found() {
    let mic = add(&speech_like(8.0, 2.0, 4.0, -50.0), &white(8.0, -80.0, 7));
    assert!(
        detect_voice(&mic, SR, &VadParams::default()).is_empty(),
        "fixed threshold misses it"
    );
    let (v, g) = detect_voice_adaptive(&mic, SR, &VadParams::default());
    assert!(g > 10.0, "gain {g}");
    assert_eq!(v.len(), 1, "{v:?}");
    let a = v[0].start as f32 / SR as f32;
    assert!((a - 2.0).abs() < 0.1, "start {a}");
}

/// Steady speech-band room noise is not turned into speech by the gain.
#[test]
fn room_noise_is_not_speech() {
    let mic = speech_like(8.0, 0.0, 8.0, -60.0);
    let (v, g) = detect_voice_adaptive(&mic, SR, &VadParams::default());
    assert!(v.is_empty(), "noise taken for speech with gain {g}: {v:?}");
}

/// A normal-level microphone gets no gain and the same ranges as before.
#[test]
fn normal_level_unchanged() {
    let mic = speech_like(8.0, 2.0, 4.0, -20.0);
    let (v, g) = detect_voice_adaptive(&mic, SR, &VadParams::default());
    assert_eq!(g, 0.0);
    assert_eq!(v, detect_voice(&mic, SR, &VadParams::default()));
}

/// Stretches of digital silence (exact zeros, as in the winarm-laptop recording) do not count as the
/// noise floor.
#[test]
fn digital_silence_ignored() {
    let mut mic = add(&speech_like(8.0, 2.0, 4.0, -50.0), &white(8.0, -80.0, 9));
    mic[5 * SR as usize..].iter_mut().for_each(|v| *v = 0.0);
    let (v, _) = detect_voice_adaptive(&mic, SR, &VadParams::default());
    assert_eq!(v.len(), 1, "{v:?}");
}
