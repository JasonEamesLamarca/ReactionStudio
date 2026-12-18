//! The simulated cameras used for live test recordings (CLI `test-barcode`, the app's barcode
//! camera, the soak test).
use rs_core::time::Ns;
use rs_session::capture::VideoCapture;
use rs_session::clock::{Clock, MonotonicClock};
use rs_session::sim::LiveSimCamera;
use std::sync::Arc;
use std::time::Duration;

/// Windows lab: a barcode camera created before `LiveSession::start` handed out a burst of
/// frames timed before the session (the recorder now opens its writer first, ~0.3 s), and the
/// burst could overflow the camera queue (1 dropped, 125 frames in 4 s). Like a real camera, the
/// live test camera starts when it is first read.
#[test]
fn live_sim_camera_starts_when_first_read() {
    let clock: Arc<dyn Clock> = Arc::new(MonotonicClock::new());
    let mut cam = LiveSimCamera::new(640, 360, (30, 1), Ns(i64::MAX), clock.clone());
    std::thread::sleep(Duration::from_millis(300));
    let before = clock.now();
    let a = cam.next_frame().unwrap().unwrap();
    let b = cam.next_frame().unwrap().unwrap();
    let after = clock.now();
    assert!(a.t >= before, "first frame timed {:?} before the first read", before - a.t);
    assert!(b.t <= after, "frames are handed out no earlier than their time");
    let step = (b.t - a.t).0;
    assert!((33_000_000..=34_000_000).contains(&step), "frame step {step} ns");
}
