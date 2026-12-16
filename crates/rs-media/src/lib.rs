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
