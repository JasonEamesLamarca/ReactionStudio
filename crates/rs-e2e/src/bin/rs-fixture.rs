//! `rs-fixture <out.mp4> [seconds]`: a 640x360 30 fps source whose frames carry their index as a
//! barcode, with a 440 Hz stereo tone beeping every second (default 20 s).
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, source_video};
use std::path::PathBuf;

fn main() {
    let mut a = std::env::args().skip(1);
    let (Some(out), secs) = (a.next(), a.next()) else {
        eprintln!("usage: rs-fixture <out.mp4> [seconds]");
        std::process::exit(2);
    };
    let secs: f64 = secs.map(|s| s.parse().expect("seconds")).unwrap_or(20.0);
    let spec = FixtureSpec {
        duration_s: secs,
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
    };
    if let Err(e) = source_video(&PathBuf::from(&out), &spec) {
        eprintln!("rs-fixture: {e}");
        std::process::exit(1);
    }
}
