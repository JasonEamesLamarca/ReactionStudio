//! `RS_FFMPEG_LOG` turns FFmpeg's own messages on for diagnosis (e.g. why an encoder does not
//! open on a test laptop); without it FFmpeg prints errors only and the encoder probe is silent.
use ffmpeg_next::log::Level;
use rs_media::log_level_from;

#[test]
fn log_level_names_map_to_ffmpeg_levels() {
    assert_eq!(log_level_from(None), None);
    assert_eq!(log_level_from(Some("")), None);
    assert_eq!(log_level_from(Some("verbose")), Some(Level::Verbose));
    assert_eq!(log_level_from(Some("DEBUG")), Some(Level::Debug));
    assert_eq!(log_level_from(Some(" warning ")), Some(Level::Warning));
    assert_eq!(log_level_from(Some("info")), Some(Level::Info));
    assert_eq!(log_level_from(Some("error")), Some(Level::Error));
    assert_eq!(log_level_from(Some("loud")), None);
}
