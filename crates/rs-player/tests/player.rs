//! Player behaviour on a virtual clock: the test advances time in 10 ms steps and calls `sync()`,
//! which returns once the player has handled every command and presented the current position.
use rs_core::time::Ns;
use rs_media::MediaSource;
use rs_media::slot::BgraFrame;
use rs_player::{NullOutput, Player, PlayerEvent, PlayerOptions};
use rs_session::clock::{Clock, VirtualClock};
use rs_session::journal::Event;
use rs_testkit::analyze::tone_amplitude;
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, source_video};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

const RATE: u32 = 48_000;

fn fixture(dir: &Path, name: &str, secs: f64, tone: Option<f32>) -> PathBuf {
    let p = dir.join(name);
    source_video(
        &p,
        &FixtureSpec {
            duration_s: secs,
            fps: (30, 1),
            width: 320,
            height: 180,
            audio: tone.map(|hz| AudioFixture {
                sample_rate: RATE,
                channels: 2,
                tone_hz: hz,
                beep_every_s: 1.0,
                beep_len_ms: 1000,
            }),
        },
    )
    .unwrap();
    p
}

fn ffmpeg(args: &[&str]) {
    let st = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .status()
        .unwrap();
    assert!(st.success(), "ffmpeg {args:?}");
}

struct Rig {
    clock: Arc<VirtualClock>,
    out: NullOutput,
    player: Player,
    events: Arc<Mutex<Vec<PlayerEvent>>>,
}

fn rig(src: &Path) -> Rig {
    let clock = Arc::new(VirtualClock::new());
    let out = NullOutput::new(RATE, 2, clock.clone());
    let player = Player::open(
        &MediaSource::File(src.to_path_buf()),
        Box::new(out.clone()),
        clock.clone(),
        PlayerOptions::default(),
    )
    .unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let ev = events.clone();
    player.set_listener(Box::new(move |e| ev.lock().unwrap().push(e)));
    player.sync();
    Rig {
        clock,
        out,
        player,
        events,
    }
}

impl Rig {
    fn run(&self, secs: f64) {
        for _ in 0..(secs * 100.0).round() as i64 {
            self.clock.advance(Ns(10_000_000));
            self.player.sync();
        }
    }
    /// Barcode index of the frame currently in the slot (or the last one seen).
    fn frame(&self, last: &mut Option<BgraFrame>) -> u32 {
        if let Some(f) = self.player.slot().take_latest() {
            *last = Some(f);
        }
        let f = last.as_ref().expect("a frame was presented");
        let luma: Vec<u8> = f.data.as_chunks::<4>().0.iter().map(|p| p[1]).collect();
        rs_media::barcode::read(&luma, f.width as usize, 0, 0, f.width as usize, f.height as usize)
            .expect("barcode readable")
    }
    fn evs(&self) -> Vec<Event> {
        self.events.lock().unwrap().iter().map(|e| e.ev).collect()
    }
}

fn secs(n: Ns) -> f64 {
    n.0 as f64 / 1e9
}

#[test]
fn plays_in_sync() {
    let d = tempfile::tempdir().unwrap();
    let r = rig(&fixture(d.path(), "a.mp4", 10.0, Some(1000.0)));
    let mut last = None;
    r.player.play();
    r.run(3.0);
    let f = r.frame(&mut last);
    assert!((89..=91).contains(&f), "frame {f}");
    assert!(
        (secs(r.player.position()) - 3.0).abs() < 0.04,
        "pos {:?}",
        r.player.position()
    );
    assert_eq!(r.evs(), vec![Event::Play { src: Ns::ZERO }]);
    // the audio output got the source tone
    assert!(tone_amplitude(&r.out.recent(4800), RATE, 1000.0) > 0.1);
}

#[test]
fn pause_freezes() {
    let d = tempfile::tempdir().unwrap();
    let r = rig(&fixture(d.path(), "a.mp4", 10.0, Some(1000.0)));
    let mut last = None;
    r.player.play();
    r.run(2.0);
    r.player.pause();
    r.player.sync();
    let (p, f, w) = (r.player.position(), r.frame(&mut last), r.out.written());
    r.run(1.0);
    assert_eq!(r.player.position(), p);
    assert_eq!(r.frame(&mut last), f);
    assert_eq!(r.out.written(), w, "no audio while paused");
    assert!(matches!(r.evs()[1], Event::Pause { .. }));
}

#[test]
fn seek_accuracy() {
    let d = tempfile::tempdir().unwrap();
    let r = rig(&fixture(d.path(), "a.mp4", 10.0, Some(1000.0)));
    let mut last = None;
    r.player.seek(Ns(7_500_000_000));
    r.run(0.1);
    let f = r.frame(&mut last);
    assert!((224..=226).contains(&f), "frame {f}");
    assert!(!r.player.state().playing);
    let evs = r.evs();
    assert_eq!(evs.len(), 1, "{evs:?}");
    match evs[0] {
        Event::Seek { from, to } => {
            assert_eq!(from, Ns::ZERO);
            assert!((secs(to) - 7.5).abs() < 0.04, "{to:?}");
        }
        e => panic!("{e:?}"),
    }
}

#[test]
fn seek_near_end_paused() {
    let d = tempfile::tempdir().unwrap();
    let r = rig(&fixture(d.path(), "a.mp4", 10.0, Some(1000.0)));
    let mut last = None;
    let dur = r.player.state().duration;
    r.player.seek(Ns(dur.0 - 100_000_000));
    r.run(0.2);
    let f = r.frame(&mut last);
    assert!((296..=298).contains(&f), "frame {f}");
    assert!(!r.player.state().playing);
    assert!(!r.evs().iter().any(|e| matches!(e, Event::Play { .. })));
    r.player.play();
    r.run(0.5);
    let st = r.player.state();
    assert!(st.ended && !st.playing, "{st:?}");
    assert_eq!(r.frame(&mut last), 299);
}

#[test]
fn rate_2x() {
    let d = tempfile::tempdir().unwrap();
    let r = rig(&fixture(d.path(), "a.mp4", 10.0, Some(1000.0)));
    r.player.set_rate(2.0);
    r.player.play();
    r.run(2.0);
    assert!(
        (secs(r.player.position()) - 4.0).abs() < 0.04,
        "{:?}",
        r.player.position()
    );
    assert!(r.evs().contains(&Event::Rate { rate: 2.0 }));
}

#[test]
fn step_frames() {
    let d = tempfile::tempdir().unwrap();
    let r = rig(&fixture(d.path(), "a.mp4", 10.0, Some(1000.0)));
    let mut last = None;
    r.player.seek(Ns(1_000_000_000));
    r.run(0.05);
    assert_eq!(r.frame(&mut last), 30);
    r.player.step(5);
    r.run(0.05);
    assert_eq!(r.frame(&mut last), 35);
    r.player.step(-5);
    r.run(0.05);
    assert_eq!(r.frame(&mut last), 30);
}

#[test]
fn no_audio_source() {
    let d = tempfile::tempdir().unwrap();
    let r = rig(&fixture(d.path(), "v.mp4", 10.0, None));
    let mut last = None;
    r.player.play();
    r.run(3.0);
    let f = r.frame(&mut last);
    assert!((89..=91).contains(&f), "frame {f}");
    assert!((secs(r.player.position()) - 3.0).abs() < 0.04);
    assert_eq!(r.out.written(), 0);
}

#[test]
fn audio_track_switch() {
    let d = tempfile::tempdir().unwrap();
    let v = fixture(d.path(), "v.mp4", 10.0, None);
    let two = d.path().join("two.mkv");
    ffmpeg(&[
        "-i",
        v.to_str().unwrap(),
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=10",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=880:sample_rate=48000:duration=10",
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-map",
        "2:a",
        "-c:v",
        "copy",
        "-c:a",
        "flac",
        two.to_str().unwrap(),
    ]);
    let r = rig(&two);
    let tracks = r.player.audio_tracks();
    assert_eq!(tracks.len(), 2);
    r.player.play();
    r.run(1.0);
    assert!(tone_amplitude(&r.out.recent(4800), RATE, 440.0) > 0.05);
    r.player.select_audio(Some(tracks[1]));
    r.run(0.1);
    let x = r.out.recent(2400);
    assert!(tone_amplitude(&x, RATE, 880.0) > 0.05, "880 Hz after switch");
    assert!(tone_amplitude(&x, RATE, 440.0) < 0.01, "440 Hz gone");
}

#[test]
fn source_subtitles() {
    let d = tempfile::tempdir().unwrap();
    let v = fixture(d.path(), "v.mp4", 10.0, Some(1000.0));
    let srt = d.path().join("s.srt");
    std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,000\nhello\n\n").unwrap();
    let mkv = d.path().join("subs.mkv");
    ffmpeg(&[
        "-i",
        v.to_str().unwrap(),
        "-i",
        srt.to_str().unwrap(),
        "-map",
        "0",
        "-map",
        "1",
        "-c",
        "copy",
        "-c:s",
        "srt",
        mkv.to_str().unwrap(),
    ]);
    let r = rig(&mkv);
    let subs = r.player.subtitle_tracks();
    assert_eq!(subs.len(), 1);
    r.player.select_subtitle(Some(subs[0]));
    r.player.seek(Ns(1_500_000_000));
    r.run(0.5);
    assert_eq!(r.player.subtitle_text().as_deref(), Some("hello"));
    r.player.seek(Ns(2_500_000_000));
    r.run(0.1);
    assert_eq!(r.player.subtitle_text(), None);
}

#[test]
fn rapid_commands() {
    let d = tempfile::tempdir().unwrap();
    let r = rig(&fixture(d.path(), "a.mp4", 10.0, Some(1000.0)));
    let mut x: u64 = 12345;
    let mut last_cmd = 0;
    for _ in 0..50 {
        x = x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        last_cmd = (x >> 33) % 3;
        match last_cmd {
            0 => r.player.play(),
            1 => r.player.pause(),
            _ => r.player.seek(Ns(((x >> 20) % 9_000) as i64 * 1_000_000)),
        }
        r.clock.advance(Ns(20_000_000));
    }
    r.player.sync();
    let ats: Vec<Ns> = r.events.lock().unwrap().iter().map(|e| e.at).collect();
    assert!(ats.windows(2).all(|w| w[0] <= w[1]), "event times ordered");
    let st = r.player.state();
    match last_cmd {
        0 => assert!(st.playing || st.ended),
        1 => assert!(!st.playing),
        _ => {}
    }
}

#[test]
fn bounded_memory() {
    let d = tempfile::tempdir().unwrap();
    let r = rig(&fixture(d.path(), "long.mp4", 600.0, Some(1000.0)));
    r.player.set_rate(4.0);
    r.player.play();
    for _ in 0..30 {
        r.run(1.0);
        let s = r.player.debug_stats();
        assert!(s.video_frames_held <= 8, "{s:?}");
        assert!(s.audio_buffered_s <= 1.0, "{s:?}");
    }
    assert!(
        (secs(r.player.position()) - 120.0).abs() < 0.1,
        "{:?}",
        r.player.position()
    );
}

#[test]
fn clock_is_injected() {
    // guard: the rig clock really drives the player (not wall time)
    let d = tempfile::tempdir().unwrap();
    let r = rig(&fixture(d.path(), "a.mp4", 10.0, Some(1000.0)));
    r.player.play();
    std::thread::sleep(std::time::Duration::from_millis(300));
    r.player.sync();
    assert!(secs(r.player.position()) < 0.02, "{:?}", r.player.position());
    let _ = r.clock.now();
}
