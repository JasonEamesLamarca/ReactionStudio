//! Media sources and safe inspection of untrusted media.
pub mod audio;
pub mod barcode;
pub mod cursor;
pub mod display;
pub mod encode;
pub mod probe;
pub mod slot;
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

/// The container start time in seconds (0 when unknown). Media positions everywhere in
/// ReactionStudio are relative to it, so MPEG-TS sources (start time ~1.4 s or more) begin at 0.
pub fn start_offset(ictx: &ff::format::context::Input) -> f64 {
    // SAFETY: reads a plain field of the open AVFormatContext.
    let st = unsafe { (*ictx.as_ptr()).start_time };
    if st == ff::ffi::AV_NOPTS_VALUE || st <= 0 {
        0.0
    } else {
        st as f64 / f64::from(ff::ffi::AV_TIME_BASE)
    }
}

pub(crate) fn fferr(e: ff::Error) -> rs_core::Error {
    rs_core::Error::Media(e.to_string())
}
