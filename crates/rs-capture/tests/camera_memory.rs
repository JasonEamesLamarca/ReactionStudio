//! The camera reader must not keep the frames it has read: a two-hour recording reads 216 000 of
//! them. In its own test binary so other tests' allocations do not move this process's RSS.
#![cfg(target_os = "linux")]

use rs_capture::{CameraBackend, CameraCapture, CameraSpec};
use rs_session::capture::{VideoCapture, VideoFormat};
use rs_session::clock::MonotonicClock;
use std::sync::Arc;

fn rss_mib() -> f64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    let kb: f64 = s
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.trim().trim_end_matches("kB").trim().parse().ok())
        .expect("VmRSS");
    kb / 1024.0
}

#[test]
fn reading_frames_does_not_grow_memory() {
    rs_media::init();
    let spec = CameraSpec {
        backend: CameraBackend::TestPattern,
        want: VideoFormat {
            width: 1280,
            height: 720,
            fps: (30, 1),
        },
    };
    let mut cam = CameraCapture::open(&spec, Arc::new(MonotonicClock::new())).unwrap();
    let mut read = |n: usize| {
        for _ in 0..n {
            drop(cam.next_frame().expect("frame").expect("not ended"));
        }
    };
    read(30); // decoder, scaler and buffer pools warmed up
    let before = rss_mib();
    read(150);
    let grew = rss_mib() - before;
    // a 1280x720 YUV frame is 1.3 MiB: keeping each one would grow by about 200 MiB here
    assert!(grew < 32.0, "RSS grew {grew:.1} MiB over 150 frames");
}
