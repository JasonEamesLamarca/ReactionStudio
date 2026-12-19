//! Media sources and safe inspection of untrusted media.
pub mod audio;
pub mod barcode;
pub mod cursor;
pub mod display;
pub mod encode;
pub mod hwenc;
pub mod probe;
pub mod slot;
pub mod source;

pub use probe::{MediaInfo, StreamInfo, StreamKind, probe};
pub use source::MediaSource;

use ffmpeg_next as ff;

/// The FFmpeg log level named by `v` (the value of `RS_FFMPEG_LOG`): error, warning, info,
/// verbose or debug, any case. None for anything else.
pub fn log_level_from(v: Option<&str>) -> Option<ff::log::Level> {
    use ff::log::Level;
    match v?.trim().to_ascii_lowercase().as_str() {
        "error" => Some(Level::Error),
        "warning" => Some(Level::Warning),
        "info" => Some(Level::Info),
        "verbose" => Some(Level::Verbose),
        "debug" => Some(Level::Debug),
        _ => None,
    }
}

/// `RS_FFMPEG_LOG`, for diagnosis: FFmpeg's own messages at that level on stderr, also while the
/// hardware encoders are probed. Unset: errors only, and a silent probe.
pub fn diagnostic_log_level() -> Option<ff::log::Level> {
    log_level_from(std::env::var("RS_FFMPEG_LOG").ok().as_deref())
}

/// Initialise FFmpeg once with quiet logging (or the `RS_FFMPEG_LOG` level).
pub fn init() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        ff::init().expect("ffmpeg init");
        ff::log::set_level(diagnostic_log_level().unwrap_or(ff::log::Level::Error));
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

/// The outcome of `receive_packet`/`receive_frame`: `Ok(false)` when something was received,
/// `Ok(true)` when the codec has nothing more for now ("try again") or at all (end of
/// stream), and the error otherwise. Some hardware encoders (NVENC) report failures here.
pub(crate) fn received(r: std::result::Result<(), ff::Error>) -> rs_core::Result<bool> {
    match r {
        Ok(()) => Ok(false),
        Err(ff::Error::Eof) => Ok(true),
        Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => Ok(true),
        Err(e) => Err(fferr(e)),
    }
}

/// True when a library's runtime version (`AV_VERSION_INT` packing) has the expected major.
pub fn abi_matches(header_major: u32, runtime_version: u32) -> bool {
    runtime_version >> 16 == header_major
}

/// Check that the FFmpeg libraries loaded at runtime have the major versions of the headers the
/// bindings were generated from. A mismatch (e.g. a distro FFmpeg found first by the linker)
/// corrupts struct layouts, so the CLI and app refuse to start. `Unsupported` when the build could
/// not read the header versions.
pub fn check_ffmpeg_abi() -> rs_core::Result<()> {
    let Some(h) = option_env!("RS_FFMPEG_HEADER_MAJORS") else {
        return Err(rs_core::Error::Unsupported(
            "FFmpeg header versions were not recorded at build time".into(),
        ));
    };
    // SAFETY: plain version getters with no arguments.
    let runtime = unsafe {
        [
            ("libavformat", ff::ffi::avformat_version()),
            ("libavcodec", ff::ffi::avcodec_version()),
            ("libavutil", ff::ffi::avutil_version()),
            ("libavfilter", ff::ffi::avfilter_version()),
            ("libswscale", ff::ffi::swscale_version()),
            ("libswresample", ff::ffi::swresample_version()),
        ]
    };
    for ((name, v), want) in runtime.iter().zip(h.split(',')) {
        let want: u32 = want.parse().unwrap_or(0);
        if !abi_matches(want, *v) {
            return Err(rs_core::Error::Media(format!(
                "{name} {} loaded at runtime, but the program was built for major {want}: another \
                 FFmpeg is on the library path",
                v >> 16
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod receive_tests {
    use super::*;

    /// Review I-2: only "try again" and "end of stream" end a receive loop; any other error
    /// (an NVENC failure reported at receive time) must reach the caller so the export
    /// falls back to libx264 instead of writing a short file.
    #[test]
    fn receive_ends_only_on_again_or_eof() {
        assert!(!received(Ok(())).unwrap());
        assert!(
            received(Err(ff::Error::Other {
                errno: ff::util::error::EAGAIN
            }))
            .unwrap()
        );
        assert!(received(Err(ff::Error::Eof)).unwrap());
        assert!(received(Err(ff::Error::External)).is_err());
        assert!(
            received(Err(ff::Error::Other {
                errno: ff::util::error::EIO
            }))
            .is_err()
        );
    }
}
