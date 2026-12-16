use ffmpeg_next as ff;
use rs_media::MediaSource;
use rs_media::audio::AudioReader;
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, source_video};

fn tone_source(dir: &std::path::Path, rate: u32) -> std::path::PathBuf {
    let p = dir.join(format!("tone-{rate}.mp4"));
    source_video(
        &p,
        &FixtureSpec {
            duration_s: 3.0,
            fps: (30, 1),
            width: 64,
            height: 36,
            // beep_len == period: a continuous 440 Hz tone
            audio: Some(AudioFixture {
                sample_rate: rate,
                channels: 1,
                tone_hz: 440.0,
                beep_every_s: 1.0,
                beep_len_ms: 1000,
            }),
        },
    )
    .unwrap();
    p
}

/// Upsampling (22.05 kHz and 44.1 kHz to 48 kHz) must not insert silence or stretch time.
#[test]
fn upsampling_is_continuous() {
    let tmp = tempfile::tempdir().unwrap();
    for rate in [22_050u32, 44_100] {
        let src = tone_source(tmp.path(), rate);
        let mut r = AudioReader::open(&MediaSource::File(src), 48_000, Some(ff::ChannelLayout::MONO))
            .unwrap()
            .unwrap();
        let x = r.read(48_000 * 3).unwrap();
        // inside the tone (skip encoder priming and the tail), no run of near-silence longer than 1 ms
        let body = &x[4_800..48_000 * 3 - 9_600];
        let mut run = 0usize;
        let mut worst = 0usize;
        for v in body {
            run = if v.abs() < 1e-3 { run + 1 } else { 0 };
            worst = worst.max(run);
        }
        assert!(
            worst < 48,
            "{rate} Hz: silent run of {worst} samples inside the tone"
        );
        // zero crossings give the frequency: time is not stretched
        let crossings = body.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64;
        let hz = crossings / (body.len() as f64 / 48_000.0);
        assert!(
            (hz - 440.0).abs() < 2.0,
            "{rate} Hz source read at 48 kHz: tone measures {hz:.1} Hz"
        );
    }
}

#[cfg(target_os = "linux")]
fn rss_bytes() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    let kb: u64 = s
        .lines()
        .find(|l| l.starts_with("VmRSS:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse().ok())
        .unwrap();
    kb * 1024
}

/// A timestamp that jumps an hour ahead (damaged or hostile file) must not make the reader
/// allocate the whole gap: memory stays bounded and the audio after the jump is still found.
#[cfg(target_os = "linux")]
#[test]
fn timestamp_jump_is_bounded() {
    use rs_core::time::Ns;
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("gap.mkv");
    let st = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=f=440:d=2:sample_rate=48000",
        ])
        .args(["-af", "asetpts=PTS+gte(T\\,1)*3600/TB", "-c:a", "pcm_f32le"])
        .arg(&p)
        .status()
        .expect("ffmpeg on PATH");
    assert!(st.success());
    let mut r = AudioReader::open(&MediaSource::File(p), 48_000, Some(ff::ChannelLayout::MONO))
        .unwrap()
        .unwrap();
    let before = rss_bytes();
    let a = r.read(48_000).unwrap(); // tone
    let b = r.read(48_000).unwrap(); // inside the gap: silence
    let grown = rss_bytes().saturating_sub(before);
    assert!(grown < 200 << 20, "reader grew by {} MiB", grown >> 20);
    let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak(&a[4_800..43_200]) > 0.05, "tone before the jump");
    // the last frame before the jump (pts 0.981 s, 1024 samples) runs to ~1.003 s
    assert!(peak(&b[960..]) < 1e-4, "silence in the gap");
    r.seek(Ns::from_millis(3_601_100)).unwrap();
    let c = r.read(24_000).unwrap();
    assert!(peak(&c) > 0.05, "tone after the jump");
}
