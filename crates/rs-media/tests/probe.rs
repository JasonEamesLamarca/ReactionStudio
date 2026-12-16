use rs_core::Error;
use rs_media::{MediaSource, StreamKind, probe};
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, source_video};
use std::path::Path;

fn fixture(p: &Path) {
    source_video(
        p,
        &FixtureSpec {
            duration_s: 2.0,
            fps: (30, 1),
            width: 640,
            height: 360,
            audio: Some(AudioFixture {
                sample_rate: 48_000,
                channels: 2,
                tone_hz: 440.0,
                beep_every_s: 1.0,
                beep_len_ms: 100,
            }),
        },
    )
    .unwrap();
}

#[test]
fn probe_fixture() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("src.mp4");
    fixture(&p);
    let info = probe(&MediaSource::parse(p.to_str().unwrap(), false).unwrap()).unwrap();
    assert_eq!(info.streams.len(), 2);
    let v = info.streams.iter().find(|s| s.kind == StreamKind::Video).unwrap();
    assert_eq!((v.width, v.height, v.fps), (Some(640), Some(360), Some((30, 1))));
    assert_eq!(v.codec, "h264");
    let a = info.streams.iter().find(|s| s.kind == StreamKind::Audio).unwrap();
    assert_eq!((a.sample_rate, a.channels), (Some(48_000), Some(2)));
    let dur = info.duration.unwrap().as_secs_f64();
    assert!((dur - 2.0).abs() < 0.1, "duration {dur}");
}

#[test]
fn probe_truncated_file() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("src.mp4");
    fixture(&p);
    let bytes = std::fs::read(&p).unwrap();
    let t = d.path().join("trunc.mp4");
    std::fs::write(&t, &bytes[..10 * 1024]).unwrap();
    let r = probe(&MediaSource::File(t));
    assert!(matches!(r, Err(Error::Media(_))), "{r:?}");
}

#[test]
fn probe_not_media() {
    let d = tempfile::tempdir().unwrap();
    let t = d.path().join("notes.mp4");
    std::fs::write(&t, "this is not a video, just text\n".repeat(100)).unwrap();
    assert!(probe(&MediaSource::File(t)).is_err());
}

#[test]
fn probe_weird_path() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("-x ñ space.mp4");
    fixture(&p);
    let src = MediaSource::parse(p.to_str().unwrap(), false).unwrap();
    assert_eq!(probe(&src).unwrap().streams.len(), 2);
}

#[test]
fn reject_protocols() {
    for s in [
        "concat:a.mp4|b.mp4",
        "file:/etc/passwd",
        "pipe:0",
        "data:,abc",
        "subfile:,,start,0,end,0,,:x",
    ] {
        assert!(
            matches!(MediaSource::parse(s, true), Err(Error::InvalidInput(_))),
            "{s}"
        );
    }
    assert!(matches!(
        MediaSource::parse("http://example.com/v.mp4", false),
        Err(Error::InvalidInput(_))
    ));
    assert!(matches!(
        MediaSource::parse("https://example.com/v.mp4", true),
        Ok(MediaSource::Url(_))
    ));
    for s in [
        "http://127.0.0.1/v.mp4",
        "http://localhost/v.mp4",
        "http://[::1]/v.mp4",
        "http://169.254.169.254/x",
    ] {
        assert!(MediaSource::parse(s, true).is_err(), "{s}");
    }
}
