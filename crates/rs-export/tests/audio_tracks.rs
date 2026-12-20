use rs_audio::voice::VoiceSettings;
use rs_core::CancelToken;
use rs_core::time::Ns;
use rs_export::audio::{MixSettings, render_excerpt, render_tracks};
use rs_export::voice_warnings;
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
    render_with(tmp, src, sd, &MixSettings::default())
}

fn render_with(
    tmp: &Path,
    src: &Path,
    sd: &SessionDir,
    mix: &MixSettings,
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
        mix,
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

// ---------------------------------------------------------------- Plan 5: the voice chain in the export

const ECHO_DELAY: usize = 1920; // 40 ms

fn beeped_source() -> AudioFixture {
    AudioFixture {
        sample_rate: 48_000,
        channels: 2,
        tone_hz: 440.0,
        beep_every_s: 0.5,
        beep_len_ms: 300,
    }
}

/// A 12 s session that only plays (output time = session time = source time). The microphone
/// hears `clip` (mono, from session time 0) plus 1 kHz "voice" beeps of 400 ms every 4 s.
fn plain_session(tmp: &Path, audio: Option<AudioFixture>, clip: Vec<f32>) -> (PathBuf, SessionDir) {
    let src = tmp.join("source.mp4");
    let spec = FixtureSpec {
        duration_s: 15.0,
        fps: (30, 1),
        width: 160,
        height: 90,
        audio,
    };
    source_video(&src, &spec).unwrap();
    let s: Script =
        serde_json::from_str(r#"{"end":12000000000,"events":[{"t":0,"ev":{"Play":{"src":0}}}]}"#).unwrap();
    let cam = SimCamera::new(160, 90, (30, 1), Ns::ZERO, s.end);
    let mic = SimMic::new(48_000, 1, 1000.0, Ns::ZERO, s.end)
        .with_pattern(4.0, 400)
        .with_clip(clip, Ns::ZERO);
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

fn echo_of(f: &AudioFixture, len: usize, gain: f32) -> Vec<f32> {
    (0..len)
        .map(|n| {
            if n < ECHO_DELAY {
                0.0
            } else {
                gain * f.sample((n - ECHO_DELAY) as u64)
            }
        })
        .collect()
}

#[test]
fn voice_processing_removes_echo_of_original() {
    let tmp = tempfile::tempdir().unwrap();
    let f = beeped_source();
    let (src, sd) = plain_session(tmp.path(), Some(beeped_source()), echo_of(&f, 12 * 48_000, 0.3));
    let (t, _) = render(tmp.path(), &src, &sd);
    let (_, r, raw) = decode_mono(&sd.mic(), 0).unwrap();
    let (_, _, comm) = decode_mono(&t.commentary, 0).unwrap();
    // voice (1 kHz beep at 8.0–8.4 s) over echo (440 Hz in a source beep, 9.1–9.3 s)
    let ratio = |x: &[f32]| window_db(x, r, 8.1, 8.3, 1000.0) - window_db(x, r, 9.1, 9.3, 440.0);
    let (before, after) = (ratio(&raw), ratio(&comm));
    assert!(
        after - before >= 15.0,
        "voice over echo {before:.1} -> {after:.1} dB"
    );
    assert!(t.voice.echo.is_some_and(|e| e.detected), "{:?}", t.voice);
}

#[test]
fn voice_processing_keeps_timeline_length() {
    let tmp = tempfile::tempdir().unwrap();
    let (src, sd) = setup(tmp.path(), 2, (1.0, 100));
    let (t, tl) = render(tmp.path(), &src, &sd);
    let want = (tl.duration.0 as i128 * 48_000 / 1_000_000_000) as usize;
    let (_, _, orig) = decode_mono(&t.original, 0).unwrap();
    let (_, _, comm) = decode_mono(&t.commentary, 0).unwrap();
    assert_eq!(orig.len(), want);
    assert_eq!(comm.len(), want);
}

#[test]
fn voice_off_matches_unprocessed_path() {
    // master switch off (the old single pass) == switched on with every stage off (the new two
    // passes): the second pass must hand the microphone through untouched
    let tmp = tempfile::tempdir().unwrap();
    let f = beeped_source();
    let (src, sd) = plain_session(tmp.path(), Some(beeped_source()), echo_of(&f, 12 * 48_000, 0.3));
    let off = MixSettings {
        voice: VoiceSettings {
            enabled: false,
            ..VoiceSettings::default()
        },
        ..MixSettings::default()
    };
    let none = VoiceSettings {
        highpass: false,
        echo_cancel: false,
        noise_reduction: false,
        agc: false,
        compressor: false,
        ..VoiceSettings::default()
    };
    let bare = MixSettings {
        voice: none,
        ..MixSettings::default()
    };
    let (a, _) = render_with(&tmp.path().join("a"), &src, &sd, &off);
    let (b, _) = render_with(&tmp.path().join("b"), &src, &sd, &bare);
    let (_, _, x) = decode_mono(&a.commentary, 0).unwrap();
    let (_, _, y) = decode_mono(&b.commentary, 0).unwrap();
    assert_eq!(x.len(), y.len());
    let worst = x
        .iter()
        .zip(&y)
        .map(|(p, q)| (p - q).abs())
        .fold(0.0f32, f32::max);
    assert!(worst <= 1e-6, "max difference {worst}");
    assert!(a.voice.echo.is_none() && b.voice.echo.is_none());
}

#[test]
fn export_source_without_audio() {
    let tmp = tempfile::tempdir().unwrap();
    let (src, sd) = plain_session(tmp.path(), None, Vec::new());
    let (t, _) = render(tmp.path(), &src, &sd);
    assert!(t.voice.echo.is_none(), "{:?}", t.voice);
    assert!(voice_warnings(&t.voice).is_empty());
}

#[test]
fn clipping_reported_in_warnings() {
    let tmp = tempfile::tempdir().unwrap();
    let mut clip = vec![0.0f32; 3 * 48_000];
    clip[2 * 48_000..2 * 48_000 + 480].fill(1.0);
    let (src, sd) = plain_session(tmp.path(), Some(beeped_source()), clip);
    let (t, _) = render(tmp.path(), &src, &sd);
    assert!(t.voice.clipping.samples >= 400, "{:?}", t.voice.clipping);
    let w = voice_warnings(&t.voice);
    assert!(w.iter().any(|s| s.starts_with("microphone clipped")), "{w:?}");
}

#[test]
fn old_project_json_gets_voice_defaults() {
    // a project saved before Plan 5 has no "voice" in its mix
    let mut v = serde_json::to_value(MixSettings::default()).unwrap();
    v.as_object_mut().unwrap().remove("voice");
    let m: MixSettings = serde_json::from_value(v).unwrap();
    assert_eq!(m.voice, VoiceSettings::default());
}

#[test]
fn excerpt_length_and_levels() {
    let tmp = tempfile::tempdir().unwrap();
    let (src, sd) = setup(tmp.path(), 2, (1.0, 100));
    let meta = sd.meta().unwrap();
    let tl = reconstruct(&read_journal(&sd.journal()).unwrap(), meta.source_duration).unwrap();
    let x = render_excerpt(
        &tl,
        &sd,
        &MediaSource::File(src.clone()),
        &MixSettings::default(),
        Ns::from_millis(3000),
        Ns::from_millis(5000),
        &CancelToken::new(),
    )
    .unwrap();
    for part in [&x.original, &x.commentary, &x.mixed] {
        assert_eq!(part.len(), 5 * 48_000 * 2);
    }
    assert!(x.levels.iter().all(|l| l.is_finite()), "{:?}", x.levels);
    // the source tone plays and the voice beeps in the excerpt
    assert!(x.levels[0] > -30.0 && x.levels[1] > -30.0, "{:?}", x.levels);
}
