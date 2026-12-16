//! `rs-test-mic`: start the virtual test microphone (`rs_test`, see `rs_testkit::mic`), print the
//! ALSA config path to use as `ALSA_CONFIG_PATH`, and keep it running until stdin closes.
use rs_testkit::mic::{RATE, TestMic, tone_s16};
use std::io::Read;

fn main() {
    let m = match TestMic::start() {
        Ok(m) => m,
        Err(e) => {
            eprintln!("rs-test-mic: {e}");
            std::process::exit(1);
        }
    };
    // a quiet 1 kHz tone so the recording has a level
    let mut tone = m.play(&tone_s16(1000.0, 0.2, RATE, 120.0)).ok();
    println!("{}", m.alsa_config().display());
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    if let Some(t) = tone.as_mut() {
        let _ = t.kill();
        let _ = t.wait();
    }
}
