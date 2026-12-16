use ffmpeg_next as ff;
use rs_capture::{CameraBackend, CameraCapture, CameraSpec, list_cameras};
use rs_session::capture::{VideoCapture, VideoFormat};
use rs_session::clock::MonotonicClock;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn pattern(width: u32, height: u32) -> CameraSpec {
    CameraSpec {
        backend: CameraBackend::TestPattern,
        want: VideoFormat {
            width,
            height,
            fps: (30, 1),
        },
    }
}

/// Read frames for `secs` of real time; returns their session timestamps (ns).
fn run(cam: &mut CameraCapture, secs: f64) -> Vec<i64> {
    let start = Instant::now();
    let mut ts = Vec::new();
    while start.elapsed().as_secs_f64() < secs {
        let f = cam.next_frame().expect("frame").expect("not ended");
        assert_eq!(f.frame.format(), ff::format::Pixel::YUV420P);
        assert_eq!((f.frame.width(), f.frame.height()), (640, 360));
        ts.push(f.t.0);
    }
    ts
}

#[test]
fn test_pattern_delivers_frames() {
    rs_media::init();
    let clock = Arc::new(MonotonicClock::new());
    let mut cam = CameraCapture::open(&pattern(640, 360), clock).unwrap();
    let ts = run(&mut cam, 2.0);
    let n = ts.len();
    assert!((57..=63).contains(&n), "{n} frames in 2 s");
    assert!(
        ts.windows(2).all(|w| w[1] > w[0]),
        "timestamps not strictly increasing"
    );
    let avg_ms = (ts[n - 1] - ts[0]) as f64 / (n - 1) as f64 / 1e6;
    assert!((avg_ms - 33.333).abs() <= 2.0, "average spacing {avg_ms} ms");
}

#[test]
fn v4l2_missing_device_errors() {
    rs_media::init();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let spec = CameraSpec {
            backend: CameraBackend::V4l2 {
                device: "/dev/video99".into(),
            },
            want: VideoFormat {
                width: 640,
                height: 360,
                fps: (30, 1),
            },
        };
        let r = CameraCapture::open(&spec, Arc::new(MonotonicClock::new()));
        let _ = tx.send(r.err().map(|e| format!("{e:?}")).unwrap_or_default());
    });
    let e = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("open returned within 5 s without panicking");
    assert!(
        e.starts_with("Unsupported") || e.starts_with("Io"),
        "expected Unsupported or Io, got {e:?}"
    );
}

#[test]
fn lists_cameras_without_devices() {
    let cams = list_cameras().expect("listing never fails for lack of cameras");
    let nodes = std::fs::read_dir("/dev")
        .map(|d| {
            d.filter_map(|e| e.ok())
                .any(|e| e.file_name().to_string_lossy().starts_with("video"))
        })
        .unwrap_or(false);
    if !nodes {
        assert!(
            cams.is_empty(),
            "{:?}",
            cams.iter().map(|c| &c.id).collect::<Vec<_>>()
        );
    }
    for c in &cams {
        assert!(!c.id.is_empty() && !c.name.is_empty());
    }
}

#[test]
fn preview_never_blocks_capture() {
    rs_media::init();
    let clock = Arc::new(MonotonicClock::new());
    let mut cam = CameraCapture::open(&pattern(640, 360), clock).unwrap();
    let preview = cam.preview();
    // nobody takes from the preview slot while capturing
    let ts = run(&mut cam, 2.0);
    assert!((57..=63).contains(&ts.len()), "{} frames in 2 s", ts.len());
    assert_eq!(cam.dropped(), 0, "capture dropped frames");
    let p = preview.take_latest().expect("preview has the latest frame");
    assert_eq!((p.width, p.height), (640, 360));
    assert!(preview.dropped() > 50, "unread previews are replaced, not queued");
}

/// Review I4: a camera that stops delivering (without an error) fails the next read after the
/// stall timeout instead of blocking for ever.
#[test]
fn stalled_camera_errors_instead_of_hanging() {
    // one frame every 10 s: after the first frame, the camera is silent
    let mut spec = pattern(320, 180);
    spec.want.fps = (1, 10);
    let mut cam = CameraCapture::open(&spec, Arc::new(MonotonicClock::new())).unwrap();
    cam.set_stall_timeout(Duration::from_secs(2));
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let first = cam.next_frame().map(|f| f.is_some());
        let t = Instant::now();
        let second = cam.next_frame().map(|f| f.is_some());
        let _ = tx.send((first, second, t.elapsed()));
    });
    let (first, second, waited) = rx.recv_timeout(Duration::from_secs(8)).expect("next_frame hung");
    assert!(matches!(first, Ok(true)), "{first:?}");
    let e = second.expect_err("a stalled camera must fail the read");
    assert!(e.to_string().contains("delivered nothing"), "{e}");
    assert!(waited < Duration::from_secs(4), "{waited:?}");
}

/// Review I5: closing a camera waits (briefly) for its reader to release the device, so it can be
/// opened again at once.
#[test]
fn close_releases_the_device() {
    let cam = CameraCapture::open(&pattern(320, 180), Arc::new(MonotonicClock::new())).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let t = Instant::now();
    assert!(cam.close(), "reader still running after close");
    assert!(t.elapsed() < Duration::from_millis(1500), "{:?}", t.elapsed());
}
