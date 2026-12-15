use rs_testkit::analyze::{Rect, beep_onsets, frame_indices};
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, scale_video, source_video};

fn spec(duration_s: f64) -> FixtureSpec {
    FixtureSpec {
        duration_s,
        fps: (30, 1),
        width: 640,
        height: 360,
        audio: Some(AudioFixture {
            sample_rate: 48_000,
            channels: 2,
            tone_hz: 440.0,
            beep_every_s: 1.0,
            beep_len_ms: 200,
        }),
    }
}

#[test]
fn barcode_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("src.mp4");
    source_video(&p, &spec(5.0)).unwrap();
    let got = frame_indices(&p, Rect::full(640, 360)).unwrap();
    assert_eq!(got.len(), 150, "frame count");
    for (i, (pts, idx)) in got.iter().enumerate() {
        assert_eq!(*idx, i as u32, "frame {i} index");
        assert!((pts - i as f64 / 30.0).abs() < 0.001, "frame {i} pts {pts}");
    }
}

#[test]
fn beep_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("src.mp4");
    source_video(&p, &spec(5.0)).unwrap();
    let onsets = beep_onsets(&p, 0, 440.0).unwrap();
    assert_eq!(onsets.len(), 5, "onsets {onsets:?}");
    for (k, t) in onsets.iter().enumerate() {
        assert!((t - k as f64).abs() < 0.005, "beep {k} at {t}");
    }
}

#[test]
fn barcode_survives_downscale() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("src.mp4");
    let q = dir.path().join("small.mp4");
    source_video(&p, &spec(2.0)).unwrap();
    scale_video(&p, &q, 160, 90).unwrap();
    let got: Vec<u32> = frame_indices(&q, Rect::full(160, 90))
        .unwrap()
        .into_iter()
        .map(|x| x.1)
        .collect();
    assert_eq!(got, (0..60).collect::<Vec<u32>>());
}
