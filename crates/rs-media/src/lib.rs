//! Media sources and safe inspection of untrusted media.
pub mod audio;
pub mod barcode;
pub mod encode;
pub mod probe;
pub mod source;

pub use probe::{MediaInfo, StreamInfo, StreamKind, probe};
pub use source::MediaSource;

use ffmpeg_next as ff;

/// Initialise FFmpeg once with quiet logging.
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
