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
