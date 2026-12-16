//! The FFmpeg libraries loaded at runtime must be the ones the bindings were generated for: a
//! distro FFmpeg picked up by the linker gives wrong struct layouts and random EINVAL.
#[test]
fn abi_rule() {
    assert!(rs_media::abi_matches(62, (62 << 16) | (3 << 8) | 100));
    assert!(!rs_media::abi_matches(62, (61 << 16) | (7 << 8) | 103));
}

#[test]
fn linked_ffmpeg_matches_bindings() {
    rs_media::check_ffmpeg_abi().expect("linked FFmpeg matches the bindings");
}
