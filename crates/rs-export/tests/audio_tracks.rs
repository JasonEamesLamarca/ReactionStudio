use rs_core::CancelToken;
use rs_core::time::Ns;
use rs_export::audio::{MixSettings, render_tracks};
use rs_media::{MediaSource, StreamKind, probe};
use rs_session::journal::read_journal;
use rs_session::record::{Script, SessionDir, record};
use rs_session::sim::{SimCamera, SimMic};
use rs_session::timeline::{reconstruct, session_to_output};
use rs_testkit::analyze::{band_energy_db_samples, beep_onsets, decode_mono, tone_amplitude};
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, source_video};
use std::path::{Path, PathBuf};

fn script() -> Script {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/scripts/pause-seek-rate.json");
    Script::from_json(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// Source: continuous 440 Hz tone (beep_len = period). Session: the scripted 60 s session.
fn setup(tmp: &Path, src_channels: u16, mic_pattern: (f64, u32)) -> (PathBuf, SessionDir) {
    let src = tmp.join("source.mp4");
    source_video(
        &src,
        &FixtureSpec {
            duration_s: 30.0,
            fps: (30, 1),
            width: 160,
            height: 90,
            audio: Some(AudioFixture {
                sample_rate: 48_000,
                channels: src_channels,
                tone_hz: 440.0,
                beep_every_s: 1.0,
                beep_len_ms: 1000,
            }),
        },
    )
    .unwrap();
    let s = script();
    let cam = SimCamera::new(160, 90, (30, 1), Ns::ZERO, s.end);
    let mic = SimMic::new(48_000, 1, 1000.0, Ns::ZERO, s.end).with_pattern(mic_pattern.0, mic_pattern.1);
    let sd = record(
        &s,
        &MediaSource::File(src.clone()),
        &tmp.join("session"),
        Box::new(cam),
        Box::new(mic),
    )
    .unwrap();
    (src, sd)
}

fn render(
    tmp: &Path,
    src: &Path,
    sd: &SessionDir,
) -> (
    rs_export::audio::AudioTracks,
    rs_session::timeline::CompositeTimeline,
) {
    let meta = sd.meta().unwrap();
    let tl = reconstruct(&read_journal(&sd.journal()).unwrap(), meta.source_duration).unwrap();
    let out = tmp.join("tracks");
    std::fs::create_dir_all(&out).unwrap();
    let t = render_tracks(
        &tl,
        sd,
        &MediaSource::File(src.to_path_buf()),
        &MixSettings::default(),
        &out,
        &CancelToken::new(),
    )
    .unwrap();
    (t, tl)
}

fn window_db(x: &[f32], rate: u32, from: f64, to: f64, hz: f32) -> f64 {
    let (a, b) = ((from * rate as f64) as usize, (to * rate as f64) as usize);
    20.0 * tone_amplitude(&x[a..b.min(x.len())], rate, hz).max(1e-12).log10()
}

#[test]
fn tracks_are_separate_and_mapped_to_output_time() {
    let tmp = tempfile::tempdir().unwrap();
    let (src, sd) = setup(tmp.path(), 2, (1.0, 100));
    let (t, tl) = render(tmp.path(), &src, &sd);

    let (_, r1, orig) = decode_mono(&t.original, 0).unwrap();
    let (_, r2, comm) = decode_mono(&t.commentary, 0).unwrap();
    assert_eq!((r1, r2), (48_000, 48_000));
    // original_has_no_commentary / commentary_has_no_original
    assert!(band_energy_db_samples(&orig, r1, 1000.0) < -60.0);
    assert!(band_energy_db_samples(&comm, r2, 440.0) < -60.0);
    // original_silent_during_freeze (pause 10 s..15 s of the session = output 10..15 s)
    let seg = &orig[(10.2 * 48_000.0) as usize..(14.8 * 48_000.0) as usize];
    let rms = (seg.iter().map(|v| v * v).sum::<f32>() / seg.len() as f32).sqrt();
    assert!(20.0 * rms.max(1e-12).log10() < -70.0, "freeze rms {rms}");
    // and the tone is present while playing
    assert!(window_db(&orig, r1, 2.0, 3.0, 440.0) > -20.0);
    // beeps_land_on_output_time
    let on = beep_onsets(&t.commentary, 0, 1000.0).unwrap();
    let want: Vec<f64> = (0..60)
        .filter(|k| !(40..45).contains(k))
        .map(|k| {
            session_to_output(&tl, Ns::from_millis(k * 1000))
                .unwrap()
                .as_secs_f64()
        })
        .collect();
    assert_eq!(on.len(), want.len(), "{on:?}");
    for (a, b) in on.iter().zip(&want) {
        assert!((a - b).abs() < 0.02, "beep at {a}, expected {b}");
    }
    // all three tracks last exactly the output duration
    for p in [&t.original, &t.commentary, &t.mixed] {
        let d = probe(&MediaSource::File(p.clone()))
            .unwrap()
            .duration
            .unwrap()
            .as_secs_f64();
        assert!((d - tl.duration.as_secs_f64()).abs() < 0.05, "{p:?}: {d}");
    }
}

#[test]
fn mixed_ducks_original() {
    let tmp = tempfile::tempdir().unwrap();
    let (src, sd) = setup(tmp.path(), 2, (4.0, 400));
    let (t, _) = render(tmp.path(), &src, &sd);
    let (_, r, mixed) = decode_mono(&t.mixed, 0).unwrap();
    // beeps every 4 s of session time; 4 s and 16 s have output == session time and the source
    // playing through k + 3.9 s (the scripted pause freezes output 10..15 s, so 8 s is unusable)
    for k in [4.0, 16.0] {
        let ducked = window_db(&mixed, r, k + 0.3, k + 0.4, 440.0);
        let open = window_db(&mixed, r, k + 3.5, k + 3.9, 440.0);
        assert!(
            open - ducked >= 12.0,
            "at {k}s: open {open:.1} dB, ducked {ducked:.1} dB"
        );
    }
    assert!(t.loudness.gain_db.is_finite());
}

#[test]
fn channel_layouts() {
    for (ch, want) in [(1u16, 1u16), (6, 6)] {
        let tmp = tempfile::tempdir().unwrap();
        let (src, sd) = setup(tmp.path(), ch, (1.0, 100));
        let (t, _) = render(tmp.path(), &src, &sd);
        let chans = |p: &PathBuf| {
            probe(&MediaSource::File(p.clone()))
                .unwrap()
                .streams
                .iter()
                .find(|s| s.kind == StreamKind::Audio)
                .unwrap()
                .channels
        };
        assert_eq!(chans(&t.original), Some(want), "original for {ch}-channel source");
        assert_eq!(chans(&t.commentary), Some(2));
        assert_eq!(chans(&t.mixed), Some(2));
    }
}

/// Owner, 2026-12-17: by default the original sits in the background and the voice in front.
/// While the commentary speaks, the mix holds the original 6 dB down plus 18 dB of ducking (the
/// top of the spec's 12–18 dB range), so the voice-to-original ratio in the mix is at least
/// ~21 dB better than in the separate tracks (the ducker is at ~95 % of its depth 350 ms in).
#[test]
fn default_mix_puts_original_behind_voice() {
    let tmp = tempfile::tempdir().unwrap();
    let (src, sd) = setup(tmp.path(), 2, (4.0, 400));
    let (t, _) = render(tmp.path(), &src, &sd);
    let (_, r, mixed) = decode_mono(&t.mixed, 0).unwrap();
    let (_, _, orig) = decode_mono(&t.original, 0).unwrap();
    let (_, _, comm) = decode_mono(&t.commentary, 0).unwrap();
    for k in [4.0, 16.0] {
        let (a, b) = (k + 0.35, k + 0.4);
        let tracks = window_db(&comm, r, a, b, 1000.0) - window_db(&orig, r, a, b, 440.0);
        let mix = window_db(&mixed, r, a, b, 1000.0) - window_db(&mixed, r, a, b, 440.0);
        assert!(
            mix - tracks >= 21.0,
            "at {k}s: voice over original {mix:.1} dB in the mix, {tracks:.1} dB in the tracks"
        );
    }
}
