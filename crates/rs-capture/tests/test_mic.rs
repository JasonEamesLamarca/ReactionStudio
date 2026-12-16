//! The software test microphone (`TEST_MIC`): a paced 1 kHz tone through `MicCapture`, so
//! capture can be tested on machines without a sound device (the Windows lab VM; Plan 3, Task 1).
use rs_capture::{MicCapture, MicSpec, TEST_MIC};
use rs_session::capture::{AudioCapture, AudioFormat};
use rs_session::clock::{Clock, MonotonicClock};
use rs_testkit::analyze::tone_amplitude;
use std::sync::Arc;
use std::time::Instant;

#[test]
fn test_mic_delivers_paced_tone() {
    let clock: Arc<dyn Clock> = Arc::new(MonotonicClock::new());
    let spec = MicSpec {
        device: Some(TEST_MIC.into()),
        want: AudioFormat {
            rate: 48000,
            channels: 1,
        },
        gain_db: 0.0,
    };
    let mut cap = MicCapture::open(&spec, clock.clone()).expect("open the test microphone");
    let start = Instant::now();
    let mut samples: Vec<f32> = Vec::new();
    while samples.len() < 2 * 48000 {
        let c = cap.next_chunk().expect("chunk").expect("not ended");
        assert!(c.t <= clock.now(), "a chunk is stamped before it is received");
        let n = c.frame.samples();
        samples.extend(
            c.frame.data(0)[..n * 2]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b) as f32 / 32768.0),
        );
    }
    let wall = start.elapsed().as_secs_f64();
    // paced to real time: 2 s of audio takes about 2 s
    assert!((1.8..2.6).contains(&wall), "2 s of audio arrived in {wall:.2} s");
    let a = tone_amplitude(&samples[4800..], 48000, 1000.0);
    assert!(a > 0.2, "1 kHz amplitude {a}");
    assert!(
        tone_amplitude(&samples[4800..], 48000, 1500.0) < 0.02,
        "not a pure tone"
    );
}

#[test]
fn test_mic_is_listed_only_on_request() {
    assert!(
        rs_capture::list_mics()
            .map(|m| m.iter().all(|m| m.id != TEST_MIC))
            .unwrap_or(true)
    );
}
