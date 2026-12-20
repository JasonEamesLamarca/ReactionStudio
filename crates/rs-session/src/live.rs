//! A live recording: real captures, user events journaled on the session clock as they happen.
//!
//! Threads: a producer per capture (camera frames go to the writer through a bounded channel of 8
//! and are dropped and counted when the writer is behind; microphone chunks block on a channel of
//! 32), the two writers from `record`, a hash of the source, and a supervisor that checks free
//! space every 250 ms. A capture that fails marks the session `Failed` and its file is closed
//! cleanly; the other keeps recording until `stop`. Low disk stops the whole session.
//!
//! Crash safety: the journal is synced per entry, Matroska clusters close every second, and
//! `session.partial.json` holds what `recover` needs (the captures' first session times).
use crate::capture::{AudioCapture, AudioFormat, CapturedAudio, CapturedFrame, VideoCapture, VideoFormat};
use crate::clock::Clock;
use crate::journal::{Entry, Event, JournalWriter};
use crate::record::{
    CameraWriter, SessionDir, SessionMeta, joined, sha256_file, unix_now, write_meta, write_mic,
};
use rs_core::time::Ns;
use rs_core::{Error, Result};
use rs_media::{MediaSource, probe};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{TrySendError, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

const MIB: u64 = 1024 * 1024;
pub(crate) const PARTIAL: &str = "session.partial.json";

type FreeSpace = Box<dyn Fn(&Path) -> Result<u64> + Send + Sync>;

pub struct LiveOptions {
    /// The session stops itself when free space drops below this (default 500 MiB).
    pub min_free_bytes: u64,
    /// Free bytes on the volume holding the session (default: statvfs).
    pub free_space: FreeSpace,
}

impl Default for LiveOptions {
    fn default() -> Self {
        LiveOptions {
            min_free_bytes: 500 * MIB,
            free_space: Box::new(free_bytes),
        }
    }
}

pub use rs_core::sys::free_bytes;

#[derive(Debug, Clone, PartialEq)]
pub enum LiveState {
    Recording,
    Paused,
    Stopped,
    /// The first failure, e.g. "camera: …", "microphone: …", "disk space low: …".
    Failed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiveStatus {
    pub state: LiveState,
    /// Recorded time so far (session pauses excluded).
    pub elapsed: Ns,
    pub camera_frames: u64,
    /// Camera frames lost because the encoder fell behind.
    pub dropped_frames: u64,
    pub mic_peak_db: f32,
    /// Microphone samples at full scale so far (spec §9 clipping detection).
    pub mic_clipped: u64,
    pub free_bytes: u64,
    pub camera_ok: bool,
    pub mic_ok: bool,
    /// Both devices have delivered their first frame / audio (before that the UI says
    /// "starting": nothing usable is being recorded yet).
    pub started: bool,
}

/// How long `stop` waits for a device that has not delivered anything yet.
const START_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// What `recover` needs when `session.json` was never written.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Partial {
    pub source: String,
    pub source_path: Option<PathBuf>,
    pub source_duration: Ns,
    pub camera: (u32, u32, u32, u32),
    pub mic: (u32, u16),
    pub created_unix_s: u64,
    pub camera_start: Option<Ns>,
    pub mic_start: Option<Ns>,
}

impl Partial {
    pub(crate) fn meta(&self, sha: Option<String>) -> Result<SessionMeta> {
        Ok(SessionMeta {
            version: 1,
            source: self.source.clone(),
            source_sha256: sha,
            source_duration: self.source_duration,
            camera_start: self
                .camera_start
                .ok_or_else(|| Error::Media("camera produced no frames".into()))?,
            mic_start: self
                .mic_start
                .ok_or_else(|| Error::Media("microphone produced no audio".into()))?,
            camera: self.camera,
            mic: self.mic,
            created_unix_s: self.created_unix_s,
        })
    }

    fn save(&self, dir: &Path) -> Result<()> {
        let tmp = dir.join("session.partial.json.tmp");
        std::fs::write(
            &tmp,
            serde_json::to_vec_pretty(self).map_err(|e| Error::Media(e.to_string()))?,
        )?;
        std::fs::rename(&tmp, dir.join(PARTIAL))?;
        Ok(())
    }
}

struct Work {
    vprod: JoinHandle<()>,
    aprod: JoinHandle<()>,
    vw: JoinHandle<Result<Option<Ns>>>,
    aw: JoinHandle<Result<Option<Ns>>>,
    hash: JoinHandle<Result<Option<String>>>,
}

#[derive(Default)]
struct Fin {
    work: Option<Work>,
    result: Option<std::result::Result<SessionDir, String>>,
}

struct Shared {
    sd: SessionDir,
    clock: Arc<dyn Clock>,
    started: Ns,
    journal: Mutex<Option<JournalWriter>>,
    /// Session pauses: (from, until); `None` while still paused.
    pauses: Mutex<Vec<(Ns, Option<Ns>)>>,
    state: Mutex<LiveState>,
    stopped_at: Mutex<Option<Ns>>,
    stop: AtomicBool,
    camera_frames: AtomicU64,
    dropped: AtomicU64,
    mic_peak: AtomicU32,
    mic_clipped: AtomicU64,
    free: AtomicU64,
    camera_ok: AtomicBool,
    mic_ok: AtomicBool,
    partial: Mutex<Partial>,
    fin: Mutex<Fin>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    fn is_paused(&self, t: Ns) -> bool {
        lock(&self.pauses)
            .iter()
            .any(|&(a, b)| a <= t && b.is_none_or(|b| t < b))
    }

    /// Record the first failure (later ones are consequences).
    fn fail(&self, msg: String) {
        let mut st = lock(&self.state);
        if !matches!(*st, LiveState::Failed(_)) {
            *st = LiveState::Failed(msg);
        }
    }

    fn first(&self, camera: bool, t: Ns) {
        let mut p = lock(&self.partial);
        if camera {
            p.camera_start = Some(t);
        } else {
            p.mic_start = Some(t);
        }
        if let Err(e) = p.save(&self.sd.root) {
            drop(p);
            self.fail(format!("disk: cannot write {PARTIAL}: {e}"));
        }
    }

    /// Stop capturing, append `Stop`, close the files and write `session.json`. Runs once; later
    /// calls return the first result.
    fn finalize(&self, write_meta_file: bool) -> Result<SessionDir> {
        let mut fin = lock(&self.fin);
        if let Some(r) = &fin.result {
            return r.clone().map_err(Error::Media);
        }
        self.stop.store(true, Ordering::SeqCst);
        let mut journal_err = None;
        {
            let mut j = lock(&self.journal);
            let t = self.clock.now();
            if let Some(mut jw) = j.take() {
                let mut p = lock(&self.pauses);
                if let Some(last) = p.last_mut()
                    && last.1.is_none()
                {
                    last.1 = Some(t);
                }
                if let Err(e) = jw.append(&Entry { t, ev: Event::Stop }) {
                    journal_err = Some(format!("journal: {e}"));
                }
            }
            *lock(&self.stopped_at) = Some(t);
        }
        {
            let mut st = lock(&self.state);
            if matches!(*st, LiveState::Recording | LiveState::Paused) {
                *st = LiveState::Stopped;
            }
        }
        let r = (|| -> Result<SessionDir> {
            let w = fin
                .work
                .take()
                .ok_or_else(|| Error::Media("session already finalized".into()))?;
            let _ = w.vprod.join();
            let _ = w.aprod.join();
            let v = joined(w.vw.join());
            let a = joined(w.aw.join());
            let sha = joined(w.hash.join());
            if let Some(e) = journal_err {
                return Err(Error::Media(e));
            }
            v?;
            a?;
            if write_meta_file {
                let meta = lock(&self.partial).meta(sha?)?;
                write_meta(&self.sd, &meta)?;
                let _ = std::fs::remove_file(self.sd.root.join(PARTIAL));
            }
            Ok(self.sd.clone())
        })();
        if let Err(e) = &r {
            self.fail(format!("finalize: {e}"));
        }
        fin.result = Some(r.as_ref().map(|s| s.clone()).map_err(|e| e.to_string()));
        r
    }
}

pub struct LiveSession {
    sh: Arc<Shared>,
}

/// Samples of an s16 chunk at full scale (|x| ≥ 0.999, rs_audio's clipping level).
fn clipped(c: &CapturedAudio) -> u64 {
    let n = c.frame.samples() * c.frame.channels() as usize;
    let d = c.frame.data(0);
    let limit = (0.999 * 32768.0) as u32;
    d[..(n * 2).min(d.len())]
        .as_chunks::<2>()
        .0
        .iter()
        .filter(|b| (i16::from_ne_bytes(**b) as i32).unsigned_abs() >= limit)
        .count() as u64
}

fn peak_db(c: &CapturedAudio) -> f32 {
    let n = c.frame.samples() * c.frame.channels() as usize;
    let d = c.frame.data(0);
    let peak = d[..(n * 2).min(d.len())]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| (i16::from_ne_bytes(*b) as i32).unsigned_abs())
        .max()
        .unwrap_or(0);
    if peak == 0 {
        -120.0
    } else {
        (20.0 * (peak as f32 / 32768.0).log10()).max(-120.0)
    }
}

impl LiveSession {
    /// Start recording into `dir` (created; must not already hold a session). Refuses to start
    /// when free space is already below `opts.min_free_bytes`.
    pub fn start(
        dir: &Path,
        source: &MediaSource,
        mut camera: Box<dyn VideoCapture>,
        mut mic: Box<dyn AudioCapture>,
        clock: Arc<dyn Clock>,
        opts: LiveOptions,
    ) -> Result<LiveSession> {
        let info = probe(source)?;
        let source_duration = info
            .duration
            .ok_or_else(|| Error::Media("source has no known duration".into()))?;
        std::fs::create_dir_all(dir)?;
        let sd = SessionDir {
            root: dir.to_path_buf(),
        };
        if sd.journal().exists() {
            return Err(Error::InvalidInput(format!(
                "{} already holds a session",
                dir.display()
            )));
        }
        let free = (opts.free_space)(dir)?;
        if free < opts.min_free_bytes {
            return Err(Error::Io(std::io::Error::new(
                std::io::ErrorKind::StorageFull,
                format!(
                    "disk space low: {} MiB free, {} MiB needed",
                    free / MIB,
                    opts.min_free_bytes / MIB
                ),
            )));
        }
        let (vfmt, afmt): (VideoFormat, AudioFormat) = (camera.format(), mic.format());
        let (src_name, src_path) = match source {
            MediaSource::File(p) => (p.display().to_string(), Some(p.clone())),
            MediaSource::Url(u) => (u.to_string(), None),
        };
        let partial = Partial {
            source: src_name,
            source_path: src_path.clone(),
            source_duration,
            camera: (vfmt.width, vfmt.height, vfmt.fps.0, vfmt.fps.1),
            mic: (afmt.rate, afmt.channels),
            created_unix_s: unix_now(),
            camera_start: None,
            mic_start: None,
        };
        partial.save(dir)?;
        // ready before the camera is read: see CameraWriter
        let cam_writer = CameraWriter::open(&sd.camera(), vfmt).inspect_err(|_| {
            let _ = std::fs::remove_file(sd.camera());
            let _ = std::fs::remove_file(dir.join(PARTIAL));
        })?;
        let mut jw = JournalWriter::create(&sd.journal())?;
        let started = clock.now();
        jw.append(&Entry {
            t: started,
            ev: Event::SessionStart,
        })?;

        let sh = Arc::new(Shared {
            sd: sd.clone(),
            clock,
            started,
            journal: Mutex::new(Some(jw)),
            pauses: Mutex::new(Vec::new()),
            state: Mutex::new(LiveState::Recording),
            stopped_at: Mutex::new(None),
            stop: AtomicBool::new(false),
            camera_frames: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            mic_peak: AtomicU32::new((-120f32).to_bits()),
            mic_clipped: AtomicU64::new(0),
            free: AtomicU64::new(free),
            camera_ok: AtomicBool::new(true),
            mic_ok: AtomicBool::new(true),
            partial: Mutex::new(partial),
            fin: Mutex::new(Fin::default()),
        });

        // one second of frames: a camera may hand out a backlog at the start, and the writer
        // can stall briefly (disk, antivirus); at 1080p that is at most ~90 MiB while backed up
        let depth = (vfmt.fps.0 / vfmt.fps.1.max(1)).clamp(8, 60) as usize;
        let (vtx, vrx) = sync_channel::<CapturedFrame>(depth);
        let (atx, arx) = sync_channel::<CapturedAudio>(32);
        let s = sh.clone();
        let vprod = std::thread::Builder::new()
            .name("rs-live-camera".into())
            .spawn(move || {
                while !s.stop.load(Ordering::SeqCst) {
                    match camera.next_frame() {
                        Ok(Some(f)) => {
                            // a frame that arrives after the stop belongs to no session
                            if s.stop.load(Ordering::SeqCst) {
                                break;
                            }
                            if s.is_paused(f.t) {
                                continue;
                            }
                            s.camera_frames.fetch_add(1, Ordering::Relaxed);
                            match vtx.try_send(f) {
                                Ok(()) => {}
                                Err(TrySendError::Full(_)) => {
                                    s.dropped.fetch_add(1, Ordering::Relaxed);
                                }
                                Err(TrySendError::Disconnected(_)) => break,
                            }
                        }
                        Ok(None) => break,
                        Err(e) => {
                            s.camera_ok.store(false, Ordering::SeqCst);
                            s.fail(format!("camera: {e}"));
                            break;
                        }
                    }
                }
            })
            .map_err(Error::Io)?;
        let s = sh.clone();
        let aprod = std::thread::Builder::new()
            .name("rs-live-mic".into())
            .spawn(move || {
                while !s.stop.load(Ordering::SeqCst) {
                    match mic.next_chunk() {
                        Ok(Some(c)) => {
                            if s.stop.load(Ordering::SeqCst) {
                                break;
                            }
                            s.mic_peak.store(peak_db(&c).to_bits(), Ordering::Relaxed);
                            s.mic_clipped.fetch_add(clipped(&c), Ordering::Relaxed);
                            if s.is_paused(c.t) {
                                continue;
                            }
                            if atx.send(c).is_err() {
                                break;
                            }
                        }
                        Ok(None) => break,
                        Err(e) => {
                            s.mic_ok.store(false, Ordering::SeqCst);
                            s.fail(format!("microphone: {e}"));
                            break;
                        }
                    }
                }
            })
            .map_err(Error::Io)?;
        let (s, path) = (sh.clone(), sd.camera());
        let vw = std::thread::Builder::new()
            .name("rs-live-camera-writer".into())
            .spawn(move || {
                let r = cam_writer.run(vrx, &mut |t| s.first(true, t));
                if let Err(e) = &r {
                    s.camera_ok.store(false, Ordering::SeqCst);
                    s.fail(format!("camera: writing {}: {e}", path.display()));
                }
                r
            })
            .map_err(Error::Io)?;
        let (s, path) = (sh.clone(), sd.mic());
        let aw = std::thread::Builder::new()
            .name("rs-live-mic-writer".into())
            .spawn(move || {
                let r = write_mic(arx, &path, afmt, &mut |t| s.first(false, t));
                if let Err(e) = &r {
                    s.mic_ok.store(false, Ordering::SeqCst);
                    s.fail(format!("microphone: writing {}: {e}", path.display()));
                }
                r
            })
            .map_err(Error::Io)?;
        let hash = std::thread::Builder::new()
            .name("rs-live-hash".into())
            .spawn(move || src_path.as_deref().map(sha256_file).transpose())
            .map_err(Error::Io)?;
        lock(&sh.fin).work = Some(Work {
            vprod,
            aprod,
            vw,
            aw,
            hash,
        });

        let s = sh.clone();
        std::thread::Builder::new()
            .name("rs-live-supervisor".into())
            .spawn(move || {
                'outer: loop {
                    for _ in 0..10 {
                        if s.stop.load(Ordering::SeqCst) {
                            break 'outer;
                        }
                        std::thread::sleep(Duration::from_millis(25));
                    }
                    if let Ok(b) = (opts.free_space)(&s.sd.root) {
                        s.free.store(b, Ordering::Relaxed);
                        if b < opts.min_free_bytes {
                            s.fail(format!(
                                "disk space low: {} MiB free, {} MiB needed; recording stopped",
                                b / MIB,
                                opts.min_free_bytes / MIB
                            ));
                            let _ = s.finalize(true);
                            break;
                        }
                    }
                }
            })
            .map_err(Error::Io)?;
        Ok(LiveSession { sh })
    }

    /// When the session started (session clock): the timeline begins paused at 0, 1×, here.
    pub fn started_at(&self) -> Ns {
        self.sh.started
    }

    /// Journal where the player already was when the session started (rate, seek, play), stamped
    /// with the start time so that no captured frame precedes them. Call it right after `start`,
    /// before any other event.
    pub fn journal_at_start(&self, evs: &[Event]) -> Result<()> {
        if let Some(ev) = evs.iter().find(|e| {
            matches!(
                e,
                Event::SessionStart | Event::Stop | Event::SessionPause | Event::SessionResume
            )
        }) {
            return Err(Error::InvalidInput(format!(
                "{ev:?} is recorded by the session itself"
            )));
        }
        let mut j = lock(&self.sh.journal);
        let jw = j
            .as_mut()
            .ok_or_else(|| Error::InvalidInput("the session has stopped".into()))?;
        for &ev in evs {
            jw.append(&Entry {
                t: self.sh.started,
                ev,
            })?;
        }
        Ok(())
    }

    /// Journal a player event now (session clock). Session markers have their own methods.
    pub fn event(&self, ev: Event) -> Result<()> {
        if matches!(
            ev,
            Event::SessionStart | Event::Stop | Event::SessionPause | Event::SessionResume
        ) {
            return Err(Error::InvalidInput(format!(
                "{ev:?} is recorded by the session itself"
            )));
        }
        let mut j = lock(&self.sh.journal);
        let jw = j
            .as_mut()
            .ok_or_else(|| Error::InvalidInput("the session has stopped".into()))?;
        // time taken under the lock: journal order and time agree across threads
        let t = self.sh.clock.now();
        jw.append(&Entry { t, ev })
    }

    /// Pause recording (captures keep running; their output in the pause is discarded).
    pub fn pause(&self) -> Result<()> {
        let mut j = lock(&self.sh.journal);
        let jw = j
            .as_mut()
            .ok_or_else(|| Error::InvalidInput("the session has stopped".into()))?;
        let mut p = lock(&self.sh.pauses);
        if p.last().is_some_and(|l| l.1.is_none()) {
            return Ok(());
        }
        let t = self.sh.clock.now();
        jw.append(&Entry {
            t,
            ev: Event::SessionPause,
        })?;
        p.push((t, None));
        let mut st = lock(&self.sh.state);
        if *st == LiveState::Recording {
            *st = LiveState::Paused;
        }
        Ok(())
    }

    pub fn resume(&self) -> Result<()> {
        let mut j = lock(&self.sh.journal);
        let jw = j
            .as_mut()
            .ok_or_else(|| Error::InvalidInput("the session has stopped".into()))?;
        let mut p = lock(&self.sh.pauses);
        let Some(last) = p.last_mut().filter(|l| l.1.is_none()) else {
            return Ok(());
        };
        let t = self.sh.clock.now();
        jw.append(&Entry {
            t,
            ev: Event::SessionResume,
        })?;
        last.1 = Some(t);
        let mut st = lock(&self.sh.state);
        if *st == LiveState::Paused {
            *st = LiveState::Recording;
        }
        Ok(())
    }

    /// Stop and finalize. After a failure that already stopped the session (low disk) this
    /// returns the finalized directory; the failure stays in `status()`.
    ///
    /// Stopped right after `start`, it first waits (up to 10 s) for both devices' first data, so
    /// the session can be saved.
    pub fn stop(&self) -> Result<SessionDir> {
        let until = std::time::Instant::now() + START_WAIT;
        while !self.started()
            && !matches!(*lock(&self.sh.state), LiveState::Failed(_))
            && std::time::Instant::now() < until
        {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        self.sh.finalize(true)
    }

    fn started(&self) -> bool {
        let p = lock(&self.sh.partial);
        p.camera_start.is_some() && p.mic_start.is_some()
    }

    /// Stop and delete the session directory.
    pub fn cancel(&self) -> Result<()> {
        let _ = self.sh.finalize(false);
        match std::fs::remove_dir_all(&self.sh.sd.root) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn status(&self) -> LiveStatus {
        let sh = &self.sh;
        let now = lock(&sh.stopped_at).unwrap_or_else(|| sh.clock.now());
        let paused: i64 = lock(&sh.pauses)
            .iter()
            .map(|&(a, b)| (b.unwrap_or(now).min(now) - a).0.max(0))
            .sum();
        LiveStatus {
            state: lock(&sh.state).clone(),
            elapsed: Ns(((now - sh.started).0 - paused).max(0)),
            camera_frames: sh.camera_frames.load(Ordering::Relaxed),
            dropped_frames: sh.dropped.load(Ordering::Relaxed),
            mic_peak_db: f32::from_bits(sh.mic_peak.load(Ordering::Relaxed)),
            mic_clipped: sh.mic_clipped.load(Ordering::Relaxed),
            free_bytes: sh.free.load(Ordering::Relaxed),
            camera_ok: sh.camera_ok.load(Ordering::SeqCst),
            mic_ok: sh.mic_ok.load(Ordering::SeqCst),
            started: self.started(),
        }
    }

    pub fn dir(&self) -> &SessionDir {
        &self.sh.sd
    }
}

impl Drop for LiveSession {
    /// A session dropped without `stop` is finalized, so its files stay valid.
    fn drop(&mut self) {
        let _ = self.sh.finalize(true);
    }
}
