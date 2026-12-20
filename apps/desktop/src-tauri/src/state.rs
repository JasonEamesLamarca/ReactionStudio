//! Everything the commands work on. No Tauri types here: the app wires `AppState` into Tauri in
//! `lib.rs`, and the tests drive it directly.
use crate::commands::record::Preview;
use crate::commands::settings::Settings;
use crate::jobs::Jobs;
use crate::stage;
use rs_core::Error;
use rs_media::slot::{BgraFrame, FrameSlot};
use rs_player::{AudioOutput, NullOutput, Player};
use rs_project::format::Project;
use rs_session::clock::{Clock, MonotonicClock};
use rs_session::live::{LiveSession, LiveState};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Error returned to the UI. `code` is one of invalid, io, processing, cancelled, busy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiError {
    pub code: String,
    pub message: String,
}

pub type ApiResult<T> = std::result::Result<T, ApiError>;

impl ApiError {
    pub fn new(code: &str, message: impl Into<String>) -> ApiError {
        ApiError {
            code: code.into(),
            message: message.into(),
        }
    }
    pub fn invalid(message: impl Into<String>) -> ApiError {
        ApiError::new("invalid", message)
    }
    pub fn busy(message: impl Into<String>) -> ApiError {
        ApiError::new("busy", message)
    }
    /// The same error with `what: ` in front of its message.
    pub fn prefixed(mut self, what: &str) -> ApiError {
        self.message = format!("{what}: {}", self.message);
        self
    }
}

impl From<Error> for ApiError {
    fn from(e: Error) -> ApiError {
        let code = match &e {
            Error::InvalidInput(_) | Error::Unsupported(_) => "invalid",
            Error::Io(_) => "io",
            Error::Media(_) => "processing",
            Error::Cancelled => "cancelled",
        };
        ApiError::new(code, e.to_string())
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> ApiError {
        Error::Io(e).into()
    }
}

/// Where events for the UI go (Tauri's `emit` in the app).
pub trait EventSink: Send + Sync {
    fn emit(&self, name: &str, payload: Value);
}

/// Opens the audio output for a new player.
pub type AudioFactory = Arc<dyn Fn(Arc<dyn Clock>) -> rs_core::Result<Box<dyn AudioOutput>> + Send + Sync>;

/// Silent output paced by the clock (headless use and tests).
pub fn null_audio() -> AudioFactory {
    Arc::new(|clock| Ok(Box::new(NullOutput::new(48_000, 2, clock)) as Box<dyn AudioOutput>))
}

pub struct AppConfig {
    /// `settings.json` lives here.
    pub config_dir: PathBuf,
    /// The project index (`index.sqlite`) lives here; the CLI uses the same one.
    pub data_dir: PathBuf,
    /// New projects are created in a folder named after them under this directory.
    pub projects_dir: PathBuf,
    pub events: Arc<dyn EventSink>,
    pub audio: AudioFactory,
    /// Composed stage frames (source + camera preview) are put here for the native surface.
    pub stage: Arc<FrameSlot>,
    /// List the test-pattern camera (id `test`) among the cameras (`RS_TEST_DEVICES=1`).
    pub test_devices: bool,
}

pub(crate) struct OpenProject {
    pub dir: PathBuf,
    pub p: Project,
}

pub(crate) struct Recording {
    pub id: Uuid,
    pub dir: PathBuf,
}

pub(crate) struct Inner {
    pub cfg: AppConfig,
    pub clock: Arc<dyn Clock>,
    pub settings: Mutex<Settings>,
    pub project: Mutex<Option<OpenProject>>,
    pub player: Mutex<Option<Player>>,
    /// The session being recorded; the player's listener forwards its events here.
    pub live: Arc<Mutex<Option<Arc<LiveSession>>>>,
    pub rec: Mutex<Option<Recording>>,
    /// Held while a recording starts or stops.
    pub rec_op: Mutex<()>,
    pub preview: Mutex<Option<Preview>>,
    /// The mixer's Listen playback (spec §9 live preview).
    pub mix_preview: Mutex<crate::commands::mixpreview::Listen>,
    /// Camera preview frames (while previewing or recording).
    pub cam_slot: Mutex<Option<Arc<FrameSlot>>>,
    pub mirror: AtomicBool,
    pub jobs: Jobs,
    /// The app log (none if its folder could not be made; the app works on without it).
    pub log: Option<Arc<crate::applog::Log>>,
    pub log_path: PathBuf,
    /// Output files an export job is writing now (one job per file).
    pub exporting: Arc<Mutex<std::collections::HashSet<PathBuf>>>,
    pub stop: AtomicBool,
}

pub struct AppState {
    pub(crate) inner: Arc<Inner>,
    ticker: Option<JoinHandle<()>>,
}

/// Write an error a command returns to the window into the app log, and pass the result on.
pub fn logged<T>(st: &AppState, command: &str, r: ApiResult<T>) -> ApiResult<T> {
    if let (Err(e), Some(log)) = (&r, &st.inner.log) {
        log.write("error", &format!("{command}: [{}] {}", e.code, e.message));
    }
    r
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl AppState {
    /// Where the app log is written.
    pub fn log_path(&self) -> PathBuf {
        self.inner.log_path.clone()
    }

    pub fn new(cfg: AppConfig) -> rs_core::Result<AppState> {
        std::fs::create_dir_all(&cfg.config_dir)?;
        let settings = crate::commands::settings::load(&cfg.config_dir);
        let log_dir = cfg.data_dir.join("logs");
        let log = crate::applog::Log::open(&log_dir).ok().map(Arc::new);
        let jobs = Jobs::new(cfg.events.clone(), 2, log.clone());
        let inner = Arc::new(Inner {
            cfg,
            clock: Arc::new(MonotonicClock::new()),
            settings: Mutex::new(settings),
            project: Mutex::new(None),
            player: Mutex::new(None),
            live: Arc::new(Mutex::new(None)),
            rec: Mutex::new(None),
            rec_op: Mutex::new(()),
            preview: Mutex::new(None),
            mix_preview: Mutex::new(Default::default()),
            cam_slot: Mutex::new(None),
            mirror: AtomicBool::new(false),
            jobs,
            log,
            log_path: log_dir.join("reactionstudio.log"),
            exporting: Arc::new(Mutex::new(std::collections::HashSet::new())),
            stop: AtomicBool::new(false),
        });
        let i = inner.clone();
        let ticker = std::thread::Builder::new()
            .name("rs-app-ticker".into())
            .spawn(move || ticker(&i))?;
        Ok(AppState {
            inner,
            ticker: Some(ticker),
        })
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.ticker.take() {
            let _ = t.join();
        }
        // a recording still running is finalized (stopped and kept) when its session drops
        if let Some(l) = lock(&self.inner.live).take() {
            let _ = l.stop();
        }
        crate::commands::record::stop_preview(&self.inner);
        self.inner.jobs.shutdown();
    }
}

/// Status of the recording as the UI sees it.
pub(crate) fn record_status(inner: &Inner) -> Option<Value> {
    let live = lock(&inner.live).clone();
    if let Some(l) = live {
        let s = l.status();
        let (state, error) = match &s.state {
            LiveState::Recording if !s.started => ("starting", None),
            LiveState::Recording => ("recording", None),
            LiveState::Paused => ("paused", None),
            LiveState::Stopped => ("stopped", None),
            LiveState::Failed(m) => ("failed", Some(m.clone())),
        };
        return Some(serde_json::json!({
            "state": state, "error": error, "elapsed_ms": s.elapsed.as_secs_f64() * 1000.0,
            "camera_frames": s.camera_frames, "dropped_frames": s.dropped_frames,
            "mic_peak_db": s.mic_peak_db, "mic_clipped": s.mic_clipped, "free_bytes": s.free_bytes,
            "camera_ok": s.camera_ok, "mic_ok": s.mic_ok,
        }));
    }
    let pv = lock(&inner.preview);
    pv.as_ref().map(|p| {
        let (camera_ok, mic_ok) = p.health();
        serde_json::json!({
            "state": "previewing", "error": p.error(), "elapsed_ms": 0.0, "camera_frames": 0,
            "dropped_frames": 0, "mic_peak_db": p.peak_db(), "mic_clipped": p.clipped(), "free_bytes": 0,
            "camera_ok": camera_ok, "mic_ok": mic_ok,
        })
    })
}

/// Composes the stage about 60 times a second and sends state events at most 10 times a second.
fn ticker(inner: &Inner) {
    let mut last_src: Option<BgraFrame> = None;
    let mut last_cam: Option<BgraFrame> = None;
    let mut layers = stage::Layers::default();
    let mut last_player = Value::Null;
    let mut last_rec = Value::Null;
    let mut next_event = Instant::now();
    while !inner.stop.load(Ordering::Relaxed) {
        let mut dirty = false;
        let player_slot = lock(&inner.player).as_ref().map(|p| p.slot());
        match player_slot {
            Some(s) => {
                if let Some(f) = s.take_latest() {
                    last_src = Some(f);
                    dirty = true;
                }
            }
            None => {
                dirty |= last_src.take().is_some();
            }
        }
        let cam = lock(&inner.cam_slot).clone();
        match cam {
            Some(s) => {
                if let Some(f) = s.take_latest() {
                    last_cam = Some(f);
                    dirty = true;
                }
            }
            None => {
                dirty |= last_cam.take().is_some();
            }
        }
        if dirty {
            let layout = lock(&inner.project)
                .as_ref()
                .map(|o| o.p.export.layout)
                .unwrap_or_default();
            let mirror = inner.mirror.load(Ordering::Relaxed);
            if let Some(f) =
                stage::compose_with(last_src.as_ref(), last_cam.as_ref(), &layout, mirror, &mut layers)
            {
                inner.cfg.stage.put(f);
            }
        }
        if Instant::now() >= next_event {
            next_event = Instant::now() + Duration::from_millis(100);
            if let Some(v) = crate::commands::player::state_json(inner)
                && v != last_player
            {
                inner.cfg.events.emit("player://state", v.clone());
                last_player = v;
            }
            if let Some(v) = record_status(inner)
                && v != last_rec
            {
                inner.cfg.events.emit("record://status", v.clone());
                last_rec = v;
            }
        }
        std::thread::sleep(Duration::from_millis(16));
    }
}
