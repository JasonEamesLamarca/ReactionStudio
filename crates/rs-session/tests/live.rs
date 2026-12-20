//! Live recording on the real monotonic clock, with simulated devices paced to real time.
use rs_core::time::Ns;
use rs_core::{CancelToken, Error, Result};
use rs_export::{ExportSettings, export_combined, export_reaction};
use rs_media::MediaSource;
use rs_session::capture::{
    AudioCapture, AudioFormat, CapturedAudio, CapturedFrame, VideoCapture, VideoFormat,
};
use rs_session::clock::{Clock, MonotonicClock};
use rs_session::journal::{Event, read_journal};
use rs_session::live::{LiveOptions, LiveSession, LiveState};
use rs_session::record::SessionDir;
use rs_session::recover::recover;
use rs_session::sim::{SimCamera, SimMic};
use rs_session::timeline::reconstruct;
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, source_video};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MIB: u64 = 1024 * 1024;

fn secs(s: f64) -> Ns {
    Ns::from_secs_f64(s)
}

fn wait_until(clock: &dyn Clock, t: Ns) {
    loop {
        let now = clock.now();
        if now >= t {
            return;
        }
        std::thread::sleep(Duration::from_nanos((t - now).0.min(5_000_000) as u64));
    }
}

/// A simulated device delivered in real time; optionally failing from `fail_at` on.
struct Paced<T> {
    inner: T,
    clock: Arc<dyn Clock>,
    fail_at: Option<Ns>,
}

impl<T: VideoCapture> VideoCapture for Paced<T> {
    fn format(&self) -> VideoFormat {
        self.inner.format()
    }
    fn next_frame(&mut self) -> Result<Option<CapturedFrame>> {
        let f = self.inner.next_frame()?;
        if let Some(f) = &f {
            if self.fail_at.is_some_and(|x| f.t >= x) {
                wait_until(&*self.clock, f.t);
                return Err(Error::Io(std::io::Error::other("camera unplugged")));
            }
            wait_until(&*self.clock, f.t);
        }
        Ok(f)
    }
}

impl<T: AudioCapture> AudioCapture for Paced<T> {
    fn format(&self) -> AudioFormat {
        self.inner.format()
    }
    fn next_chunk(&mut self) -> Result<Option<CapturedAudio>> {
        let c = self.inner.next_chunk()?;
        if let Some(c) = &c {
            wait_until(&*self.clock, c.t);
        }
        Ok(c)
    }
}

struct Rig {
    tmp: tempfile::TempDir,
    src: PathBuf,
    clock: Arc<MonotonicClock>,
}

impl Rig {
    fn new() -> Rig {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("source.mp4");
        make_source(&src);
        Rig {
            tmp,
            src,
            clock: Arc::new(MonotonicClock::new()),
        }
    }
    fn dir(&self) -> PathBuf {
        self.tmp.path().join("session")
    }
    fn start(&self, cam_fail: Option<Ns>, opts: LiveOptions) -> LiveSession {
        start_session(&self.dir(), &self.src, self.clock.clone(), cam_fail, opts)
    }
    /// Sleep until `s` seconds after `t0` on the session clock.
    fn at(&self, t0: Ns, s: f64) {
        wait_until(&*self.clock, t0 + secs(s));
    }
}

fn make_source(src: &Path) {
    source_video(
        src,
        &FixtureSpec {
            duration_s: 30.0,
            fps: (30, 1),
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
}

fn start_session(
    dir: &Path,
    src: &Path,
    clock: Arc<dyn Clock>,
    cam_fail: Option<Ns>,
    opts: LiveOptions,
) -> LiveSession {
    let end = secs(120.0);
    let cam = Paced {
        inner: SimCamera::new(320, 180, (30, 1), Ns::ZERO, end),
        clock: clock.clone(),
        fail_at: cam_fail,
    };
    let mic = Paced {
        inner: SimMic::new(48_000, 1, 1000.0, Ns::ZERO, end),
        clock: clock.clone(),
        fail_at: None,
    };
    LiveSession::start(
        dir,
        &MediaSource::File(src.to_path_buf()),
        Box::new(cam),
        Box::new(mic),
        clock,
        opts,
    )
    .unwrap()
}

fn settings() -> ExportSettings {
    ExportSettings {
        preset: "veryfast".into(),
        ..ExportSettings::default()
    }
}

fn ffprobe(args: &[&str], p: &Path) -> String {
    let o = Command::new("ffprobe")
        .args(["-v", "error"])
        .args(args)
        .arg(p)
        .output()
        .expect("ffprobe on PATH");
    assert!(
        o.status.success(),
        "{}: {}",
        p.display(),
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// Sorted packet times (s) of the first stream of `kind` ("v" or "a").
fn packet_times(p: &Path, kind: &str) -> Vec<f64> {
    let out = ffprobe(
        &[
            "-select_streams",
            &format!("{kind}:0"),
            "-show_entries",
            "packet=pts_time",
            "-of",
            "csv=p=0",
        ],
        p,
    );
    let mut v: Vec<f64> = out.lines().filter_map(|l| l.trim().parse().ok()).collect();
    v.sort_by(f64::total_cmp);
    v
}

fn duration_s(p: &Path) -> f64 {
    ffprobe(&["-show_entries", "format=duration", "-of", "csv=p=0"], p)
        .trim()
        .parse()
        .unwrap()
}

fn audio_stream_count(p: &Path) -> usize {
    ffprobe(
        &[
            "-select_streams",
            "a",
            "-show_entries",
            "stream=index",
            "-of",
            "csv=p=0",
        ],
        p,
    )
    .lines()
    .filter(|l| !l.trim().is_empty())
    .count()
}

fn timeline_of(sd: &SessionDir) -> rs_session::timeline::CompositeTimeline {
    let entries = read_journal(&sd.journal()).unwrap();
    reconstruct(&entries, sd.meta().unwrap().source_duration).unwrap()
}

#[test]
fn live_records_and_exports() {
    let r = Rig::new();
    let s = r.start(None, LiveOptions::default());
    let t0 = r.clock.now();
    r.at(t0, 0.5);
    s.event(Event::Play { src: Ns::ZERO }).unwrap();
    r.at(t0, 1.5);
    s.event(Event::Pause { src: secs(1.0) }).unwrap();
    r.at(t0, 2.0);
    s.event(Event::Seek {
        from: secs(1.0),
        to: secs(10.0),
    })
    .unwrap();
    r.at(t0, 2.2);
    s.event(Event::Play { src: secs(10.0) }).unwrap();
    r.at(t0, 4.0);
    let sd = s.stop().unwrap();

    let entries = read_journal(&sd.journal()).unwrap();
    let evs: Vec<Event> = entries.iter().map(|e| e.ev).collect();
    assert_eq!(evs.first(), Some(&Event::SessionStart));
    assert_eq!(evs.last(), Some(&Event::Stop));
    assert_eq!(evs.len(), 6, "{evs:?}");
    let tl = timeline_of(&sd);
    let start = entries[0].t;
    let pos = |session_s: f64| {
        let out = t0 + secs(session_s) - start;
        tl.source_position(out).unwrap().as_secs_f64()
    };
    let near = |got: f64, want: f64| (got - want).abs() <= 0.06;
    assert!(near(pos(0.3), 0.0), "frozen at 0 before Play: {}", pos(0.3));
    assert!(near(pos(1.0), 0.5), "playing from 0 at 0.5 s: {}", pos(1.0));
    assert!(near(pos(1.8), 1.0), "paused at 1.0: {}", pos(1.8));
    assert!(near(pos(2.1), 10.0), "seeked to 10 while paused: {}", pos(2.1));
    assert!(near(pos(3.2), 11.0), "playing from 10 at 2.2 s: {}", pos(3.2));
    assert!(
        (tl.duration.as_secs_f64() - 4.0).abs() <= 0.1,
        "duration {:?}",
        tl.duration
    );

    let out = r.tmp.path().join("combined.mp4");
    export_combined(
        &sd,
        &tl,
        &MediaSource::File(r.src.clone()),
        None,
        &settings(),
        &out,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(audio_stream_count(&out), 3);
}

/// Spec §9 clipping detection: full-scale microphone samples are counted while recording.
#[test]
fn live_counts_clipping() {
    let r = Rig::new();
    let end = secs(120.0);
    let cam = Paced {
        inner: SimCamera::new(320, 180, (30, 1), Ns::ZERO, end),
        clock: r.clock.clone(),
        fail_at: None,
    };
    let t0 = r.clock.now();
    // 480 full-scale samples 0.5 s into the session (the default beeps peak at 0.25)
    let mic = Paced {
        inner: SimMic::new(48_000, 1, 1000.0, Ns::ZERO, end).with_clip(vec![1.0; 480], t0 + secs(0.5)),
        clock: r.clock.clone(),
        fail_at: None,
    };
    let s = LiveSession::start(
        &r.dir(),
        &MediaSource::File(r.src.clone()),
        Box::new(cam),
        Box::new(mic),
        r.clock.clone(),
        LiveOptions::default(),
    )
    .unwrap();
    r.at(t0, 0.3);
    assert_eq!(s.status().mic_clipped, 0);
    r.at(t0, 1.2);
    assert!(
        s.status().mic_clipped >= 400,
        "clipped {}",
        s.status().mic_clipped
    );
    s.stop().unwrap();
}

#[test]
fn pause_resume_gap() {
    let r = Rig::new();
    let s = r.start(None, LiveOptions::default());
    let t0 = r.clock.now();
    r.at(t0, 1.0);
    s.pause().unwrap();
    assert!(matches!(s.status().state, LiveState::Paused));
    r.at(t0, 2.0);
    s.resume().unwrap();
    r.at(t0, 3.0);
    let sd = s.stop().unwrap();
    let tl = timeline_of(&sd);
    assert!(
        (tl.duration.as_secs_f64() - 2.0).abs() <= 0.1,
        "output {:?}",
        tl.duration
    );
    let ts = packet_times(&sd.camera(), "v");
    let gap = ts.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
    assert!((gap - 1.0).abs() <= 0.1, "largest camera gap {gap} s");
}

#[test]
fn camera_failure_finalises() {
    let r = Rig::new();
    let s = r.start(Some(secs(2.0)), LiveOptions::default());
    let t0 = r.clock.now();
    r.at(t0, 2.0);
    let deadline = Instant::now() + Duration::from_secs(1);
    let st = loop {
        let st = s.status();
        if matches!(st.state, LiveState::Failed(_)) || Instant::now() > deadline {
            break st;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    match &st.state {
        LiveState::Failed(m) => assert!(m.starts_with("camera"), "{m}"),
        other => panic!("state {other:?} after the camera failed"),
    }
    assert!(!st.camera_ok && st.mic_ok);
    r.at(t0, 3.5);
    let sd = s.stop().unwrap();
    let cam = packet_times(&sd.camera(), "v");
    let last = *cam.last().unwrap();
    assert!((last - 2.0).abs() <= 0.1, "camera ends at {last} s");
    let mic = packet_times(&sd.mic(), "a");
    assert!(*mic.last().unwrap() >= 3.2, "mic stopped at {:?}", mic.last());
    let entries = read_journal(&sd.journal()).unwrap();
    assert_eq!(entries.last().unwrap().ev, Event::Stop);
}

#[test]
fn low_disk_stops() {
    let r = Rig::new();
    let begun = Instant::now();
    let opts = LiveOptions {
        min_free_bytes: 500 * MIB,
        free_space: Box::new(move |_| {
            Ok(if begun.elapsed() < Duration::from_millis(1500) {
                10 * 1024 * MIB
            } else {
                400 * MIB
            })
        }),
    };
    let s = r.start(None, opts);
    let stopped_at = loop {
        if let LiveState::Failed(m) = s.status().state {
            assert!(m.starts_with("disk"), "{m}");
            break begun.elapsed();
        }
        assert!(begun.elapsed() < Duration::from_secs(4), "no stop on low disk");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(
        stopped_at <= Duration::from_millis(2500),
        "stopped {stopped_at:?} after start (low from 1.5 s)"
    );
    let frames = s.status().camera_frames;
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        s.status().camera_frames,
        frames,
        "still recording after the low-disk stop"
    );
    let sd = s.stop().unwrap();
    assert!(duration_s(&sd.camera()) > 1.0);
    assert!(duration_s(&sd.mic()) > 1.0);
    assert_eq!(
        read_journal(&sd.journal()).unwrap().last().unwrap().ev,
        Event::Stop
    );
    assert!(sd.meta().is_ok());
}

#[test]
fn rapid_events_ordered() {
    let r = Rig::new();
    let s = Arc::new(r.start(None, LiveOptions::default()));
    let hs: Vec<_> = (0..2)
        .map(|k| {
            let s = s.clone();
            std::thread::spawn(move || {
                for i in 0..25 {
                    let src = secs((k * 25 + i) as f64 * 0.1);
                    let ev = if i % 2 == 0 {
                        Event::Play { src }
                    } else {
                        Event::Pause { src }
                    };
                    s.event(ev).unwrap();
                }
            })
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    let sd = s.stop().unwrap();
    let entries = read_journal(&sd.journal()).unwrap();
    assert_eq!(entries.len(), 52);
    assert!(entries.windows(2).all(|w| w[0].t <= w[1].t));
}

#[test]
fn cancel_removes_dir() {
    let r = Rig::new();
    let s = r.start(None, LiveOptions::default());
    std::thread::sleep(Duration::from_millis(500));
    s.cancel().unwrap();
    assert!(!r.dir().exists());
}

#[test]
fn event_rejects_session_markers() {
    let r = Rig::new();
    let s = r.start(None, LiveOptions::default());
    for ev in [
        Event::SessionStart,
        Event::Stop,
        Event::SessionPause,
        Event::SessionResume,
    ] {
        assert!(
            matches!(s.event(ev), Err(Error::InvalidInput(_))),
            "{ev:?} accepted"
        );
    }
    s.cancel().unwrap();
}

/// Child process of `recover_after_kill`: records into `RS_LIVE_CHILD` until killed.
#[test]
#[ignore = "helper process for recover_after_kill"]
fn live_child() {
    let dir = PathBuf::from(std::env::var("RS_LIVE_CHILD").expect("run by recover_after_kill"));
    let src = PathBuf::from(std::env::var("RS_LIVE_SRC").unwrap());
    let clock: Arc<dyn Clock> = Arc::new(MonotonicClock::new());
    let s = start_session(&dir, &src, clock.clone(), None, LiveOptions::default());
    std::thread::sleep(Duration::from_millis(200));
    s.event(Event::Play { src: Ns::ZERO }).unwrap();
    std::thread::sleep(Duration::from_secs(60));
    drop(s);
}

#[test]
fn recover_after_kill() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("source.mp4");
    make_source(&src);
    let dir = tmp.path().join("session");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["live_child", "--exact", "--ignored", "--nocapture"])
        .env("RS_LIVE_CHILD", &dir)
        .env("RS_LIVE_SRC", &src)
        .spawn()
        .unwrap();
    let t = Instant::now();
    while !dir.join("journal.jsonl").exists() {
        assert!(t.elapsed() < Duration::from_secs(20), "child never started");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(2500));
    child.kill().unwrap(); // SIGKILL
    child.wait().unwrap();
    assert!(
        !dir.join("session.json").exists(),
        "a killed session has no session.json"
    );

    let sd = recover(&dir).unwrap();
    let entries = read_journal(&sd.journal()).unwrap();
    assert_eq!(entries.last().unwrap().ev, Event::Stop);
    let tl = timeline_of(&sd);
    let out = tmp.path().join("reaction.mp4");
    export_reaction(&sd, &tl, None, &settings(), &out, &CancelToken::new()).unwrap();
    let d = duration_s(&out);
    assert!(d >= 1.5, "recovered reaction is {d} s");
    // recovering again changes nothing
    assert_eq!(recover(&dir).unwrap(), sd);
    assert_eq!(read_journal(&sd.journal()).unwrap(), entries);
}

/// Review I3: the session says when both devices have delivered (the UI shows "starting" before
/// that), and `stop` before then waits for them instead of failing.
#[test]
fn started_once_both_devices_delivered() {
    let r = Rig::new();
    let t0 = r.clock.now();
    let end = secs(120.0);
    let cam = Paced {
        inner: SimCamera::new(320, 180, (30, 1), t0, end),
        clock: r.clock.clone(),
        fail_at: None,
    };
    // a microphone that takes 0.8 s to deliver its first audio
    let mic = Paced {
        inner: SimMic::new(48_000, 1, 1000.0, t0 + secs(0.8), end),
        clock: r.clock.clone(),
        fail_at: None,
    };
    let s = LiveSession::start(
        &r.dir(),
        &MediaSource::File(r.src.clone()),
        Box::new(cam),
        Box::new(mic),
        r.clock.clone(),
        LiveOptions::default(),
    )
    .unwrap();
    r.at(t0, 0.3);
    assert!(!s.status().started, "mic has not delivered yet");
    // stop now: waits for the mic, then saves
    let sd = s
        .stop()
        .expect("stop before the mic started still saves the session");
    let meta = sd.meta().unwrap();
    assert!(meta.mic_start >= t0 + secs(0.8), "{meta:?}");
    assert!(s.status().started);
}

/// A camera that notes, when asked for its first frame, whether the session's camera file
/// already exists.
struct FirstFrameProbe {
    inner: Paced<SimCamera>,
    file: PathBuf,
    file_existed: Arc<std::sync::Mutex<Option<bool>>>,
}

impl VideoCapture for FirstFrameProbe {
    fn format(&self) -> VideoFormat {
        self.inner.format()
    }
    fn next_frame(&mut self) -> Result<Option<CapturedFrame>> {
        let mut seen = self.file_existed.lock().unwrap();
        if seen.is_none() {
            *seen = Some(self.file.exists());
        }
        drop(seen);
        self.inner.next_frame()
    }
}

/// Windows soak (2 h, lab VM): the only frames dropped were 3 at the very start, because the
/// camera delivered frames before its writer had created the file and opened x264, and the
/// 8-frame queue filled. The writer is ready before the camera is read.
#[test]
fn camera_writer_ready_before_first_frame() {
    let r = Rig::new();
    let t0 = r.clock.now();
    let end = secs(120.0);
    let file_existed = Arc::new(std::sync::Mutex::new(None));
    let cam = FirstFrameProbe {
        inner: Paced {
            inner: SimCamera::new(320, 180, (30, 1), t0, end),
            clock: r.clock.clone(),
            fail_at: None,
        },
        file: SessionDir { root: r.dir() }.camera(),
        file_existed: file_existed.clone(),
    };
    let mic = Paced {
        inner: SimMic::new(48_000, 1, 1000.0, t0, end),
        clock: r.clock.clone(),
        fail_at: None,
    };
    let s = LiveSession::start(
        &r.dir(),
        &MediaSource::File(r.src.clone()),
        Box::new(cam),
        Box::new(mic),
        r.clock.clone(),
        LiveOptions::default(),
    )
    .unwrap();
    r.at(t0, 1.0);
    s.stop().unwrap();
    assert_eq!(
        *file_existed.lock().unwrap(),
        Some(true),
        "camera file not open before the first frame"
    );
    assert_eq!(s.status().dropped_frames, 0);
}

/// A camera that holds back its first `backlog` frames and hands them out at once, like a device
/// (or the CLI's barcode camera) that captured while the recorder was still opening its files.
struct Backlog {
    inner: SimCamera,
    clock: Arc<dyn Clock>,
    backlog: u64,
    served: u64,
}

impl VideoCapture for Backlog {
    fn format(&self) -> VideoFormat {
        self.inner.format()
    }
    fn next_frame(&mut self) -> Result<Option<CapturedFrame>> {
        let f = self.inner.next_frame()?;
        if let Some(f) = &f
            && self.served >= self.backlog
        {
            wait_until(&*self.clock, f.t);
        }
        self.served += 1;
        Ok(f)
    }
}

/// Windows lab (rs-cli live_record_barcode_camera under load): a backlog of camera frames at the
/// start overflowed the 8-frame queue and one was dropped. Half a second of frames handed out at
/// once must all be recorded.
#[test]
fn camera_backlog_at_start_is_not_dropped() {
    let r = Rig::new();
    let t0 = r.clock.now();
    let end = secs(120.0);
    let cam = Backlog {
        inner: SimCamera::new(320, 180, (30, 1), t0, end),
        clock: r.clock.clone(),
        backlog: 15,
        served: 0,
    };
    let mic = Paced {
        inner: SimMic::new(48_000, 1, 1000.0, t0, end),
        clock: r.clock.clone(),
        fail_at: None,
    };
    let s = LiveSession::start(
        &r.dir(),
        &MediaSource::File(r.src.clone()),
        Box::new(cam),
        Box::new(mic),
        r.clock.clone(),
        LiveOptions::default(),
    )
    .unwrap();
    r.at(t0, 1.5);
    s.stop().unwrap();
    assert_eq!(s.status().dropped_frames, 0);
}

/// Review C1 race (Windows lab, 1 in 5 runs): the app journaled the player state after the session
/// was live, so a camera frame could arrive first and the export opened on the source's first
/// frame before jumping to where the video was playing. `journal_at_start` stamps the player
/// state with the session's start time, even when called later: the first segment plays from there.
#[test]
fn initial_player_state_is_journaled_before_the_first_frame() {
    use rs_session::timeline::SegKind;
    let r = Rig::new();
    let s = r.start(None, LiveOptions::default());
    // as the app does: the player is read once the session is live, later than its start
    std::thread::sleep(Duration::from_millis(300));
    s.journal_at_start(&[
        Event::Rate { rate: 2.0 },
        Event::Seek {
            from: Ns::ZERO,
            to: secs(2.0),
        },
        Event::Play { src: secs(2.0) },
    ])
    .unwrap();
    assert!(s.journal_at_start(&[Event::Stop]).is_err());
    std::thread::sleep(Duration::from_millis(500));
    s.stop().unwrap();
    let sd = SessionDir { root: r.dir() };
    let j = read_journal(&sd.journal()).unwrap();
    let evs: Vec<&Event> = j.iter().map(|e| &e.ev).collect();
    assert_eq!(evs[0], &Event::SessionStart, "{evs:?}");
    assert!(
        j[1..4].iter().all(|e| e.t == j[0].t),
        "initial state not at the start: {j:?}"
    );
    let dur = secs(30.0);
    let tl = reconstruct(&j, dur).unwrap();
    let first = &tl.segments[0];
    assert!(
        matches!(first.kind, SegKind::Play { rate, src_start } if rate == 2.0 && src_start >= secs(2.0)),
        "{:?}",
        tl.segments
    );
}
