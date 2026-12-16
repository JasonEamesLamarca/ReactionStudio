//! Deterministic synthetic media for tests: every video frame carries its index as a barcode,
//! audio carries tone beeps at known times. Analysers read both back from any output file.
pub mod analyze;
pub use rs_media::barcode;
pub mod fixtures;
pub mod mic;

use ffmpeg_next as ff;

/// Initialise FFmpeg once (quiet logging).
pub fn init() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        ff::init().expect("ffmpeg init");
        ff::log::set_level(ff::log::Level::Error);
    });
}

pub(crate) fn fferr(e: ff::Error) -> rs_core::Error {
    rs_core::Error::Media(e.to_string())
}
