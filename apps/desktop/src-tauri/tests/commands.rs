//! The app backend without a window: commands are plain functions over `AppState`, events go to
//! an in-memory sink. Recording uses the test-pattern camera and the software test microphone
//! (`rs_capture::TEST_MIC`), which needs no sound device; the Linux PulseAudio mic `rs_test`
//! (`rs_testkit::mic`) is only checked for being listed.
use rs_app::commands::{devices, export, mixpreview, models, player, project, record, settings};
use rs_app::state::{AppConfig, AppState, EventSink};
use rs_capture::TEST_MIC;
use rs_media::slot::FrameSlot;
use rs_media::{MediaSource, StreamKind, probe};
use rs_session::journal::{Event, read_journal};
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, source_video};
#[cfg(target_os = "linux")]
use rs_testkit::mic::TestMic;
use serde_json::Value;
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Events(Mutex<Vec<(String, Value)>>);

impl EventSink for Events {
    fn emit(&self, name: &str, payload: Value) {
        self.0.lock().unwrap().push((name.to_string(), payload));
    }
}

impl Events {
    /// The first event called `name` whose payload satisfies `pred`, waiting up to `secs`.
    fn wait(&self, name: &str, secs: f64, pred: impl Fn(&Value) -> bool) -> Value {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        loop {
            if let Some((_, v)) = self.0.lock().unwrap().iter().find(|(n, v)| n == name && pred(v)) {
                return v.clone();
            }
            assert!(
                Instant::now() < end,
                "no '{name}' event matched within {secs} s; got {:?}",
                self.0
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|(n, v)| format!("{n} {v}"))
                    .collect::<Vec<_>>()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

struct App {
    st: AppState,
    ev: Arc<Events>,
    stage: Arc<FrameSlot>,
    tmp: tempfile::TempDir,
}

fn app_in(tmp: tempfile::TempDir) -> App {
    let ev = Arc::new(Events::default());
    let stage = Arc::new(FrameSlot::new());
    let st = AppState::new(AppConfig {
        config_dir: tmp.path().join("config"),
        data_dir: tmp.path().join("data"),
        projects_dir: tmp.path().join("projects"),
        events: ev.clone(),
        audio: rs_app::state::null_audio(),
        stage: stage.clone(),
        test_devices: true,
    })
    .unwrap();
    App { st, ev, stage, tmp }
}

fn app() -> App {
    app_in(tempfile::tempdir().unwrap())
}

/// Audio outputs that are open right now (the null output, counted).
struct Counted(Box<dyn rs_player::output::AudioOutput>, Arc<AtomicUsize>);

impl rs_player::output::AudioOutput for Counted {
    fn rate(&self) -> u32 {
        self.0.rate()
    }
    fn channels(&self) -> u16 {
        self.0.channels()
    }
    fn write(&mut self, x: &[f32]) -> rs_core::Result<()> {
        self.0.write(x)
    }
    fn played(&self) -> u64 {
        self.0.played()
    }
    fn clear(&mut self) {
        self.0.clear()
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.1.fetch_sub(1, Ordering::SeqCst);
    }
}

/// An app whose audio outputs are counted.
fn app_counting() -> (App, Arc<AtomicUsize>) {
    let tmp = tempfile::tempdir().unwrap();
    let open = Arc::new(AtomicUsize::new(0));
    let n = open.clone();
    let null = rs_app::state::null_audio();
    let ev = Arc::new(Events::default());
    let stage = Arc::new(FrameSlot::new());
    let st = AppState::new(AppConfig {
        config_dir: tmp.path().join("config"),
        data_dir: tmp.path().join("data"),
        projects_dir: tmp.path().join("projects"),
        events: ev.clone(),
        audio: Arc::new(move |clock| {
            let o = null(clock)?;
            n.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(Counted(o, n.clone())) as Box<dyn rs_player::output::AudioOutput>)
        }),
        stage: stage.clone(),
        test_devices: true,
    })
    .unwrap();
    (App { st, ev, stage, tmp }, open)
}

/// A 6 s 640x360 30 fps source with stereo audio.
fn source(dir: &Path) -> PathBuf {
    let p = dir.join("source.mp4");
    source_video(
        &p,
        &FixtureSpec {
            duration_s: 6.0,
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
    p
}

fn new_project(a: &App) -> project::ProjectDto {
    let src = source(a.tmp.path());
    project::project_create(&a.st, src, "Test".into()).unwrap()
}

static SERIAL: Mutex<()> = Mutex::new(());

/// Tests that record take turns (one recording at a time, as in the app).
fn mic() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

/// The Linux virtual PulseAudio mic `rs_test`, for the listing test.
#[cfg(target_os = "linux")]
fn pulse_mic() -> MutexGuard<'static, ()> {
    static MIC: OnceLock<TestMic> = OnceLock::new();
    let g = mic();
    MIC.get_or_init(|| {
        let m = TestMic::start().expect("virtual test mic (pulseaudio, pacat, ALSA pulse plugin)");
        // SAFETY: set once, under SERIAL, before the first ALSA call in this process; the other
        // tests use the software test mic and never touch ALSA.
        unsafe { std::env::set_var("ALSA_CONFIG_PATH", m.alsa_config()) };
        m
    });
    g
}

fn wait_frame(stage: &FrameSlot, secs: f64) -> rs_media::slot::BgraFrame {
    let end = Instant::now() + Duration::from_secs_f64(secs);
    loop {
        if let Some(f) = stage.take_latest() {
            return f;
        }
        assert!(Instant::now() < end, "no stage frame within {secs} s");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Record about 2 s (preview first, so the devices are handed over), playing then pausing.
fn record_session(a: &App, p: &project::ProjectDto) -> String {
    player::player_open(&a.st, p.path.clone()).unwrap();
    record::preview_start(
        &a.st,
        record::DeviceArgs {
            camera: Some("test".into()),
            mic: Some(TEST_MIC.into()),
            gain_db: 0.0,
        },
    )
    .unwrap();
    wait_frame(&a.stage, 5.0);
    record::record_start(
        &a.st,
        record::RecordArgs {
            camera: Some("test".into()),
            mic: Some(TEST_MIC.into()),
            gain_db: 0.0,
            mirror: true,
        },
    )
    .unwrap();
    player::player_cmd(&a.st, player::PlayerCmd::Play).unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    player::player_cmd(&a.st, player::PlayerCmd::Pause).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    record::record_stop(&a.st).unwrap()
}

#[test]
fn create_and_open_project() {
    let a = app();
    let p = new_project(&a);
    assert_eq!(p.name, "Test");
    assert!(p.sessions.is_empty());
    assert!(p.path.starts_with(a.tmp.path().join("projects")), "{p:?}");
    assert!(Path::new(&p.path).join("project.json").is_file());
    let list = project::project_list(&a.st).unwrap();
    assert!(list.iter().any(|e| e.id == p.id && e.path == p.path), "{list:?}");
    let o = project::project_open(&a.st, p.path.clone()).unwrap();
    assert_eq!(o.id, p.id);
    // a second project with the same name gets its own directory
    let q = new_project(&a);
    assert_ne!(q.path, p.path);
}

/// Plan 4e: the app reopens the last project at launch; File › Close forgets it.
#[test]
fn last_project_is_remembered_across_runs_and_forgotten_on_close() {
    let a = app();
    assert_eq!(project::project_last(&a.st).unwrap(), None);
    let p = new_project(&a);
    assert_eq!(project::project_last(&a.st).unwrap(), Some(p.path.clone()));
    // a new run of the app over the same folders still knows it
    let b = app_in(a.tmp);
    assert_eq!(project::project_last(&b.st).unwrap(), Some(p.path.clone()));
    project::project_close(&b.st).unwrap();
    assert_eq!(project::project_last(&b.st).unwrap(), None);
    // opening sets it again
    project::project_open(&b.st, p.path.clone()).unwrap();
    assert_eq!(project::project_last(&b.st).unwrap(), Some(p.path.clone()));
}

#[test]
fn last_project_whose_folder_is_gone_is_none() {
    let a = app();
    let p = new_project(&a);
    std::fs::remove_dir_all(&p.path).unwrap();
    assert_eq!(project::project_last(&a.st).unwrap(), None);
}

#[test]
fn project_create_missing_file_is_invalid() {
    let a = app();
    let e = project::project_create(&a.st, "/nonexistent/clip.mp4".into(), "X".into()).unwrap_err();
    assert_eq!(e.code, "invalid", "{e:?}");
    let e = project::project_open(&a.st, a.tmp.path().join("nothing")).unwrap_err();
    assert_eq!(e.code, "invalid", "{e:?}");
}

#[test]
fn media_inspect_reports_streams() {
    let a = app();
    let src = source(a.tmp.path());
    let m = project::media_inspect(&a.st, src).unwrap();
    assert!((m.duration_ms.unwrap() - 6000.0).abs() < 100.0, "{m:?}");
    assert_eq!(m.streams.iter().filter(|s| s.kind == "video").count(), 1);
    assert_eq!(m.streams.iter().filter(|s| s.kind == "audio").count(), 1);
}

#[test]
fn player_seek_updates_state_and_stage() {
    let a = app();
    let p = new_project(&a);
    let info = player::player_open(&a.st, p.path.clone()).unwrap();
    assert!((info.duration_ms - 6000.0).abs() < 100.0, "{info:?}");
    assert_eq!(info.audio_tracks.len(), 1);
    player::player_cmd(&a.st, player::PlayerCmd::Seek { to_ms: 2000.0 }).unwrap();
    let s = player::player_state(&a.st).unwrap();
    assert!((s.position_ms - 2000.0).abs() < 50.0, "{s:?}");
    assert!(!s.playing);
    a.ev.wait("player://state", 2.0, |v| {
        (v["position_ms"].as_f64().unwrap() - 2000.0).abs() < 50.0
    });
    let f = wait_frame(&a.stage, 2.0);
    assert_eq!((f.width, f.height), (640, 360));
    player::player_cmd(&a.st, player::PlayerCmd::Rate { r: 9.0 }).unwrap_err();
}

#[test]
fn player_cmd_without_player_is_invalid() {
    let a = app();
    let e = player::player_cmd(&a.st, player::PlayerCmd::Play).unwrap_err();
    assert_eq!(e.code, "invalid", "{e:?}");
}

#[test]
fn record_session_with_test_devices() {
    let _m = mic();
    let a = app();
    let d = devices::devices_list(&a.st).unwrap();
    assert!(d.mics.iter().any(|m| m.id == TEST_MIC), "test mic listed: {d:?}");
    assert!(d.cameras.iter().any(|c| c.id == "test"), "test devices on: {d:?}");
    let p = new_project(&a);
    let id = record_session(&a, &p);
    a.ev.wait("record://status", 1.0, |v| {
        v["state"] == "recording" && v["camera_frames"].as_u64().unwrap() > 0
    });
    let o = project::project_open(&a.st, p.path.clone()).unwrap();
    assert_eq!(o.sessions, vec![id.clone()]);
    let j = read_journal(
        &Path::new(&p.path)
            .join("sessions")
            .join(&id)
            .join("journal.jsonl"),
    )
    .unwrap();
    let kinds: Vec<_> = j.iter().map(|e| e.ev).collect();
    assert!(matches!(kinds.first(), Some(Event::SessionStart)), "{kinds:?}");
    assert!(kinds.iter().any(|e| matches!(e, Event::Play { .. })), "{kinds:?}");
    assert!(
        kinds.iter().any(|e| matches!(e, Event::Pause { .. })),
        "{kinds:?}"
    );
    assert!(matches!(kinds.last(), Some(Event::Stop)), "{kinds:?}");
    // a second start while nothing records is fine; stop without a recording is invalid
    assert_eq!(record::record_stop(&a.st).unwrap_err().code, "invalid");
}

#[test]
fn record_start_twice_is_busy() {
    let _m = mic();
    let a = app();
    let p = new_project(&a);
    player::player_open(&a.st, p.path.clone()).unwrap();
    let args = || record::RecordArgs {
        camera: Some("test".into()),
        mic: Some(TEST_MIC.into()),
        gain_db: 0.0,
        mirror: false,
    };
    record::record_start(&a.st, args()).unwrap();
    assert_eq!(record::record_start(&a.st, args()).unwrap_err().code, "busy");
    record::record_cancel(&a.st).unwrap();
    let o = project::project_open(&a.st, p.path.clone()).unwrap();
    assert!(o.sessions.is_empty(), "cancelled session registered: {o:?}");
}

fn audio_streams(path: &Path) -> usize {
    probe(&MediaSource::File(path.into()))
        .unwrap()
        .streams
        .iter()
        .filter(|s| s.kind == StreamKind::Audio)
        .count()
}

#[test]
fn export_combined_finishes_with_three_audio_tracks() {
    let _m = mic();
    let a = app();
    let p = new_project(&a);
    let sid = record_session(&a, &p);
    drop(_m);
    let out = a.tmp.path().join("out");
    let job = export::export_start(
        &a.st,
        export::ExportKind::Combined,
        sid.clone(),
        out.clone(),
        None,
    )
    .unwrap();
    let done = a.ev.wait("job://done", 120.0, |v| v["id"] == job.as_str());
    let outputs: Vec<PathBuf> = serde_json::from_value(done["outputs"].clone()).unwrap();
    assert_eq!(outputs.len(), 1, "{done}");
    assert!(outputs[0].starts_with(&out), "{outputs:?}");
    assert_eq!(audio_streams(&outputs[0]), 3);
    a.ev.wait("job://progress", 0.1, |v| v["id"] == job.as_str());
    // audio tracks as separate files
    let job2 = export::export_start(&a.st, export::ExportKind::AudioTracks, sid, out.clone(), None).unwrap();
    let done = a.ev.wait("job://done", 120.0, |v| v["id"] == job2.as_str());
    assert_eq!(done["outputs"].as_array().unwrap().len(), 3, "{done}");
}

#[test]
fn job_cancel_stops_export() {
    let _m = mic();
    let a = app();
    let p = new_project(&a);
    let sid = record_session(&a, &p);
    drop(_m);
    let out = a.tmp.path().join("out");
    let job = export::export_start(&a.st, export::ExportKind::Combined, sid, out.clone(), None).unwrap();
    export::job_cancel(&a.st, job.clone()).unwrap();
    let f = a.ev.wait("job://failed", 60.0, |v| v["id"] == job.as_str());
    assert_eq!(f["error"]["code"], "cancelled", "{f}");
    assert_eq!(
        export::job_cancel(&a.st, "no-such-job".into()).unwrap_err().code,
        "invalid"
    );
}

#[test]
fn export_unknown_session_is_invalid() {
    let a = app();
    let p = new_project(&a);
    project::project_open(&a.st, p.path).unwrap();
    let e = export::export_start(
        &a.st,
        export::ExportKind::Reaction,
        uuid::Uuid::new_v4().to_string(),
        a.tmp.path().to_path_buf(),
        None,
    )
    .unwrap_err();
    assert_eq!(e.code, "invalid", "{e:?}");
}

#[test]
fn settings_persist_and_validate() {
    let a = app();
    let s = settings::settings_get(&a.st).unwrap();
    assert_eq!(
        (s.language.as_str(), s.theme.as_str(), s.advanced),
        ("en", "system", false)
    );
    let mut n = s.clone();
    n.language = "ca".into();
    n.theme = "dark".into();
    settings::settings_set(&a.st, n.clone()).unwrap();
    let mut bad = n.clone();
    bad.language = "xx".into();
    assert_eq!(settings::settings_set(&a.st, bad).unwrap_err().code, "invalid");
    let App { tmp, .. } = a;
    let b = app_in(tmp);
    assert_eq!(settings::settings_get(&b.st).unwrap(), n);
}

#[test]
fn project_settings_set_saves_export_settings() {
    let a = app();
    let p = new_project(&a);
    project::project_open(&a.st, p.path.clone()).unwrap();
    let mut s = rs_export::ExportSettings {
        crf: 30,
        ..Default::default()
    };
    project::project_settings_set(&a.st, s.clone()).unwrap();
    let back = rs_project::store::load(Path::new(&p.path)).unwrap();
    assert_eq!(back.export, s);
    s.crf = 80;
    assert_eq!(
        project::project_settings_set(&a.st, s).unwrap_err().code,
        "invalid"
    );
}

#[test]
fn mix_out_of_range_is_refused() {
    // the audio mixer (spec §9) sends these; nonsense must not reach the renderer
    let a = app();
    let p = new_project(&a);
    project::project_open(&a.st, p.path.clone()).unwrap();
    let ok = rs_export::ExportSettings::default();
    project::project_settings_set(&a.st, ok.clone()).unwrap();
    let bad: Vec<fn(&mut rs_export::audio::MixSettings)> = vec![
        |m| m.original_gain_db = -61.0,
        |m| m.original_gain_db = 13.0,
        |m| m.commentary_gain_db = f32::NAN,
        |m| m.duck.attenuation_db = -1.0,
        |m| m.duck.attenuation_db = 41.0,
        |m| m.duck.attack_ms = 0.0,
        |m| m.duck.release_ms = 6000.0,
        |m| m.loudness.lufs = -41.0,
        |m| m.loudness.lufs = -4.0,
        |m| m.loudness.true_peak_dbtp = 0.5,
        |m| m.loudness.true_peak_dbtp = f64::INFINITY,
        |m| m.voice.agc_params.target_db = 0.0,
        |m| m.voice.agc_params.target_db = -41.0,
        |m| m.voice.noise_reduction_db = 31.0,
        |m| m.voice.eq.low_db = 13.0,
        |m| m.voice.eq.presence_db = f32::NAN,
        |m| m.voice.eq.high_db = -13.0,
        |m| m.voice.compressor_params.threshold_db = 1.0,
        |m| m.voice.compressor_params.ratio = 0.5,
        |m| m.voice.compressor_params.ratio = 21.0,
    ];
    for (i, f) in bad.into_iter().enumerate() {
        let mut s = ok.clone();
        f(&mut s.mix);
        let e = project::project_settings_set(&a.st, s).unwrap_err();
        assert_eq!(e.code, "invalid", "case {i}: {}", e.message);
    }
    // the edges are allowed
    let mut s = ok.clone();
    s.mix.original_gain_db = -60.0;
    s.mix.commentary_gain_db = 12.0;
    s.mix.duck.attenuation_db = 0.0;
    s.mix.loudness.lufs = -40.0;
    s.mix.loudness.true_peak_dbtp = 0.0;
    project::project_settings_set(&a.st, s.clone()).unwrap();
    let back = rs_project::store::load(Path::new(&p.path)).unwrap();
    assert_eq!(back.export.mix, s.mix);
}

#[test]
fn capabilities_are_minimal() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
    let files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(
        files,
        vec![std::ffi::OsString::from("main.json")],
        "only one capability file"
    );
    let v: Value = serde_json::from_slice(&std::fs::read(dir.join("main.json")).unwrap()).unwrap();
    assert_eq!(v["windows"], serde_json::json!(["main"]));
    assert!(v.get("remote").is_none(), "no remote URLs: {v}");
    for p in v["permissions"].as_array().unwrap() {
        let id = p.as_str().or_else(|| p["identifier"].as_str()).unwrap();
        for banned in ["shell:", "http:", "fs:", "process:", "opener:"] {
            assert!(!id.starts_with(banned), "permission {id} is too broad");
        }
    }
}

#[test]
fn csp_allows_no_remote_content() {
    let conf: Value = serde_json::from_slice(
        &std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri.conf.json")).unwrap(),
    )
    .unwrap();
    let csp = conf["app"]["security"]["csp"].as_str().unwrap();
    // http://ipc.localhost is Tauri's own IPC endpoint on some platforms, not a remote host
    let rest = csp.replace("http://ipc.localhost", "");
    assert!(
        !rest.contains("http:") && !rest.contains("https:") && !rest.contains('*'),
        "{csp}"
    );
    assert_eq!(conf["bundle"]["targets"], serde_json::json!(["deb", "appimage"]));
}

fn px(f: &rs_media::slot::BgraFrame, x: u32, y: u32) -> [u8; 4] {
    let i = y as usize * f.stride + x as usize * 4;
    f.data[i..i + 4].try_into().unwrap()
}

#[test]
fn stage_compose_mirrors_preview_only() {
    use rs_export::layout::{Corner, Layout, PipPos};
    use rs_media::slot::BgraFrame;
    let base = BgraFrame::new(64, 36, rs_core::time::Ns(0));
    let mut cam = BgraFrame::new(32, 18, rs_core::time::Ns(0));
    for y in 0..18 {
        for x in 0..16 {
            let i = y * cam.stride + x * 4;
            cam.data[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
    }
    let orig = cam.clone();
    let layout = Layout::Pip {
        pos: PipPos::Corner(Corner::BottomRight),
        width_frac: 0.5,
        margin_px: 0,
        opacity: 1.0,
        shape: Default::default(),
        border: None,
        shadow: false,
        crop: Default::default(),
    };
    // the pip is the bottom-right 32x18 quarter
    let plain = rs_app::stage::compose(Some(&base), Some(&cam), &layout, false).unwrap();
    assert_eq!((plain.width, plain.height), (64, 36));
    assert_eq!(
        px(&plain, 36, 27),
        [255, 255, 255, 255],
        "camera left half is white"
    );
    assert_eq!(px(&plain, 60, 27), [0, 0, 0, 255]);
    assert_eq!(px(&plain, 4, 4), [0, 0, 0, 255], "source outside the pip");
    let mirrored = rs_app::stage::compose(Some(&base), Some(&cam), &layout, true).unwrap();
    assert_eq!(px(&mirrored, 36, 27), [0, 0, 0, 255]);
    assert_eq!(
        px(&mirrored, 60, 27),
        [255, 255, 255, 255],
        "mirrored: white on the right"
    );
    assert_eq!(cam, orig, "the camera frame itself is never mirrored");
    // only the camera: it fills the stage; nothing at all: no frame
    let only = rs_app::stage::compose(None, Some(&cam), &layout, false).unwrap();
    assert_eq!((only.width, only.height), (32, 18));
    assert!(rs_app::stage::compose(None, None, &layout, false).is_none());
    // original-only hides the camera
    let o = rs_app::stage::compose(Some(&base), Some(&cam), &Layout::OriginalOnly, false).unwrap();
    assert_eq!(px(&o, 36, 27), [0, 0, 0, 255]);
}

/// Review I-3: the preview builds the PiP shadow, border and mask once per layout and
/// picture size, not on every frame (the same loop sends the REC status).
#[test]
fn stage_layers_built_once_per_layout() {
    use rs_export::layout::{Border, Corner, Layout, PipPos, PipShape};
    use rs_media::slot::BgraFrame;
    let base = BgraFrame::new(640, 360, rs_core::time::Ns(0));
    let cam = BgraFrame::new(320, 180, rs_core::time::Ns(0));
    let styled = |width_frac: f32| Layout::Pip {
        pos: PipPos::Corner(Corner::BottomRight),
        width_frac,
        margin_px: 16,
        opacity: 1.0,
        shape: PipShape::Rounded { radius_frac: 0.2 },
        border: Some(Border {
            width_px: 4,
            rgb: [255, 255, 255],
        }),
        shadow: true,
        crop: Default::default(),
    };
    let mut cache = rs_app::stage::Layers::default();
    let first =
        rs_app::stage::compose_with(Some(&base), Some(&cam), &styled(0.3), false, &mut cache).unwrap();
    for _ in 0..5 {
        let again =
            rs_app::stage::compose_with(Some(&base), Some(&cam), &styled(0.3), false, &mut cache).unwrap();
        assert_eq!(again, first, "same picture from the cached layers");
    }
    assert_eq!(cache.builds(), 1);
    // the cached picture equals the uncached one
    assert_eq!(
        rs_app::stage::compose(Some(&base), Some(&cam), &styled(0.3), false).unwrap(),
        first
    );
    // a new layout or picture size builds again
    rs_app::stage::compose_with(Some(&base), Some(&cam), &styled(0.4), false, &mut cache).unwrap();
    assert_eq!(cache.builds(), 2);
    let small = BgraFrame::new(160, 90, rs_core::time::Ns(0));
    rs_app::stage::compose_with(Some(&base), Some(&small), &styled(0.4), false, &mut cache).unwrap();
    assert_eq!(cache.builds(), 3);
}

#[test]
fn test_camera_listed_only_when_enabled() {
    let tmp = tempfile::tempdir().unwrap();
    let st = AppState::new(AppConfig {
        config_dir: tmp.path().join("config"),
        data_dir: tmp.path().join("data"),
        projects_dir: tmp.path().join("projects"),
        events: Arc::new(Events::default()),
        audio: rs_app::state::null_audio(),
        stage: Arc::new(FrameSlot::new()),
        test_devices: false,
    })
    .unwrap();
    let d = devices::devices_list(&st).unwrap();
    assert!(d.cameras.iter().all(|c| c.id != "test"), "{d:?}");
}

#[test]
fn export_subtitles_follow_the_transcript_and_can_be_turned_off() {
    use rs_transcribe::run::{TSegment, Transcript};
    let _m = mic();
    let a = app();
    let p = new_project(&a);
    let sid = record_session(&a, &p);
    drop(_m);
    let dir = Path::new(&p.path);
    // transcript times are on the session clock, from the start of the mic recording
    let mic_start = rs_project::store::load(dir)
        .unwrap()
        .session(dir, uuid::Uuid::parse_str(&sid).unwrap())
        .unwrap()
        .meta()
        .unwrap()
        .mic_start;
    let at = |s: f64| mic_start + rs_core::time::Ns::from_secs_f64(s);
    let t = Transcript {
        language: "en".into(),
        segments: vec![TSegment {
            start: at(0.3),
            end: at(1.2),
            text: " hello there".into(),
            confidence: 0.9,
            words: vec![],
        }],
    };
    std::fs::create_dir_all(dir.join("transcripts")).unwrap();
    std::fs::write(
        dir.join("transcripts").join(format!("{sid}.json")),
        serde_json::to_vec(&t).unwrap(),
    )
    .unwrap();
    let burned = dir.join("subtitles").join(format!("{sid}.srt"));
    let out = a.tmp.path().join("out");
    let run = |kind, subs| {
        let id = export::export_start(&a.st, kind, sid.clone(), out.clone(), subs).unwrap();
        a.ev.wait("job://done", 120.0, |v| v["id"] == id.as_str())
    };
    run(export::ExportKind::Reaction, Some(false));
    assert!(!burned.exists(), "subtitles prepared although turned off");
    run(export::ExportKind::Reaction, None);
    assert!(burned.is_file(), "subtitles not prepared for burning");
    let done = run(
        export::ExportKind::Subtitles {
            format: export::SubFormat::Vtt,
        },
        None,
    );
    let vtt: PathBuf = serde_json::from_value(done["outputs"][0].clone()).unwrap();
    let text = std::fs::read_to_string(&vtt).unwrap();
    assert!(
        text.starts_with("WEBVTT") && text.contains("hello there"),
        "{text}"
    );
}

/// The barcode test camera stamps each frame with its session frame index, so recordings can be
/// checked for sync (Task 8). It exists only with test devices on.
#[test]
fn barcode_test_camera_frames_carry_their_session_time() {
    use rs_testkit::analyze::{Rect, frame_indices};
    let _m = mic();
    let a = app();
    let d = devices::devices_list(&a.st).unwrap();
    assert!(d.cameras.iter().any(|c| c.id == "test-barcode"), "{d:?}");
    let p = new_project(&a);
    player::player_open(&a.st, p.path.clone()).unwrap();
    // as in the app: preview the devices, then record with them
    record::preview_start(
        &a.st,
        record::DeviceArgs {
            camera: Some("test-barcode".into()),
            mic: Some(TEST_MIC.into()),
            gain_db: 0.0,
        },
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(1000));
    record::record_start(
        &a.st,
        record::RecordArgs {
            camera: Some("test-barcode".into()),
            mic: Some(TEST_MIC.into()),
            gain_db: 0.0,
            mirror: false,
        },
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    let sid = record::record_stop(&a.st).unwrap();
    let dir = Path::new(&p.path);
    let sd = rs_project::store::load(dir)
        .unwrap()
        .session(dir, uuid::Uuid::parse_str(&sid).unwrap())
        .unwrap();
    let meta = sd.meta().unwrap();
    assert_eq!((meta.camera.0, meta.camera.1), (640, 360));
    let idx = frame_indices(&sd.camera(), Rect::full(640, 360)).unwrap();
    assert!(idx.len() >= 30, "{} frames", idx.len());
    for (pts, i) in idx.iter().take(45) {
        // file time 0 is camera_start; the barcode is round(session time × 30)
        let t = meta.camera_start.as_secs_f64() + pts;
        assert!(
            (*i as f64 - t * 30.0).abs() <= 1.0,
            "frame at {pts} s: index {i}, session time {t}"
        );
    }
}

#[test]
fn barcode_test_camera_needs_test_devices() {
    let _m = mic();
    let tmp = tempfile::tempdir().unwrap();
    let st = AppState::new(AppConfig {
        config_dir: tmp.path().join("config"),
        data_dir: tmp.path().join("data"),
        projects_dir: tmp.path().join("projects"),
        events: Arc::new(Events::default()),
        audio: rs_app::state::null_audio(),
        stage: Arc::new(FrameSlot::new()),
        test_devices: false,
    })
    .unwrap();
    let e = record::preview_start(
        &st,
        record::DeviceArgs {
            camera: Some("test-barcode".into()),
            mic: Some(TEST_MIC.into()),
            gain_db: 0.0,
        },
    )
    .unwrap_err();
    assert_eq!(e.code, "invalid", "{e:?}");
}

fn devices_args() -> record::RecordArgs {
    record::RecordArgs {
        camera: Some("test".into()),
        mic: Some(TEST_MIC.into()),
        gain_db: 0.0,
        mirror: false,
    }
}

/// Review C1: recording that starts while the video plays at 2× from 2 s must export from there,
/// at 2×, not from frame 0 paused at 1×.
#[test]
fn recording_started_mid_play_journals_the_player_state() {
    use rs_session::timeline::{SegKind, reconstruct};
    let _m = mic();
    let a = app();
    let p = new_project(&a);
    player::player_open(&a.st, p.path.clone()).unwrap();
    player::player_cmd(&a.st, player::PlayerCmd::Seek { to_ms: 2000.0 }).unwrap();
    player::player_cmd(&a.st, player::PlayerCmd::Rate { r: 2.0 }).unwrap();
    player::player_cmd(&a.st, player::PlayerCmd::Play).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    record::record_start(&a.st, devices_args()).unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    let sid = record::record_stop(&a.st).unwrap();
    let sdir = Path::new(&p.path).join("sessions").join(&sid);
    let j = read_journal(&sdir.join("journal.jsonl")).unwrap();
    let meta: Value =
        serde_json::from_str(&std::fs::read_to_string(sdir.join("session.json")).unwrap()).unwrap();
    let dur = rs_core::time::Ns(meta["source_duration"].as_i64().unwrap());
    let tl = reconstruct(&j, dur).unwrap();
    let first_play = tl
        .segments
        .iter()
        .find(|s| matches!(s.kind, SegKind::Play { .. }))
        .unwrap_or_else(|| {
            panic!(
                "no play segment: {:?}",
                j.iter().map(|e| e.ev).collect::<Vec<_>>()
            )
        });
    let SegKind::Play { src_start, rate } = first_play.kind else {
        unreachable!()
    };
    assert_eq!(rate, 2.0, "{:?}", tl.segments);
    assert!(
        src_start.as_secs_f64() >= 2.0,
        "play starts at {src_start:?}: {:?}",
        tl.segments
    );
    // and it starts right away, not after a frozen lead-in
    assert!(first_play.out_start.as_secs_f64() < 0.1, "{:?}", tl.segments);
}

/// Review I3: Stop right after Record (devices not delivering yet) still saves the session.
#[test]
fn stop_right_after_start_keeps_the_session() {
    let _m = mic();
    let a = app();
    let p = new_project(&a);
    player::player_open(&a.st, p.path.clone()).unwrap();
    record::record_start(&a.st, devices_args()).unwrap();
    let sid = record::record_stop(&a.st).unwrap();
    let o = project::project_open(&a.st, p.path.clone()).unwrap();
    assert_eq!(o.sessions, vec![sid.clone()]);
    assert!(
        Path::new(&p.path)
            .join("sessions")
            .join(&sid)
            .join("session.json")
            .is_file()
    );
}

/// Review I7: closing the app while recording stops and saves the session.
#[test]
fn exit_while_recording_saves_the_session() {
    let _m = mic();
    let a = app();
    let p = new_project(&a);
    player::player_open(&a.st, p.path.clone()).unwrap();
    record::record_start(&a.st, devices_args()).unwrap();
    std::thread::sleep(Duration::from_millis(1000));
    let sid = record::stop_for_exit(&a.st).expect("a recording was running");
    let o = project::project_open(&a.st, p.path.clone()).unwrap();
    assert_eq!(o.sessions, vec![sid]);
    assert_eq!(record::stop_for_exit(&a.st), None);
}

/// Review I7: a session left by a crash (journal and partial metadata, no session.json, not in
/// the project) is recovered when the project is opened.
#[test]
fn crashed_session_is_recovered_on_open() {
    let _m = mic();
    let a = app();
    let p = new_project(&a);
    player::player_open(&a.st, p.path.clone()).unwrap();
    record::record_start(&a.st, devices_args()).unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    let sid = record::record_stop(&a.st).unwrap();
    // turn the finished session back into what a crash leaves behind
    let dir = Path::new(&p.path);
    let mut pj = rs_project::store::load(dir).unwrap();
    pj.sessions.clear();
    rs_project::store::save(dir, &pj).unwrap();
    let sdir = dir.join("sessions").join(&sid);
    let meta: Value =
        serde_json::from_str(&std::fs::read_to_string(sdir.join("session.json")).unwrap()).unwrap();
    let partial = serde_json::json!({
        "source": meta["source"], "source_path": meta["source"], "source_duration": meta["source_duration"],
        "camera": meta["camera"], "mic": meta["mic"], "created_unix_s": meta["created_unix_s"],
        "camera_start": meta["camera_start"], "mic_start": meta["mic_start"],
    });
    std::fs::write(sdir.join("session.partial.json"), partial.to_string()).unwrap();
    std::fs::remove_file(sdir.join("session.json")).unwrap();
    let journal = std::fs::read_to_string(sdir.join("journal.jsonl")).unwrap();
    let kept: Vec<&str> = journal.lines().filter(|l| !l.contains("\"Stop\"")).collect();
    std::fs::write(sdir.join("journal.jsonl"), kept.join("\n") + "\n").unwrap();

    let o = project::project_open(&a.st, p.path.clone()).unwrap();
    assert_eq!(o.sessions, vec![sid.clone()]);
    assert!(sdir.join("session.json").is_file());
    let j = read_journal(&sdir.join("journal.jsonl")).unwrap();
    assert!(matches!(j.last().map(|e| e.ev), Some(Event::Stop)));
}

/// The PulseAudio mic of the Linux lab is listed by the real device listing.
#[cfg(target_os = "linux")]
#[test]
fn pulse_mic_is_listed() {
    let _m = pulse_mic();
    let a = app();
    let d = devices::devices_list(&a.st).unwrap();
    assert!(d.mics.iter().any(|m| m.id.contains("rs_test")), "{d:?}");
}

#[test]
fn test_mic_needs_test_devices() {
    let _m = mic();
    let tmp = tempfile::tempdir().unwrap();
    let st = AppState::new(AppConfig {
        config_dir: tmp.path().join("config"),
        data_dir: tmp.path().join("data"),
        projects_dir: tmp.path().join("projects"),
        events: Arc::new(Events::default()),
        audio: rs_app::state::null_audio(),
        stage: Arc::new(FrameSlot::new()),
        test_devices: false,
    })
    .unwrap();
    let d = devices::devices_list(&st).unwrap();
    assert!(
        d.mics.iter().all(|m| m.id != TEST_MIC),
        "test mic listed while off: {d:?}"
    );
    let e = record::preview_start(
        &st,
        record::DeviceArgs {
            camera: Some("test".into()),
            mic: Some(TEST_MIC.into()),
            gain_db: 0.0,
        },
    )
    .unwrap_err();
    assert_eq!(e.code, "invalid", "{e:?}");
    assert!(e.message.contains("RS_TEST_DEVICES"), "{e:?}");
}

/// The first `job://done` or `job://failed` event of `job`.
fn job_end(a: &App, job: &str, secs: f64) -> (String, Value) {
    let end = Instant::now() + Duration::from_secs_f64(secs);
    loop {
        if let Some((n, v)) =
            a.ev.0
                .lock()
                .unwrap()
                .iter()
                .find(|(n, v)| (n == "job://done" || n == "job://failed") && v["id"] == job)
        {
            return (n.clone(), v.clone());
        }
        assert!(Instant::now() < end, "job {job} did not end within {secs} s");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Review Focus 1: accented and non-Latin folder names for the source, the project and the
/// exports.
#[test]
fn unicode_paths_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("José Ñ").join("Vídeos");
    std::fs::create_dir_all(&root).unwrap();
    let ev = Arc::new(Events::default());
    let stage = Arc::new(FrameSlot::new());
    let st = AppState::new(AppConfig {
        config_dir: root.join("config"),
        data_dir: root.join("data"),
        projects_dir: root.join("Proyectos ñandú"),
        events: ev.clone(),
        audio: rs_app::state::null_audio(),
        stage: stage.clone(),
        test_devices: true,
    })
    .unwrap();
    let a = App { st, ev, stage, tmp };
    let src = source(&root);
    let p = project::project_create(&a.st, src, "Reacción 日本".into()).unwrap();
    assert!(Path::new(&p.path).starts_with(&root), "{p:?}");
    let _m = mic();
    let sid = record_session(&a, &p);
    drop(_m);
    let out = root.join("Exportación");
    for kind in [export::ExportKind::Reaction, export::ExportKind::Combined] {
        let job = export::export_start(&a.st, kind, sid.clone(), out.clone(), None).unwrap();
        let (n, v) = job_end(&a, &job, 180.0);
        assert_eq!(n, "job://done", "{v}");
        let outputs: Vec<PathBuf> = serde_json::from_value(v["outputs"].clone()).unwrap();
        for o in &outputs {
            assert!(o.starts_with(&out) && o.is_file(), "{o:?}");
        }
    }
    assert!(out.join("reaction.mp4").is_file() && out.join("combined.mp4").is_file());
}

/// Windows network paths are refused with the same message wherever a path comes in.
#[cfg(windows)]
#[test]
fn network_source_is_refused() {
    use rs_core::paths::NETWORK_PATH_MESSAGE;
    let a = app();
    let unc = PathBuf::from(r"\\server\share\video.mp4");
    for e in [
        project::project_create(&a.st, unc.clone(), "Net".into()).unwrap_err(),
        project::project_open(&a.st, PathBuf::from(r"\\server\share\project")).unwrap_err(),
        project::media_inspect(&a.st, unc.clone()).unwrap_err(),
    ] {
        assert_eq!(e.code, "invalid", "{e:?}");
        assert!(e.message.contains(NETWORK_PATH_MESSAGE), "{e:?}");
    }
    // exports into a network folder are refused too
    let p = new_project(&a);
    let _m = mic();
    let sid = record_session(&a, &p);
    drop(_m);
    let e = export::export_start(
        &a.st,
        export::ExportKind::Reaction,
        sid,
        PathBuf::from(r"\\server\share\out"),
        None,
    )
    .unwrap_err();
    assert_eq!(e.code, "invalid", "{e:?}");
    assert!(e.message.contains(NETWORK_PATH_MESSAGE), "{e:?}");
}

/// Review Focus 5: an export path longer than 260 characters either works or fails cleanly
/// (`invalid` or `io`), never with a panic or a hang.
#[test]
fn export_into_long_path() {
    let a = app();
    let p = new_project(&a);
    let _m = mic();
    let sid = record_session(&a, &p);
    drop(_m);
    let mut out = a.tmp.path().to_path_buf();
    while out.as_os_str().len() < 300 {
        out = out.join("a-rather-long-folder-name-for-exports");
    }
    match export::export_start(&a.st, export::ExportKind::Reaction, sid, out.clone(), None) {
        Ok(job) => {
            let (n, v) = job_end(&a, &job, 180.0);
            if n == "job://done" {
                let outputs: Vec<PathBuf> = serde_json::from_value(v["outputs"].clone()).unwrap();
                assert!(outputs.iter().all(|o| o.is_file()), "{v}");
            } else {
                let code = v["error"]["code"].as_str().unwrap_or_default().to_string();
                assert!(code == "invalid" || code == "io", "{v}");
            }
        }
        Err(e) => assert!(e.code == "invalid" || e.code == "io", "{e:?}"),
    }
}

#[test]
fn layout_presets_persist_and_validate() {
    use rs_export::layout::{Corner, Layout, PipPos};
    let a = app();
    let mut s = settings::settings_get(&a.st).unwrap();
    assert!(s.layout_presets.is_empty());
    s.layout_presets = vec![
        settings::LayoutPreset {
            name: "Round".into(),
            layout: Layout::Pip {
                pos: PipPos::Corner(Corner::TopLeft),
                width_frac: 0.3,
                margin_px: 10,
                opacity: 1.0,
                shape: rs_export::layout::PipShape::Circle,
                border: None,
                shadow: true,
                crop: Default::default(),
            },
        },
        settings::LayoutPreset {
            name: "Split".into(),
            layout: Layout::Split,
        },
    ];
    settings::settings_set(&a.st, s.clone()).unwrap();
    for bad in ["", "Round"] {
        let mut b = s.clone();
        b.layout_presets.push(settings::LayoutPreset {
            name: bad.into(),
            layout: Layout::OriginalOnly,
        });
        assert_eq!(
            settings::settings_set(&a.st, b).unwrap_err().code,
            "invalid",
            "preset name '{bad}' (empty or duplicate)"
        );
    }
    let App { tmp, .. } = a;
    let b = app_in(tmp);
    assert_eq!(
        settings::settings_get(&b.st).unwrap().layout_presets,
        s.layout_presets
    );
}

/// Spec §11: post-recording transcription is the default mode (owner, 2026-12-17).
#[test]
fn settings_default_transcribes_after_recording() {
    let a = app();
    let s = settings::settings_get(&a.st).unwrap();
    assert!(s.auto_transcribe);
    assert_eq!(s.transcribe_model, "base");
    let mut bad = s.clone();
    bad.transcribe_model = "no-such-model".into();
    assert_eq!(settings::settings_set(&a.st, bad).unwrap_err().code, "invalid");
}

/// The commentary language is chosen once, up front: `auto` by default, or a two-letter code.
/// The interface text is 75 % of the system size by default.
#[test]
fn settings_commentary_language_and_text_size() {
    let a = app();
    let s = settings::settings_get(&a.st).unwrap();
    assert_eq!((s.transcribe_language.as_str(), s.ui_scale), ("auto", 75));
    let mut n = s.clone();
    n.transcribe_language = "ca".into();
    n.ui_scale = 100;
    settings::settings_set(&a.st, n.clone()).unwrap();
    for bad_lang in ["catalan", "CA", ""] {
        let mut bad = n.clone();
        bad.transcribe_language = bad_lang.into();
        assert_eq!(settings::settings_set(&a.st, bad).unwrap_err().code, "invalid");
    }
    let mut bad = n.clone();
    bad.ui_scale = 10;
    assert_eq!(settings::settings_set(&a.st, bad).unwrap_err().code, "invalid");
    let App { tmp, .. } = a;
    let b = app_in(tmp);
    assert_eq!(settings::settings_get(&b.st).unwrap(), n);
}

/// With the model missing and downloads not allowed, starting a transcription says so at once
/// (code `model_missing`) instead of failing later inside a job.
#[test]
fn transcribe_start_explains_missing_model() {
    let a = app();
    let mut s = settings::settings_get(&a.st).unwrap();
    s.models_dir = Some(a.tmp.path().join("no-models"));
    s.model_download = false;
    settings::settings_set(&a.st, s).unwrap();
    let p = new_project(&a);
    let sid = record_session(&a, &p);
    let e = export::transcribe_start(&a.st, sid, "base".into(), "auto".into()).unwrap_err();
    assert_eq!(e.code, "model_missing", "{e:?}");
    assert!(e.message.contains("base"), "{}", e.message);
}

/// `auto` is a valid model choice; with nothing installed and downloads off it is explained at
/// once, like a named model that is missing.
#[test]
fn settings_accept_auto_and_auto_without_models_is_model_missing() {
    let a = app();
    let mut s = settings::settings_get(&a.st).unwrap();
    s.transcribe_model = "auto".into();
    s.models_dir = Some(a.tmp.path().join("no-models"));
    s.model_download = false;
    assert_eq!(settings::settings_set(&a.st, s.clone()).unwrap(), s);
    let p = new_project(&a);
    let sid = record_session(&a, &p);
    let e = export::transcribe_start(&a.st, sid, "auto".into(), "auto".into()).unwrap_err();
    assert_eq!(e.code, "model_missing", "{e:?}");
    assert!(
        e.message.contains("no Whisper model is installed"),
        "{}",
        e.message
    );
}

/// The status for Settings reads saved measurements only: with an empty folder nothing is
/// measured, nothing is created, and the smallest model is named without a speed.
#[test]
fn models_status_never_measures() {
    let a = app();
    let dir = a.tmp.path().join("models");
    let mut s = settings::settings_get(&a.st).unwrap();
    s.models_dir = Some(dir.clone());
    settings::settings_set(&a.st, s).unwrap();
    let m = models::models_status(&a.st).unwrap();
    assert_eq!(m.dir, dir);
    assert!(!m.measured_any);
    assert_eq!(m.recommendation.models.len(), 6);
    assert_eq!(m.recommendation.recommended, "tiny");
    assert!(
        m.recommendation
            .models
            .iter()
            .all(|x| !x.installed && x.speed.is_none())
    );
    assert!(!dir.exists());
    // a model file that is there but not measured yet is listed as installed, still unmeasured
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ggml-base.bin"), b"not verified here").unwrap();
    let m = models::models_status(&a.st).unwrap();
    let base = m.recommendation.models.iter().find(|x| x.name == "base").unwrap();
    assert!(base.installed && !base.measured && base.speed.is_none());
    assert!(!dir.join("speed.json").exists());
}

#[test]
fn model_install_unknown_is_invalid() {
    let a = app();
    assert_eq!(
        models::model_install(&a.st, "no-such-model".into())
            .unwrap_err()
            .code,
        "invalid"
    );
}

/// A model removed from the folder while Settings still names it: the usual `model_missing`.
#[test]
fn remove_then_transcribe_is_model_missing() {
    let a = app();
    let dir = a.tmp.path().join("models");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ggml-base.bin"), b"x").unwrap();
    let mut s = settings::settings_get(&a.st).unwrap();
    s.models_dir = Some(dir.clone());
    s.model_download = false;
    settings::settings_set(&a.st, s).unwrap();
    rs_transcribe::models::remove("base", &dir).unwrap();
    let p = new_project(&a);
    let sid = record_session(&a, &p);
    let e = export::transcribe_start(&a.st, sid, "base".into(), "auto".into()).unwrap_err();
    assert_eq!(e.code, "model_missing", "{e:?}");
}

/// New projects go under the projects folder chosen in Settings (owner, 2026-12-17: Windows
/// Controlled folder access blocked the default Videos folder on winarm-laptop).
#[test]
fn project_create_uses_projects_dir_setting() {
    let a = app();
    let mut s = settings::settings_get(&a.st).unwrap();
    let root = a.tmp.path().join("my projects");
    s.projects_dir = Some(root.clone());
    settings::settings_set(&a.st, s).unwrap();
    let p = new_project(&a);
    assert!(p.path.starts_with(&root), "{:?}", p.path);
    let mut rel = settings::settings_get(&a.st).unwrap();
    rel.projects_dir = Some("relative/dir".into());
    assert_eq!(settings::settings_set(&a.st, rel).unwrap_err().code, "invalid");
}

/// A folder the system refuses (Windows Controlled folder access answers "access denied") is
/// reported as `folder_blocked` with the folder, so the UI can explain it; other I/O errors stay `io`.
#[test]
fn permission_denied_maps_to_folder_blocked() {
    let dir = std::path::Path::new("/home/u/Videos/ReactionStudio");
    let e = project::folder_error(dir, std::io::Error::from(std::io::ErrorKind::PermissionDenied));
    assert_eq!(e.code, "folder_blocked");
    assert!(e.message.contains("Videos"), "{}", e.message);
    let e = project::folder_error(dir, std::io::Error::from(std::io::ErrorKind::NotFound));
    assert_eq!(e.code, "io");
}

/// Two exports must never write the same file at once (on linux-laptop a second click on Start
/// export ran two jobs into combined.mp4). A different output may run meanwhile, and the same
/// output again once the first job has ended.
#[test]
fn second_export_to_same_output_is_refused() {
    let _m = mic();
    let a = app();
    let p = new_project(&a);
    let sid = record_session(&a, &p);
    drop(_m);
    let out = a.tmp.path().join("out");
    let start = |k| export::export_start(&a.st, k, sid.clone(), out.clone(), None);
    let job = start(export::ExportKind::Combined).unwrap();
    let e = start(export::ExportKind::Combined).unwrap_err();
    assert_eq!(e.code, "busy", "{e:?}");
    let other = start(export::ExportKind::AudioTracks).unwrap();
    a.ev.wait("job://done", 120.0, |v| v["id"] == job.as_str());
    a.ev.wait("job://done", 120.0, |v| v["id"] == other.as_str());
    let again = start(export::ExportKind::Combined).unwrap();
    a.ev.wait("job://done", 120.0, |v| v["id"] == again.as_str());
}

/// Errors returned to the window and failed jobs are written to `<data_dir>/logs/reactionstudio.log`.
#[test]
fn api_error_is_logged() {
    let a = app();
    let e = rs_app::state::logged(
        &a.st,
        "project_open",
        project::project_open(&a.st, a.tmp.path().join("no-such-project")),
    )
    .unwrap_err();
    let log = std::fs::read_to_string(a.tmp.path().join("data/logs/reactionstudio.log")).unwrap();
    assert!(log.contains("project_open"), "{log}");
    assert!(log.contains(&format!("[{}]", e.code)), "{log}");
    assert_eq!(a.st.log_path(), a.tmp.path().join("data/logs/reactionstudio.log"));
}

#[test]
fn job_failure_is_logged() {
    let _m = mic();
    let a = app();
    let p = new_project(&a);
    let sid = record_session(&a, &p);
    drop(_m);
    let out = a.tmp.path().join("out");
    let job = export::export_start(&a.st, export::ExportKind::Combined, sid, out, None).unwrap();
    export::job_cancel(&a.st, job.clone()).unwrap();
    a.ev.wait("job://failed", 60.0, |v| v["id"] == job.as_str());
    let log = std::fs::read_to_string(a.tmp.path().join("data/logs/reactionstudio.log")).unwrap();
    assert!(log.contains(&job) && log.contains("[cancelled]"), "{log}");
}

/// The preview draws the PiP as the export does (linux-laptop, 2026-12-17: the preview showed a plain
/// rectangle while the export had the shape, border and shadow).
mod stage_pip_style {
    use super::px;
    use rs_export::layout::{Border, Corner, Geometry, Layout, PipPlan, PipPos, PipShape, pip_plan};
    use rs_media::slot::BgraFrame;

    const GREY: [u8; 4] = [128, 128, 128, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];

    fn frame(w: u32, h: u32, bgra: [u8; 4]) -> BgraFrame {
        let mut f = BgraFrame::new(w, h, rs_core::time::Ns(0));
        for y in 0..h as usize {
            for x in 0..w as usize {
                let i = y * f.stride + x * 4;
                f.data[i..i + 4].copy_from_slice(&bgra);
            }
        }
        f
    }

    fn pip(shape: PipShape, border: Option<Border>, shadow: bool) -> Layout {
        Layout::Pip {
            pos: PipPos::Corner(Corner::BottomRight),
            width_frac: 0.25,
            margin_px: 24,
            opacity: 1.0,
            shape,
            border,
            shadow,
            crop: Default::default(),
        }
    }

    fn draw(l: &Layout) -> (BgraFrame, PipPlan) {
        let (src, cam) = (frame(320, 180, GREY), frame(160, 90, GREEN));
        let plan = pip_plan(
            l,
            &Geometry {
                out: (320, 180),
                src: (320, 180),
                cam: (160, 90),
            },
        )
        .unwrap();
        (
            rs_app::stage::compose(Some(&src), Some(&cam), l, false).unwrap(),
            plan,
        )
    }

    #[test]
    fn stage_circle_masks_corners() {
        let (out, plan) = draw(&pip(PipShape::Circle, None, false));
        let (x, y, w, h) = plan.pip;
        assert_eq!(
            px(&out, x, y),
            GREY,
            "the corner of a circle PiP shows the source"
        );
        assert_eq!(
            px(&out, x + w / 2, y + h / 2),
            GREEN,
            "the centre shows the camera"
        );
    }

    #[test]
    fn stage_draws_border() {
        let border = Border {
            width_px: 4,
            rgb: [255, 0, 0],
        };
        let (out, plan) = draw(&pip(PipShape::Rect, Some(border), false));
        let (ox, oy, _, oh) = plan.border.unwrap().outer;
        assert_eq!(
            px(&out, ox as u32 + 1, oy as u32 + oh / 2),
            [0, 0, 255, 255],
            "red ring (BGRA)"
        );
        let (x, y, w, h) = plan.pip;
        assert_eq!(px(&out, x + w / 2, y + h / 2), GREEN);
    }

    #[test]
    fn stage_draws_shadow() {
        let (out, plan) = draw(&pip(PipShape::Rect, None, true));
        let ((ox, oy, ow, oh), _) = plan.outer();
        let p = px(&out, (ox + ow as i32 + 2) as u32, (oy + oh as i32 + 2) as u32);
        assert!(
            p[..3].iter().all(|&c| c < 128),
            "below-right of the PiP is darker: {p:?}"
        );
        assert_eq!(px(&out, 4, 4), GREY, "far from the PiP the source is untouched");
    }
}

// ---------------------------------------------------------------- Plan 5: Listen to the mix

#[test]
fn mix_preview_plays_and_stops() {
    let _m = mic();
    let a = app();
    let p = new_project(&a);
    let id = record_session(&a, &p);
    player::player_cmd(&a.st, player::PlayerCmd::Play).unwrap();
    let d = mixpreview::mix_preview(&a.st, id.clone(), 0.0, mixpreview::PreviewPart::Mixed).unwrap();
    assert!(d.len_ms > 500.0, "{d:?}");
    assert!(d.levels.iter().all(|l| l.is_finite()), "{d:?}");
    // the player was paused for it
    assert!(!player::player_state(&a.st).unwrap().playing);
    mixpreview::mix_preview_stop(&a.st).unwrap();
    // past the end is refused
    assert_eq!(
        mixpreview::mix_preview(&a.st, id, 1e9, mixpreview::PreviewPart::Original)
            .unwrap_err()
            .code,
        "invalid"
    );
}

#[test]
fn mix_preview_refused_while_recording() {
    let _m = mic();
    let a = app();
    let p = new_project(&a);
    let id = record_session(&a, &p);
    record::record_start(
        &a.st,
        record::RecordArgs {
            camera: Some("test".into()),
            mic: Some(TEST_MIC.into()),
            gain_db: 0.0,
            mirror: false,
        },
    )
    .unwrap();
    let e = mixpreview::mix_preview(&a.st, id, 0.0, mixpreview::PreviewPart::Mixed).unwrap_err();
    assert_eq!(e.code, "busy");
    record::record_cancel(&a.st).unwrap();
}

#[test]
fn mix_preview_without_session() {
    let a = app();
    let p = new_project(&a);
    project::project_open(&a.st, p.path.clone()).unwrap();
    let e = mixpreview::mix_preview(
        &a.st,
        uuid::Uuid::new_v4().to_string(),
        0.0,
        mixpreview::PreviewPart::Mixed,
    )
    .unwrap_err();
    assert_eq!(e.code, "invalid");
}

/// The player's own output (opened with the project) stays; count only what Listen adds.
fn outputs_after_stop(a: &App, open: &AtomicUsize, base: usize) -> usize {
    mixpreview::mix_preview_stop(&a.st).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    open.load(Ordering::SeqCst) - base
}

#[test]
fn overlapping_listens_leave_nothing_playing_after_stop() {
    // two quick changes while listening start two renders at once (review I1)
    let _m = mic();
    let (a, open) = app_counting();
    let p = new_project(&a);
    let id = record_session(&a, &p);
    let base = open.load(Ordering::SeqCst);
    std::thread::scope(|s| {
        let t: Vec<_> = (0..2)
            .map(|_| {
                s.spawn(|| mixpreview::mix_preview(&a.st, id.clone(), 0.0, mixpreview::PreviewPart::Mixed))
            })
            .collect();
        for h in t {
            let _ = h.join().unwrap();
        }
    });
    assert_eq!(
        outputs_after_stop(&a, &open, base),
        0,
        "a Listen kept playing after Stop"
    );
}

#[test]
fn stop_during_render_plays_nothing() {
    let _m = mic();
    let (a, open) = app_counting();
    let p = new_project(&a);
    let id = record_session(&a, &p);
    let base = open.load(Ordering::SeqCst);
    std::thread::scope(|s| {
        let h = s.spawn(|| mixpreview::mix_preview(&a.st, id.clone(), 0.0, mixpreview::PreviewPart::Mixed));
        std::thread::sleep(Duration::from_millis(50));
        mixpreview::mix_preview_stop(&a.st).unwrap();
        let _ = h.join().unwrap();
    });
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(open.load(Ordering::SeqCst) - base, 0, "Listen played after Stop");
}
