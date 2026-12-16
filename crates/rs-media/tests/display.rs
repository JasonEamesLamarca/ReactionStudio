//! Display transform: rotation metadata and non-square pixels (Plan 2 Task 1).
//! Fixtures are made with the ffmpeg CLI (test only); the reference for "upright" is ffmpeg's own
//! autorotation.
use ffmpeg_next as ff;
use rs_media::display::DisplayTransform;
use rs_testkit::fixtures::{FixtureSpec, rotated_fixture, source_video};
use std::path::{Path, PathBuf};
use std::process::Command;

fn ffmpeg(args: &[&str]) {
    let st = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .status()
        .unwrap();
    assert!(st.success(), "ffmpeg {args:?}");
}

fn barcode_src(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
    let p = dir.join(name);
    source_video(
        &p,
        &FixtureSpec {
            duration_s: 1.0,
            fps: (30, 1),
            width: w,
            height: h,
            audio: None,
        },
    )
    .unwrap();
    p
}

fn first_frame(p: &Path) -> (DisplayTransform, ff::frame::Video) {
    rs_media::init();
    let mut ictx = ff::format::input(p).unwrap();
    let st = ictx.streams().best(ff::media::Type::Video).unwrap();
    let (idx, tf) = (st.index(), DisplayTransform::from_stream(&st));
    let mut dec = ff::codec::context::Context::from_parameters(st.parameters())
        .unwrap()
        .decoder()
        .video()
        .unwrap();
    let mut f = ff::frame::Video::empty();
    for (s, pkt) in ictx.packets() {
        if s.index() == idx {
            dec.send_packet(&pkt).unwrap();
            if dec.receive_frame(&mut f).is_ok() {
                return (tf, f);
            }
        }
    }
    dec.send_eof().unwrap();
    dec.receive_frame(&mut f).unwrap();
    (tf, f)
}

fn read_barcode(f: &ff::frame::Video) -> Option<u32> {
    rs_media::barcode::read(
        f.data(0),
        f.stride(0),
        0,
        0,
        f.width() as usize,
        f.height() as usize,
    )
}

#[test]
fn rotation_90_fixture() {
    let dir = tempfile::tempdir().unwrap();
    let (tf, f) = first_frame(&rotated_fixture(dir.path()).unwrap());
    assert_eq!(tf.rotation, 90);
    assert_eq!(tf.display_size(f.width(), f.height()), (180, 320));
    let out = tf.apply(&f, 180, 320).unwrap();
    assert_eq!((out.width(), out.height()), (180, 320));
    assert_eq!(out.format(), ff::format::Pixel::YUV420P);
    assert_eq!(read_barcode(&out), Some(0), "rotated frame is upright");
}

#[test]
fn sar_2_1_fixture() {
    let dir = tempfile::tempdir().unwrap();
    let plain = barcode_src(dir.path(), "plain.mp4", 320, 180);
    let sar = dir.path().join("sar.mp4");
    ffmpeg(&[
        "-i",
        plain.to_str().unwrap(),
        "-vf",
        "setsar=2/1",
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-qp",
        "0",
        sar.to_str().unwrap(),
    ]);
    let (tf, f) = first_frame(&sar);
    assert_eq!(tf.sar, (2, 1));
    // displayed 640x180; never upscale: the height is halved instead
    assert_eq!(tf.display_size(f.width(), f.height()), (320, 90));
    let out = tf.apply(&f, 320, 90).unwrap();
    assert_eq!(read_barcode(&out), Some(0));
}

#[test]
fn plain_fixture_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let (tf, f) = first_frame(&barcode_src(dir.path(), "plain.mp4", 320, 180));
    assert_eq!(
        tf,
        DisplayTransform {
            rotation: 0,
            sar: (1, 1)
        }
    );
    assert!(tf.is_identity());
    assert_eq!(tf.display_size(320, 180), (320, 180));
    let out = tf.apply(&f, 320, 180).unwrap();
    for p in 0..3 {
        let (h, w) = if p == 0 { (180, 320) } else { (90, 160) };
        for y in 0..h {
            let a = &f.data(p)[y * f.stride(p)..][..w];
            let b = &out.data(p)[y * out.stride(p)..][..w];
            assert_eq!(a, b, "plane {p} row {y}");
        }
    }
}

#[test]
fn rotation_180_and_270_sizes() {
    let t180 = DisplayTransform {
        rotation: 180,
        sar: (1, 1),
    };
    let t270 = DisplayTransform {
        rotation: 270,
        sar: (1, 1),
    };
    assert_eq!(t180.display_size(320, 180), (320, 180));
    assert_eq!(t270.display_size(320, 180), (180, 320));
    // SAR then rotation, even sizes
    let t = DisplayTransform {
        rotation: 90,
        sar: (1, 2),
    };
    assert_eq!(t.display_size(320, 180), (180, 160));
}

#[test]
fn probe_reports_rotation_and_sar() {
    let dir = tempfile::tempdir().unwrap();
    let rot = rotated_fixture(dir.path()).unwrap();
    let info = rs_media::probe(&rs_media::MediaSource::File(rot)).unwrap();
    let v = info
        .streams
        .iter()
        .find(|s| s.kind == rs_media::StreamKind::Video)
        .unwrap();
    assert_eq!(v.rotation, 90);
    assert_eq!(v.sar, (1, 1));
}
