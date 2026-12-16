// The virtual mic is a PulseAudio null sink through ALSA: Linux only. `test_mic.rs` covers the
// software test mic everywhere.
#![cfg(target_os = "linux")]
//! Microphone capture against the paced virtual mic `rs_test` (see `rs_testkit::mic`), plus the
//! device-to-session timestamp mapper.
use rs_capture::{Mapper, Meter, MicCapture, MicSpec, list_mics};
use rs_core::time::Ns;
use rs_session::capture::{AudioCapture, AudioFormat};
use rs_session::clock::{Clock, MonotonicClock};
use rs_testkit::analyze::tone_amplitude;
use rs_testkit::mic::{RATE, TestMic, tone_s16};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

static MIC: OnceLock<TestMic> = OnceLock::new();
/// The tests share one sink, so they take turns.
static SERIAL: Mutex<()> = Mutex::new(());

fn mic() -> (MutexGuard<'static, ()>, &'static TestMic) {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let m = MIC.get_or_init(|| {
        let m = TestMic::start().expect("virtual test mic (pulseaudio, pacat, ALSA pulse plugin)");
        // SAFETY: set once, under SERIAL, before this process makes its first ALSA call; the other
        // tests in this binary that read the environment (the mapper tests) do not use ALSA.
        unsafe { std::env::set_var("ALSA_CONFIG_PATH", m.alsa_config()) };
        m
    });
    (guard, m)
}

struct Rec {
    /// Mono samples, -1..1.
    samples: Vec<f32>,
    /// (session time ns, frames) per chunk.
    chunks: Vec<(i64, usize)>,
    wall: Duration,
    meter: Arc<Meter>,
}

/// Play a 1 kHz tone at `amp` and capture `secs` of it from `rs_test` with `gain_db`.
fn record(amp: f32, gain_db: f32, secs: f64) -> Rec {
    let (_g, m) = mic();
    let mut player = m.play(&tone_s16(1000.0, amp, RATE, secs as f32 + 6.0)).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let clock: Arc<dyn Clock> = Arc::new(MonotonicClock::new());
    let spec = MicSpec {
        device: Some("rs_test".into()),
        want: AudioFormat {
            rate: RATE,
            channels: 1,
        },
        gain_db,
    };
    let mut cap = MicCapture::open(&spec, clock.clone()).expect("open rs_test");
    assert_eq!(cap.format(), spec.want);
    let meter = cap.meter();
    let start = Instant::now();
    let (mut samples, mut chunks) = (Vec::new(), Vec::new());
    while (samples.len() as f64) < secs * RATE as f64 && start.elapsed().as_secs_f64() < secs + 6.0 {
        let c = cap.next_chunk().expect("chunk").expect("not ended");
        assert!(c.t <= clock.now(), "a chunk is stamped before it is received");
        let n = c.frame.samples();
        let bytes = &c.frame.data(0)[..n * 2];
        samples.extend(
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b) as f32 / 32768.0),
        );
        chunks.push((c.t.0, n));
    }
    let wall = start.elapsed();
    drop(cap);
    let _ = player.kill();
    let _ = player.wait();
    Rec {
        samples,
        chunks,
        wall,
        meter,
    }
}

/// Skip the first `skip_s` (stream start-up) and measure the 1 kHz amplitude.
fn amp_after(r: &Rec, skip_s: f64) -> f64 {
    let k = (skip_s * RATE as f64) as usize;
    tone_amplitude(&r.samples[k..], RATE, 1000.0)
}

#[test]
fn lists_test_mic() {
    let (_g, _m) = mic();
    let mics = list_mics().unwrap();
    assert!(
        mics.iter()
            .any(|d| d.id.contains("rs_test") || d.name.contains("rs_test")),
        "{:?}",
        mics.iter().map(|d| (&d.id, &d.name)).collect::<Vec<_>>()
    );
    // ALSA helper plugins that cannot capture (rate converters, upmix, …) are not microphones
    let unusable: Vec<_> = mics
        .iter()
        .filter(|d| d.channels.is_empty() || d.rates.is_empty())
        .map(|d| &d.id)
        .collect();
    assert!(
        unusable.is_empty(),
        "listed without any capture format: {unusable:?}"
    );
    // ALSA's `null` pcm ("discard all samples or generate zero samples") is no microphone either:
    // it delivers silence faster than real time
    assert!(
        !mics.iter().any(|d| d.id == "alsa:null"),
        "null pcm listed as a microphone"
    );
}

#[test]
fn alsa_file_device_records_tone() {
    let r = record(0.5, 0.0, 2.0);
    let secs = r.samples.len() as f64 / RATE as f64;
    assert!(secs >= 1.9, "only {secs} s captured in {:?}", r.wall);
    assert!(
        r.wall.as_secs_f64() >= 1.8,
        "capture not paced: {secs} s in {:?}",
        r.wall
    );
    let a = amp_after(&r, 0.25);
    assert!(a > 0.1, "1 kHz amplitude {a}");
    for w in r.chunks.windows(2) {
        let end = w[0].0 + w[0].1 as i64 * 1_000_000_000 / RATE as i64;
        let gap_ms = (w[1].0 - end).abs() as f64 / 1e6;
        assert!(gap_ms < 25.0, "timestamp gap {gap_ms} ms between chunks");
    }
}

#[test]
fn gain_applies() {
    let a0 = amp_after(&record(0.25, 0.0, 1.5), 0.25);
    let a6 = amp_after(&record(0.25, 20.0 * 2f32.log10(), 1.5), 0.25);
    let ratio = a6 / a0;
    assert!((ratio - 2.0).abs() <= 0.1, "+6 dB gave x{ratio} ({a0} -> {a6})");

    let r = record(0.8, 20.0 * 2f32.log10(), 1.5);
    assert!(r.meter.clipped() > 0, "clipping not counted");
    // a clipped sine keeps (more than) its fundamental; wrapped samples would destroy it
    let a = amp_after(&r, 0.25);
    assert!(a > 0.9, "clipped tone amplitude {a}: samples wrapped?");
}

#[test]
fn meter_reports_level() {
    let r = record(0.5, 0.0, 1.0);
    let want_peak = 20.0 * 0.5f32.log10();
    let want_rms = 20.0 * (0.5f32 / 2f32.sqrt()).log10();
    assert!(
        (r.meter.peak_db() - want_peak).abs() <= 1.0,
        "peak {} dB",
        r.meter.peak_db()
    );
    assert!(
        (r.meter.rms_db() - want_rms).abs() <= 1.0,
        "rms {} dB",
        r.meter.rms_db()
    );
}

#[test]
fn mapper_drift() {
    // device clock 1000 ppm fast, observed every 10 ms for 60 s, no latency
    let mut m = Mapper::new();
    for k in 0..6000i64 {
        let sess = k * 10_000_000;
        let dev_us = (sess as f64 * 1.001 / 1000.0) as i64;
        m.observe(dev_us, Ns(sess));
        let err_ms = (m.map(dev_us).0 - sess).abs() as f64 / 1e6;
        assert!(
            err_ms <= 20.0,
            "mapped {err_ms} ms off at {} s",
            sess as f64 / 1e9
        );
    }
    let ppm = m.drift_ppm();
    assert!((ppm - 1000.0).abs() <= 50.0, "drift {ppm} ppm");
}

#[test]
fn mapper_ignores_callback_jitter() {
    // same clock rate, observations late by 0..30 ms (bursty callbacks)
    let mut m = Mapper::new();
    let mut seed = 12345u64;
    for k in 0..6000i64 {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let late = ((seed >> 33) % 30_000_000) as i64;
        let sess = k * 10_000_000;
        let dev_us = sess / 1000;
        m.observe(dev_us, Ns(sess + late));
        let err_ms = (m.map(dev_us).0 - sess).abs() as f64 / 1e6;
        assert!(
            err_ms <= 30.0,
            "mapped {err_ms} ms off at {} s",
            sess as f64 / 1e9
        );
    }
    assert!(
        m.reanchors() <= 1,
        "{} re-anchors from jitter alone",
        m.reanchors()
    );
    assert!(
        m.drift_ppm().abs() < 100.0,
        "drift {} ppm from jitter alone",
        m.drift_ppm()
    );
}
