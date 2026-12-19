//! The camera file stores millisecond times cut down from exact capture times (`CameraWriter`), so
//! a camera at an exact 30 fps lands 0–1 ms early, by a different amount on each frame. Export picks
//! the newest camera frame at or before each output time: without smoothing, a camera whose phase
//! sits within ~1 ms of the output grid shows some frames twice and skips their neighbours.
//! Fixtures are made with the ffmpeg CLI (test only).
use rs_media::MediaSource;
use rs_media::cursor::VideoCursor;
use std::path::{Path, PathBuf};
use std::process::Command;

fn ffmpeg(args: &[&str]) {
    let st = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .status()
        .unwrap();
    assert!(st.success(), "ffmpeg {args:?}");
}

/// `n` frames whose times are floor(j * 1000 / fps) ms, as the camera writer stores them.
fn camera_mkv(dir: &Path, name: &str, fps: u32, n: u32) -> PathBuf {
    let p = dir.join(name);
    let setpts = format!("settb=1/1000,setpts=floor(N*1000/{fps})");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        &format!("testsrc2=size=64x36:rate={fps}"),
        "-frames:v",
        &n.to_string(),
        "-vf",
        &setpts,
        "-fps_mode",
        "passthrough",
        // else the encoder runs at 1/fps and the times come out rounded, not cut down
        "-enc_time_base:v",
        "1/1000",
        "-c:v",
        "libx264",
        "-bf",
        "0",
        "-preset",
        "ultrafast",
        p.to_str().unwrap(),
    ]);
    p
}

fn times(cur: &mut VideoCursor, ts: impl Iterator<Item = f64>) -> Vec<f64> {
    ts.map(|t| {
        cur.frame_at(t).unwrap().expect("a frame");
        cur.current_time().unwrap()
    })
    .collect()
}

#[test]
fn ms_truncated_camera_times_pick_each_frame_once() {
    let tmp = tempfile::tempdir().unwrap();
    let cam = camera_mkv(tmp.path(), "camera.mkv", 30, 90);
    let mut bad = Vec::new();
    for step in -20..=20 {
        let o = step as f64 * 1e-4; // phase of the output grid against the camera: -2.0 .. +2.0 ms
        let mut cur = VideoCursor::open(&MediaSource::File(cam.clone())).unwrap();
        cur.set_cadence(Some((30, 1)));
        let got = times(&mut cur, (2..80).map(|k| k as f64 / 30.0 + o));
        let ok = got.windows(2).all(|w| {
            let d = w[1] - w[0];
            d > 0.020 && d < 0.045 // exactly one camera frame further on
        });
        if !ok {
            bad.push(format!("{:+.1} ms", o * 1e3));
        }
    }
    assert!(
        bad.is_empty(),
        "a frame shown twice or skipped at phase offsets {bad:?}"
    );
}

/// A camera slower than its nominal rate (winarm-laptop: ~21 fps at 30 nominal) keeps its own times.
#[test]
fn camera_off_its_nominal_rate_keeps_raw_times() {
    let tmp = tempfile::tempdir().unwrap();
    let cam = camera_mkv(tmp.path(), "slow.mkv", 21, 40);
    let mut cur = VideoCursor::open(&MediaSource::File(cam)).unwrap();
    cur.set_cadence(Some((30, 1)));
    let got = times(
        &mut cur,
        (0..40).map(|j| (j * 1000 / 21) as f64 / 1000.0 + 0.0002),
    );
    for (j, t) in got.iter().enumerate() {
        let raw = (j as u64 * 1000 / 21) as f64 / 1000.0;
        assert!((t - raw).abs() < 1e-6, "frame {j}: {t} != raw {raw}");
    }
}
