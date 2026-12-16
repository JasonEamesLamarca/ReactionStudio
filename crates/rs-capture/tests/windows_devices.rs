//! Windows capture backends (Plan 3, Task 2): dshow camera, WASAPI microphone. The lab VM has no
//! camera and may have no audio endpoint, so these pin the "nothing there" behaviour.
#![cfg(windows)]
use rs_capture::{CameraCapture, camera_spec, list_cameras, list_mics};
use rs_session::clock::{Clock, MonotonicClock};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
fn missing_dshow_camera_fails_fast_with_its_name() {
    let t0 = Instant::now();
    let clock: Arc<dyn Clock> = Arc::new(MonotonicClock::new());
    let r = camera_spec(Some("dshow:No Such Camera")).and_then(|s| CameraCapture::open(&s, clock));
    let e = r.err().expect("a camera that does not exist cannot open");
    assert!(t0.elapsed() < Duration::from_secs(10), "took {:?}", t0.elapsed());
    assert!(e.to_string().contains("No Such Camera"), "{e}");
}

#[test]
fn listing_without_devices_is_empty_not_an_error() {
    let cams = list_cameras().expect("listing never fails for lack of cameras");
    assert!(cams.iter().all(|c| c.id.starts_with("dshow:")), "{cams:?}");
}

#[test]
fn mic_listing_does_not_fail_without_endpoints() {
    list_mics().expect("listing never fails for lack of microphones");
}

#[test]
fn dshow_spec_keeps_the_device_name() {
    let s = camera_spec(Some("dshow:Integrated Camera (Front)")).expect("dshow ids are accepted");
    assert_eq!(
        s.backend,
        rs_capture::CameraBackend::Dshow {
            name: "Integrated Camera (Front)".into()
        }
    );
}
