use rs_core::time::Ns;
use rs_core::{CancelToken, Error};
use rs_export::layout::pip_rect;
use rs_export::{
    EncoderChoice, ExportSettings, export_combined, export_combined_with_progress, export_reaction,
};
use rs_media::{MediaSource, StreamKind, probe};
use rs_session::journal::read_journal;
use rs_session::record::{Script, SessionDir, record, sha256_file};
use rs_session::sim::{SimCamera, SimMic};
use rs_session::timeline::{CompositeTimeline, reconstruct, session_to_output};
use rs_testkit::analyze::{Rect, beep_onsets, decode_mono, frame_indices};
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, source_video};
use std::path::{Path, PathBuf};
use std::process::Command;

struct Case {
    src_size: (u32, u32),
    src_fps: (u32, u32),
    src_audio: Option<(u32, u16)>,
    src_secs: f64,
    cam: (u32, u32),
    script: Script,
}

fn script_json(s: &str) -> Script {
    Script::from_json(s).unwrap()
}

fn fixture_script() -> Script {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/scripts/pause-seek-rate.json");
    script_json(&std::fs::read_to_string(p).unwrap())
}

/// 6 s: play, pause 3..4 s, play.
fn short_script() -> Script {
    script_json(
        r#"{"end":6000000000,"events":[{"t":0,"ev":{"Play":{"src":0}}},
        {"t":3000000000,"ev":{"Pause":{"src":3000000000}}},{"t":4000000000,"ev":{"Play":{"src":3000000000}}}]}"#,
    )
}

fn case(script: Script) -> Case {
    Case {
        src_size: (960, 540),
        src_fps: (30, 1),
        src_audio: Some((48_000, 2)),
        src_secs: 30.0,
        cam: (640, 360),
        script,
    }
}

struct Built {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
    src: PathBuf,
    sd: SessionDir,
    tl: CompositeTimeline,
    end: Ns,
}

fn build(c: &Case) -> Built {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    let src = dir.join("source clip.mp4");
    source_video(
        &src,
        &FixtureSpec {
            duration_s: c.src_secs,
            fps: c.src_fps,
            width: c.src_size.0,
            height: c.src_size.1,
            audio: c.src_audio.map(|(sample_rate, channels)| AudioFixture {
                sample_rate,
                channels,
                tone_hz: 440.0,
                beep_every_s: 1.0,
                beep_len_ms: 1000,
            }),
        },
    )
    .unwrap();
    let cam = SimCamera::new(c.cam.0, c.cam.1, (30, 1), Ns::ZERO, c.script.end);
    let mic = SimMic::new(48_000, 1, 1000.0, Ns::ZERO, c.script.end);
    let sd = record(
        &c.script,
        &MediaSource::File(src.clone()),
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
    Built {
        _tmp: tmp,
        dir,
        src,
        sd,
        tl,
        end: c.script.end,
    }
}

fn settings() -> ExportSettings {
    ExportSettings {
        preset: "veryfast".into(),
        ..ExportSettings::default()
    }
}

fn combined(b: &Built) -> PathBuf {
    let out = b.dir.join("combined.mp4");
    export_combined(
        &b.sd,
        &b.tl,
        &MediaSource::File(b.src.clone()),
        None,
        &settings(),
        &out,
        &CancelToken::new(),
    )
    .unwrap();
    out
}

fn ffprobe_streams(p: &Path) -> Vec<serde_json::Value> {
    let o = Command::new("ffprobe")
        .args(["-v", "error", "-show_streams", "-of", "json"])
        .arg(p)
        .output()
        .expect("ffprobe on PATH");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    v["streams"].as_array().unwrap().clone()
}

/// Track title: Matroska `title`; MP4 stores it as the udta `name` atom.
fn title(s: &serde_json::Value) -> &str {
    s["tags"]["title"]
        .as_str()
        .or(s["tags"]["name"].as_str())
        .unwrap_or("")
}

fn audio_streams(p: &Path) -> Vec<serde_json::Value> {
    ffprobe_streams(p)
        .into_iter()
        .filter(|s| s["codec_type"] == "audio")
        .collect()
}

/// Checks camera (PiP) and source barcodes at every commentary beep; returns the worst A/V offset (s).
fn check_sync(b: &Built, out: &Path, fps: f64) -> f64 {
    let info = probe(&MediaSource::File(out.to_path_buf())).unwrap();
    let v = info.streams.iter().find(|s| s.kind == StreamKind::Video).unwrap();
    let (w, h) = (v.width.unwrap(), v.height.unwrap());
    let meta = b.sd.meta().unwrap();
    let (px, py, pw, ph) = pip_rect(w, h, meta.camera.0, meta.camera.1, &settings().layout).unwrap();
    let cam = frame_indices(
        out,
        Rect {
            x: px,
            y: py,
            w: pw,
            h: ph,
        },
    )
    .unwrap();
    // the source barcode fills the top quarter of the frame; the PiP sits in the bottom corner
    assert!(py >= h / 4);
    let src = frame_indices(out, Rect::full(w, h)).unwrap();
    // the commentary is audio stream 2 (ADR-0009: mix, original, commentary)
    let beeps = beep_onsets(out, 2, 1000.0).unwrap();
    let session_secs: Vec<i64> = (0..)
        .take_while(|k| k * 1000 < b.end.as_millis())
        .filter(|k| session_to_output(&b.tl, Ns::from_millis(k * 1000 + 50)).is_some()) // beep middle recorded
        .collect();
    assert_eq!(beeps.len(), session_secs.len(), "beeps {beeps:?}");
    let shown =
        |frames: &[(f64, u32)], t: f64| frames.iter().rev().find(|(ft, _)| *ft <= t + 0.0005).copied();
    let mut worst: f64 = 0.0;
    for (onset, k) in beeps.iter().zip(&session_secs) {
        let want_out = session_to_output(&b.tl, Ns::from_millis(k * 1000))
            .unwrap()
            .as_secs_f64();
        worst = worst.max((onset - want_out).abs());
        // camera frame on screen at the beep = the session frame of the beep (±1)
        let (_, c) = shown(&cam, *onset).expect("camera barcode");
        let want_c = (*k as f64 * 30.0).round() as i64;
        assert!(
            (c as i64 - want_c).abs() <= 1,
            "beep {k}s at {onset:.3}: camera frame {c}, want {want_c}"
        );
        worst = worst.max(((c as i64 - want_c).abs() as f64 - 0.5).max(0.0) / 30.0);
        // the source frame on screen follows the timeline at that frame's own output time (±1)
        let (ft, s) = shown(&src, *onset).expect("source barcode");
        let pos = b.tl.source_position(Ns::from_secs_f64(ft)).unwrap().as_secs_f64();
        let want_s = (pos * fps + 1e-6).floor() as i64;
        assert!(
            (s as i64 - want_s).abs() <= 1,
            "beep {k}s at {onset:.3}: source frame {s}, want {want_s}"
        );
    }
    worst
}

#[test]
fn combined_has_three_tracks() {
    let b = build(&case(short_script()));
    let out = combined(&b);
    let a = audio_streams(&out);
    assert_eq!(a.len(), 3);
    let titles: Vec<&str> = a.iter().map(title).collect();
    // owner, 2026-12-17 (ADR-0009): the mix first and default, then the original, then the voice
    assert_eq!(titles, ["Commentary + Original", "Original Audio", "Commentary"]);
    let defaults: Vec<i64> = a
        .iter()
        .map(|s| s["disposition"]["default"].as_i64().unwrap())
        .collect();
    assert_eq!(defaults, [1, 0, 0]);
    for s in &a {
        assert_eq!(s["tags"]["language"].as_str(), Some("und"));
        assert_eq!(s["sample_rate"].as_str(), Some("48000"));
    }
    assert_eq!(
        ffprobe_streams(&out)
            .iter()
            .filter(|s| s["codec_type"] == "video")
            .count(),
        1
    );
}

#[test]
fn sync_under_40ms() {
    let b = build(&case(fixture_script()));
    let out = combined(&b);
    let worst = check_sync(&b, &out, 30.0);
    eprintln!("measured worst A/V offset: {:.1} ms", worst * 1000.0);
    assert!(worst < 0.040, "worst A/V offset {worst:.3} s");
}

#[test]
fn no_upscale() {
    let mut c = case(short_script());
    c.src_size = (854, 480);
    c.cam = (1280, 720);
    let b = build(&c);
    let out = combined(&b);
    let v = |p: &Path| {
        let i = probe(&MediaSource::File(p.to_path_buf())).unwrap();
        let s = i
            .streams
            .into_iter()
            .find(|s| s.kind == StreamKind::Video)
            .unwrap();
        (s.width.unwrap(), s.height.unwrap())
    };
    assert_eq!(v(&out), (854, 480));
    let r = b.dir.join("reaction.mp4");
    let rep = export_reaction(&b.sd, &b.tl, None, &settings(), &r, &CancelToken::new()).unwrap();
    assert_eq!(v(&r), (1280, 720));
    assert_eq!(rep.downscaled_from, None);
}

#[test]
fn source_untouched() {
    let c = case(short_script());
    let b = build(&c);
    let before = sha256_file(&b.src).unwrap();
    let meta_before = std::fs::metadata(&b.src).unwrap().modified().unwrap();
    combined(&b);
    assert_eq!(sha256_file(&b.src).unwrap(), before);
    assert_eq!(
        std::fs::metadata(&b.src).unwrap().modified().unwrap(),
        meta_before
    );
}

#[test]
fn cancel_leaves_no_output() {
    let b = build(&case(short_script()));
    let out = b.dir.join("combined.mp4");
    let cancel = CancelToken::new();
    let mut seen = 0.0f64;
    let r = export_combined_with_progress(
        &b.sd,
        &b.tl,
        &MediaSource::File(b.src.clone()),
        None,
        &settings(),
        &out,
        &cancel,
        &mut |p| {
            seen = seen.max(p);
            if p >= 0.5 {
                cancel.cancel();
            }
        },
    );
    assert!(matches!(r, Err(Error::Cancelled)), "{r:?}");
    assert!((0.5..1.0).contains(&seen), "progress {seen}");
    assert!(!out.exists());
    let left: Vec<_> = std::fs::read_dir(&b.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".tmp-"))
        .collect();
    assert!(left.is_empty(), "temp files left: {left:?}");
}

#[test]
fn no_audio_source() {
    let mut c = case(short_script());
    c.src_audio = None;
    let b = build(&c);
    let out = combined(&b);
    assert_eq!(audio_streams(&out).len(), 3);
    // the original is audio stream 1 (ADR-0009: mix, original, commentary)
    let (_, _, x) = decode_mono(&out, 1).unwrap();
    assert!(x.len() > 48_000 * 5, "original track length {}", x.len());
    let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak < 1e-4, "original track peak {peak}");
}

#[test]
fn mixed_rates_in_sync() {
    let mut c = case(script_json(
        r#"{"end":12000000000,"events":[{"t":0,"ev":{"Play":{"src":0}}},
        {"t":5000000000,"ev":{"Seek":{"from":5000000000,"to":2000000000}}}]}"#,
    ));
    c.src_fps = (30000, 1001);
    c.src_audio = Some((44_100, 2));
    let b = build(&c);
    let out = combined(&b);
    let worst = check_sync(&b, &out, 30000.0 / 1001.0);
    eprintln!("measured worst A/V offset: {:.1} ms", worst * 1000.0);
    assert!(worst < 0.040, "worst A/V offset {worst:.3} s");
    for s in audio_streams(&out) {
        assert_eq!(s["sample_rate"].as_str(), Some("48000"));
    }
}

#[test]
fn tiny_and_never_played() {
    for js in [
        r#"{"end":800000000,"events":[{"t":0,"ev":{"Play":{"src":0}}}]}"#,
        r#"{"end":2000000000,"events":[]}"#,
    ] {
        let b = build(&case(script_json(js)));
        let out = combined(&b);
        let info = probe(&MediaSource::File(out.clone())).unwrap();
        assert_eq!(
            info.streams
                .iter()
                .filter(|s| s.kind == StreamKind::Video)
                .count(),
            1
        );
        assert_eq!(
            info.streams
                .iter()
                .filter(|s| s.kind == StreamKind::Audio)
                .count(),
            3
        );
        let d = info.duration.unwrap().as_secs_f64();
        assert!(
            (d - b.tl.duration.as_secs_f64()).abs() < 0.1,
            "{js}: duration {d}"
        );
        let f = frame_indices(&out, Rect::full(960, 540)).unwrap();
        assert!(!f.is_empty());
    }
}

#[test]
fn reaction_has_one_commentary_track() {
    let b = build(&case(short_script()));
    let r = b.dir.join("reaction.mp4");
    export_reaction(&b.sd, &b.tl, None, &settings(), &r, &CancelToken::new()).unwrap();
    let a = audio_streams(&r);
    assert_eq!(a.len(), 1);
    assert_eq!(title(&a[0]), "Commentary");
    assert_eq!(a[0]["channels"].as_i64(), Some(2));
    let v: Vec<_> = ffprobe_streams(&r)
        .into_iter()
        .filter(|s| s["codec_type"] == "video")
        .collect();
    assert_eq!(v.len(), 1);
    assert_eq!(
        (v[0]["width"].as_i64(), v[0]["height"].as_i64()),
        (Some(640), Some(360))
    );
    // camera barcodes follow output time (session pause excluded): frame at 5 s shows session frame 150
    let f = frame_indices(&r, Rect::full(640, 360)).unwrap();
    let at5 = f.iter().rev().find(|(t, _)| *t <= 5.0005).unwrap().1;
    assert!((at5 as i64 - 150).abs() <= 1, "{at5}");
}

/// The encoder `Auto` must pick here: the first usable hardware encoder, else libx264.
fn auto_choice() -> &'static str {
    rs_media::init();
    rs_media::hwenc::probe().iter().find(|e| e.usable).unwrap().name
}

fn duration_s(p: &Path) -> f64 {
    let o = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(p)
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).trim().parse().unwrap()
}

#[test]
fn auto_without_hardware_uses_libx264() {
    let b = build(&case(short_script()));
    let r = b.dir.join("reaction.mp4");
    let s = ExportSettings {
        encoder: EncoderChoice::Auto,
        ..settings()
    };
    let rep = export_reaction(&b.sd, &b.tl, None, &s, &r, &CancelToken::new()).unwrap();
    assert_eq!(rep.encoder, auto_choice());
    let v: Vec<_> = ffprobe_streams(&r)
        .into_iter()
        .filter(|s| s["codec_type"] == "video")
        .collect();
    assert_eq!(v[0]["codec_name"], "h264");
}

#[test]
fn named_unusable_encoder_falls_back_with_warning() {
    rs_media::init();
    let Some(bad) = rs_media::hwenc::probe().iter().find(|e| !e.usable) else {
        eprintln!("every encoder is usable here: nothing to fall back from");
        return;
    };
    let b = build(&case(short_script()));
    let r = b.dir.join("reaction.mp4");
    let s = ExportSettings {
        encoder: EncoderChoice::Named(bad.name.into()),
        ..settings()
    };
    let rep = export_reaction(&b.sd, &b.tl, None, &s, &r, &CancelToken::new()).unwrap();
    assert_eq!(rep.encoder, "libx264");
    assert!(
        rep.warnings.iter().any(|w| w.contains(bad.name)),
        "{:?}",
        rep.warnings
    );
}

/// A hardware encoder that fails mid-export (simulated: `libx264-faulty` fails after 30 frames,
/// feature `fault-inject`) still yields a complete libx264 file and one warning.
#[test]
fn hw_failure_mid_export_falls_back() {
    let b = build(&case(short_script()));
    let r = b.dir.join("combined.mp4");
    let s = ExportSettings {
        encoder: EncoderChoice::Named("libx264-faulty".into()),
        ..settings()
    };
    let rep = export_combined(
        &b.sd,
        &b.tl,
        &MediaSource::File(b.src.clone()),
        None,
        &s,
        &r,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(rep.encoder, "libx264");
    let w: Vec<_> = rep
        .warnings
        .iter()
        .filter(|w| w.contains("libx264-faulty"))
        .collect();
    assert_eq!(w.len(), 1, "{:?}", rep.warnings);
    let d = duration_s(&r);
    let want = b.tl.duration.as_secs_f64();
    assert!((d - want).abs() < 0.15, "duration {d} vs timeline {want}");
    assert!(!staged_any(&b.dir), "temp files left behind");
}

fn staged_any(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().contains(".tmp-"))
}

// ---- Plan 4 Task 2: styled PiP, split and side by side -------------------------------------
// The source fixture is flat grey (luma 100) and the simulated camera flat grey (luma 60) below
// their barcodes (top quarter of each picture), so the lower parts of both identify them.

use rs_export::layout::{Border, Corner, Crop, Layout, PipPos, PipShape};

/// One decoded pixel at `t` seconds: `fmt` "gray" (1 byte) or "rgb24" (3 bytes).
fn pixel(p: &Path, t: f64, x: u32, y: u32, fmt: &str) -> Vec<u8> {
    let o = Command::new("ffmpeg")
        .args(["-v", "error", "-ss", &format!("{t:.3}"), "-i"])
        .arg(p)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", fmt, "-"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let info = probe(&MediaSource::File(p.to_path_buf())).unwrap();
    let v = info.streams.iter().find(|s| s.kind == StreamKind::Video).unwrap();
    let w = v.width.unwrap();
    let bpp = if fmt == "gray" { 1 } else { 3 };
    let i = ((y * w + x) * bpp) as usize;
    o.stdout[i..i + bpp as usize].to_vec()
}

fn luma(p: &Path, t: f64, x: u32, y: u32) -> i32 {
    pixel(p, t, x, y, "gray")[0] as i32
}

/// (source luma, camera luma) measured in the fixtures themselves, below their barcodes.
fn refs(b: &Built) -> (i32, i32) {
    (luma(&b.src, 1.0, 20, 500), luma(&b.sd.camera(), 1.0, 20, 340))
}

fn export_with(b: &Built, layout: Layout) -> PathBuf {
    let out = b.dir.join("styled.mp4");
    let s = ExportSettings { layout, ..settings() };
    export_combined(
        &b.sd,
        &b.tl,
        &MediaSource::File(b.src.clone()),
        None,
        &s,
        &out,
        &CancelToken::new(),
    )
    .unwrap();
    out
}

fn styled(shape: PipShape, border: Option<Border>, shadow: bool) -> Layout {
    Layout::Pip {
        pos: PipPos::Corner(Corner::BottomRight),
        width_frac: 0.25,
        margin_px: 24,
        opacity: 1.0,
        shape,
        border,
        shadow,
        crop: Crop::default(),
    }
}

fn near(got: i32, want: i32, tol: i32, what: &str) {
    assert!((got - want).abs() <= tol, "{what}: got {got}, want {want} ±{tol}");
}

#[test]
fn circle_pip_shows_source_at_pip_corner() {
    let b = build(&case(short_script()));
    let (src, cam) = refs(&b);
    let l = styled(PipShape::Circle, None, false);
    let out = export_with(&b, l);
    let (x, y, pw, ph) = pip_rect(960, 540, 640, 360, &l).unwrap();
    near(
        luma(&out, 1.0, x + 3, y + ph - 4),
        src,
        12,
        "PiP corner shows the source",
    );
    near(
        luma(&out, 1.0, x + pw / 2, y + ph * 3 / 4),
        cam,
        12,
        "PiP centre shows the camera",
    );
}

#[test]
fn border_colour_drawn() {
    let b = build(&case(short_script()));
    let rgb = [200u8, 40, 40];
    let l = styled(PipShape::Rect, Some(Border { width_px: 10, rgb }), false);
    let out = export_with(&b, l);
    let (x, y, _, ph) = pip_rect(960, 540, 640, 360, &l).unwrap();
    // 2 px inside the border's outer edge, left side, below the barcodes
    let got = pixel(&out, 1.0, x - 10 + 2, y + ph * 3 / 4, "rgb24");
    for (c, (g, w)) in got.iter().zip(rgb).enumerate() {
        near(*g as i32, w as i32, 16, &format!("border channel {c}"));
    }
}

#[test]
fn shadow_darkens_source() {
    let b = build(&case(short_script()));
    let (src, _) = refs(&b);
    let l = styled(PipShape::Rect, None, true);
    let out = export_with(&b, l);
    let (x, y, pw, ph) = pip_rect(960, 540, 640, 360, &l).unwrap();
    let got = luma(&out, 1.0, x + pw + 3, y + ph + 3);
    assert!(got < src - 10, "shadow below-right: {got} vs source {src}");
    // the shadow is only below-right: above-left of the PiP is untouched source
    near(luma(&out, 1.0, x - 4, y + ph / 2), src, 6, "left of the PiP");
}

#[test]
fn split_layout_halves() {
    let b = build(&case(short_script()));
    let (src, cam) = refs(&b);
    let out = export_with(&b, Layout::Split);
    near(luma(&out, 1.0, 240, 400), src, 12, "left half is the source");
    near(luma(&out, 1.0, 720, 400), cam, 12, "right half is the camera");
    let info = probe(&MediaSource::File(out)).unwrap();
    let v = info.streams.iter().find(|s| s.kind == StreamKind::Video).unwrap();
    assert_eq!((v.width.unwrap(), v.height.unwrap()), (960, 540));
}

#[test]
fn side_by_side_letterboxed() {
    let b = build(&case(short_script()));
    let (src, cam) = refs(&b);
    let out = export_with(&b, Layout::SideBySide);
    // 960x540 output, two 16:9 pictures of 480x270 at y = 135
    assert!(luma(&out, 1.0, 240, 60) <= 24, "black bar above");
    assert!(luma(&out, 1.0, 720, 500) <= 24, "black bar below");
    near(luma(&out, 1.0, 240, 380), src, 12, "left picture is the source");
    near(luma(&out, 1.0, 720, 380), cam, 12, "right picture is the camera");
}

#[test]
fn extreme_pip_geometry_renders() {
    let b = build(&case(short_script()));
    let l = Layout::Pip {
        pos: PipPos::Corner(Corner::TopLeft),
        width_frac: 1.0,
        margin_px: 0,
        opacity: 0.5,
        shape: PipShape::Rounded { radius_frac: 0.5 },
        border: Some(Border {
            width_px: 20,
            rgb: [255, 255, 255],
        }),
        shadow: true,
        crop: Crop {
            zoom: 4.0,
            cx: 1.0,
            cy: 1.0,
        },
    };
    let out = export_with(&b, l);
    let info = probe(&MediaSource::File(out)).unwrap();
    let v = info.streams.iter().find(|s| s.kind == StreamKind::Video).unwrap();
    assert_eq!((v.width.unwrap(), v.height.unwrap()), (960, 540));
}

/// The commentary and the mix carry the commentary's language when it is known (from the
/// transcript); the original's language is unknown (`und`).
#[test]
fn combined_tracks_tagged_with_commentary_language() {
    let b = build(&case(short_script()));
    let out = b.dir.join("combined.mp4");
    let mut s = settings();
    s.subtitles.language = Some("spa".into());
    export_combined(
        &b.sd,
        &b.tl,
        &MediaSource::File(b.src.clone()),
        None,
        &s,
        &out,
        &CancelToken::new(),
    )
    .unwrap();
    let langs: Vec<String> = audio_streams(&out)
        .iter()
        .map(|s| s["tags"]["language"].as_str().unwrap_or("").to_string())
        .collect();
    assert_eq!(langs, ["spa", "und", "spa"]);
}
