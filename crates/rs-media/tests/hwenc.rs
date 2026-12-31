//! Hardware encoder probing (ADR-0008). The lab has no GPU: set RS_LAB_NO_GPU=1 there to also
//! assert that every hardware encoder is reported unusable.
use rs_media::hwenc::{EncoderKind, probe};

#[test]
fn probe_lists_platform_candidates_and_software_is_usable() {
    rs_media::init();
    let p = probe();
    let names: Vec<&str> = p.iter().map(|e| e.name).collect();
    let want: &[&str] = if cfg!(windows) {
        &["h264_nvenc", "h264_amf", "h264_mf", "libx264"]
    } else {
        &["h264_nvenc", "h264_vaapi", "libx264"]
    };
    assert_eq!(names, want);
    let sw = p.last().unwrap();
    assert_eq!(sw.kind, EncoderKind::Software);
    assert!(sw.usable, "libx264 not usable: {}", sw.detail);
    for e in p.iter().filter(|e| !e.usable) {
        assert!(!e.detail.is_empty(), "{} unusable without a reason", e.name);
    }
    if std::env::var_os("RS_LAB_NO_GPU").is_some() {
        for e in &p[..p.len() - 1] {
            assert!(!e.usable, "{} usable in a lab without a GPU?", e.name);
        }
    }
}

#[test]
fn probe_is_cached() {
    rs_media::init();
    assert!(std::ptr::eq(probe(), probe()));
}

/// winarm-laptop (Snapdragon, 2026-12-19, RS_FFMPEG_LOG=verbose): the QCOM hardware MFT offers NV12 and
/// P010 input only, so h264_mf fed yuv420p failed with "format negotiation failed (1/0)" although
/// FFmpeg's h264_mf lists both nv12 and yuv420p. Media Foundation gets NV12 whenever it is offered.
#[test]
fn media_foundation_gets_nv12_and_others_keep_yuv420p() {
    use ffmpeg_next::format::Pixel::{NV12, RGB24, YUV420P};
    use rs_media::hwenc::input_pixel;
    assert_eq!(
        input_pixel(EncoderKind::MediaFoundation, &[NV12, YUV420P]).unwrap(),
        NV12
    );
    assert_eq!(
        input_pixel(EncoderKind::MediaFoundation, &[YUV420P, NV12]).unwrap(),
        NV12
    );
    assert_eq!(
        input_pixel(EncoderKind::MediaFoundation, &[YUV420P]).unwrap(),
        YUV420P
    );
    assert_eq!(
        input_pixel(EncoderKind::Nvenc, &[YUV420P, NV12]).unwrap(),
        YUV420P
    );
    assert_eq!(input_pixel(EncoderKind::Amf, &[NV12]).unwrap(), NV12);
    assert_eq!(input_pixel(EncoderKind::Nvenc, &[]).unwrap(), YUV420P);
    assert!(input_pixel(EncoderKind::Amf, &[RGB24]).is_err());
}
