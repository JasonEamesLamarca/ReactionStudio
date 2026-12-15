use rs_core::time::Ns;
use rs_media::{MediaSource, probe};
use rs_session::journal::{Event, read_journal};
use rs_session::record::{Script, record};
use rs_session::sim::{SimCamera, SimMic};
use rs_testkit::analyze::{Rect, beep_onsets, frame_indices};
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, source_video};
use std::path::{Path, PathBuf};

const FPS: u32 = 30;

fn script() -> Script {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/scripts/pause-seek-rate.json");
    Script::from_json(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn session(tmp: &Path) -> PathBuf {
    let src = tmp.join("source.mp4");
    source_video(
        &src,
        &FixtureSpec {
            duration_s: 30.0,
            fps: (FPS, 1),
            width: 320,
            height: 180,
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
    let s = script();
    let cam = SimCamera::new(320, 180, (FPS, 1), Ns::ZERO, s.end);
    let mic = SimMic::new(48_000, 1, 1000.0, Ns::ZERO, s.end);
    let dir = tmp.join("session");
    record(&s, &MediaSource::File(src), &dir, Box::new(cam), Box::new(mic)).unwrap();
    dir
}

#[test]
fn records_scripted_session() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = session(tmp.path());
    for f in ["camera.mkv", "mic.mkv", "journal.jsonl", "session.json"] {
        assert!(dir.join(f).is_file(), "{f} missing");
    }
    let j = read_journal(&dir.join("journal.jsonl")).unwrap();
    let s = script();
    assert_eq!(j.first().unwrap().ev, Event::SessionStart);
    assert_eq!(j.last().unwrap().ev, Event::Stop);
    assert_eq!(j.last().unwrap().t, s.end);
    assert_eq!(&j[1..j.len() - 1], &s.events[..]);
    let meta: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("session.json")).unwrap()).unwrap();
    assert_eq!(meta["version"], 1);
    assert_eq!(meta["source_sha256"].as_str().unwrap().len(), 64);
}

#[test]
fn capture_streams_are_continuous() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = session(tmp.path());
    // camera: every session frame except those inside the session pause (40 s..45 s)
    let got: Vec<u32> = frame_indices(&dir.join("camera.mkv"), Rect::full(320, 180))
        .unwrap()
        .into_iter()
        .map(|x| x.1)
        .collect();
    let want: Vec<u32> = (0..60 * FPS)
        .filter(|i| !(40 * FPS..45 * FPS).contains(i))
        .collect();
    assert_eq!(got.len(), want.len());
    assert_eq!(got, want);
    // mic: a beep at every whole session second outside the pause, at its session time
    let on = beep_onsets(&dir.join("mic.mkv"), 0, 1000.0).unwrap();
    let want: Vec<f64> = (0..60)
        .filter(|k| !(40..45).contains(k))
        .map(|k| k as f64)
        .collect();
    assert_eq!(on.len(), want.len(), "{on:?}");
    for (a, b) in on.iter().zip(&want) {
        assert!((a - b).abs() < 0.005, "beep at {a}, expected {b}");
    }
}

#[test]
fn recoverable_after_kill() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = session(tmp.path());
    let cam = dir.join("camera.mkv");
    let bytes = std::fs::read(&cam).unwrap();
    let cut = tmp.path().join("cut.mkv");
    std::fs::write(&cut, &bytes[..bytes.len() * 7 / 10]).unwrap();
    assert!(probe(&MediaSource::File(cut.clone())).is_ok());
    let got: Vec<u32> = frame_indices(&cut, Rect::full(320, 180))
        .unwrap()
        .into_iter()
        .map(|x| x.1)
        .collect();
    assert!(got.len() > 500, "only {} frames readable", got.len());
    assert_eq!(got, (0..got.len() as u32).collect::<Vec<_>>());
}
