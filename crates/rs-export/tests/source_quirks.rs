//! Real-world source properties: a non-zero container start time (MPEG-TS) and channel layouts
//! that are not the default for their channel count.
use rs_core::CancelToken;
use rs_core::time::Ns;
use rs_export::layout::Layout;
use rs_export::{ExportSettings, export_combined};
use rs_media::MediaSource;
use rs_session::journal::read_journal;
use rs_session::record::{Script, record};
use rs_session::sim::{SimCamera, SimMic};
use rs_session::timeline::reconstruct;
use rs_testkit::analyze::{Rect, beep_onsets, frame_indices};
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, rotated_fixture, source_video};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture(dir: &Path) -> PathBuf {
    let p = dir.join("src.mp4");
    source_video(
        &p,
        &FixtureSpec {
            duration_s: 10.0,
            fps: (30, 1),
            width: 640,
            height: 360,
            audio: Some(AudioFixture {
                sample_rate: 48_000,
                channels: 2,
                tone_hz: 440.0,
                beep_every_s: 1.0,
                beep_len_ms: 100,
            }),
        },
    )
    .unwrap();
    p
}

fn ffmpeg(args: &[&str]) {
    let st = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .status()
        .unwrap();
    assert!(st.success(), "ffmpeg {args:?}");
}

fn probe_json(p: &Path) -> Value {
    let o = Command::new("ffprobe")
        .args(["-v", "error", "-of", "json", "-show_streams", "-show_format"])
        .arg(p)
        .output()
        .unwrap();
    serde_json::from_slice(&o.stdout).unwrap()
}

/// Record a 6 s session playing `src` from 0 and export `combined.mp4` with `layout`.
fn export(dir: &Path, src: &Path, layout: Layout) -> PathBuf {
    let script =
        Script::from_json(r#"{"end":6000000000,"events":[{"t":0,"ev":{"Play":{"src":0}}}]}"#).unwrap();
    let cam = SimCamera::new(320, 180, (30, 1), Ns::ZERO, script.end);
    let mic = SimMic::new(48_000, 1, 1000.0, Ns::ZERO, script.end).with_pattern(1.0, 0);
    let sd = record(
        &script,
        &MediaSource::File(src.to_path_buf()),
        &dir.join("session"),
        Box::new(cam),
        Box::new(mic),
    )
    .unwrap();
    let tl = reconstruct(
        &read_journal(&sd.journal()).unwrap(),
        sd.meta().unwrap().source_duration,
    )
    .unwrap();
    let out = dir.join("combined.mp4");
    let s = ExportSettings {
        preset: "veryfast".into(),
        layout,
        ..ExportSettings::default()
    };
    export_combined(
        &sd,
        &tl,
        &MediaSource::File(src.to_path_buf()),
        None,
        &s,
        &out,
        &CancelToken::new(),
    )
    .unwrap();
    out
}

/// MPEG-TS sources start at a non-zero timestamp (here ~1.4 s). Output time 0 must show source
/// frame 0 and play its audio, not freeze until the start time is reached.
#[test]
fn ts_source_start_time() {
    let tmp = tempfile::tempdir().unwrap();
    let mp4 = fixture(tmp.path());
    let ts = tmp.path().join("src.ts");
    ffmpeg(&[
        "-i",
        mp4.to_str().unwrap(),
        "-c",
        "copy",
        "-f",
        "mpegts",
        ts.to_str().unwrap(),
    ]);
    let start: f64 = probe_json(&ts)["format"]["start_time"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(start > 1.0, "fixture TS start_time {start}");

    let out = export(tmp.path(), &ts, Layout::OriginalOnly);
    let f = frame_indices(&out, Rect::full(640, 360)).unwrap();
    assert!(f.len() > 150, "{} frames decoded", f.len());
    let worst = f
        .iter()
        .map(|(t, i)| (*i as f64 - t * 30.0).abs())
        .fold(0.0f64, f64::max);
    // the TS video starts ~23 ms after its audio (the container start), so one frame of lag is the
    // file's own A/V timing; more would be an offset error
    assert!(
        worst <= 1.0 + 1e-9,
        "output frame shows the wrong source frame (worst error {worst} frames); first: {:?}",
        &f[..5]
    );
    // the original is audio stream 1 (ADR-0009: mix, original, commentary)
    let on = beep_onsets(&out, 1, 440.0).unwrap();
    assert!(on.len() >= 5, "original track beeps {on:?}");
    for (k, t) in on.iter().enumerate() {
        assert!(
            (t - k as f64).abs() < 0.04,
            "original track beep {k} at {t} s ({on:?})"
        );
    }
}

/// The original track keeps the source channel layout (quad is not the default 4-channel layout).
#[test]
fn channel_layout_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let mp4 = fixture(tmp.path());
    let quad = tmp.path().join("quad.mov");
    ffmpeg(&[
        "-i",
        mp4.to_str().unwrap(),
        "-c:v",
        "copy",
        "-af",
        "aformat=channel_layouts=quad",
        "-c:a",
        "pcm_s16le",
        quad.to_str().unwrap(),
    ]);
    let src_layout = probe_json(&quad)["streams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["codec_type"] == "audio")
        .unwrap()["channel_layout"]
        .clone();
    assert_eq!(src_layout, "quad");
    let out = export(tmp.path(), &quad, Layout::default());
    let v = probe_json(&out);
    let a: Vec<&Value> = v["streams"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["codec_type"] == "audio")
        .collect();
    assert_eq!(a.len(), 3);
    // order since ADR-0009: mix, original, commentary
    assert_eq!(a[1]["channel_layout"], "quad", "original (track 2)");
    assert_eq!(a[1]["channels"], 4);
    assert_eq!(a[0]["channels"], 2, "mix (track 1)");
    assert_eq!(a[2]["channels"], 2, "commentary (track 3)");
}

/// A phone clip with rotation metadata exports upright, at its display size (180x320), with the
/// source picture readable (Plan 1 deferred finding, Plan 2 Task 1).
#[test]
fn rotated_source_exports_upright() {
    let tmp = tempfile::tempdir().unwrap();
    let src = rotated_fixture(tmp.path()).unwrap();
    let out = export(tmp.path(), &src, Layout::OriginalOnly);
    let v = probe_json(&out);
    let vs = v["streams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["codec_type"] == "video")
        .unwrap();
    assert_eq!(
        (vs["width"].as_u64(), vs["height"].as_u64()),
        (Some(180), Some(320))
    );
    let idx = frame_indices(&out, Rect::full(180, 320)).unwrap();
    assert!(idx.len() >= 150, "readable upright frames: {}", idx.len());
    assert_eq!(idx[0].1, 0);
}
