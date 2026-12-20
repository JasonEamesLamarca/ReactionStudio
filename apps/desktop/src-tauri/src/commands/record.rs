//! Device preview and live recording. While previewing, the camera picture is drawn on the stage
//! and the microphone level is measured; starting a recording with the same devices hands them
//! over to the session instead of reopening them.
use super::project::touch_index;
use crate::state::{ApiError, ApiResult, AppState, Inner, Recording, lock};
use rs_capture::{CameraCapture, Meter, MicCapture, MicSpec, camera_spec};
use rs_core::time::Ns;
use rs_media::slot::FrameSlot;
use rs_project::store::{load, save};
use rs_session::capture::{AudioCapture, AudioFormat, VideoCapture};
use rs_session::journal::Event;
use rs_session::live::{LiveOptions, LiveSession};
use rs_session::sim::{Paced, SimCamera};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceArgs {
    /// Camera id from `devices_list` (`test` = test pattern); None = the first camera.
    pub camera: Option<String>,
    /// Microphone id or name from `devices_list`; None or `default` = the system default.
    pub mic: Option<String>,
    /// Microphone gain, -30 to 30 dB.
    pub gain_db: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordArgs {
    pub camera: Option<String>,
    pub mic: Option<String>,
    pub gain_db: f32,
    /// Mirror the camera picture on the stage (the recording is never mirrored).
    pub mirror: bool,
}

/// A device read on its own thread and its results thrown away, until handed back.
struct Drain<T> {
    stop: Arc<AtomicBool>,
    failed: Arc<Mutex<Option<String>>>,
    handle: JoinHandle<T>,
}

fn drain<T: Send + 'static>(
    name: &str,
    mut dev: T,
    step: fn(&mut T) -> rs_core::Result<bool>,
) -> ApiResult<Drain<T>> {
    let stop = Arc::new(AtomicBool::new(false));
    let failed = Arc::new(Mutex::new(None));
    let (s, f) = (stop.clone(), failed.clone());
    let handle = std::thread::Builder::new()
        .name(format!("rs-preview-{name}"))
        .spawn(move || {
            while !s.load(Ordering::Relaxed) {
                match step(&mut dev) {
                    Ok(true) => {}
                    Ok(false) => {
                        *lock(&f) = Some("the device stopped".into());
                        break;
                    }
                    Err(e) => {
                        *lock(&f) = Some(e.to_string());
                        break;
                    }
                }
            }
            dev
        })?;
    Ok(Drain { stop, failed, handle })
}

impl<T> Drain<T> {
    fn ok(&self) -> bool {
        lock(&self.failed).is_none()
    }
    /// Stop reading and get the device back; None if it failed.
    fn take(self) -> Option<T> {
        self.stop.store(true, Ordering::Relaxed);
        let dev = self.handle.join().ok()?;
        lock(&self.failed).is_none().then_some(dev)
    }
}

type Key = (Option<String>, Option<String>, u32);

type Camera = Box<dyn VideoCapture>;

/// Camera id of the barcode test camera (test devices only): each frame shows its session frame
/// index, so end-to-end tests can check sync.
pub const BARCODE_CAMERA: &str = "test-barcode";

pub(crate) struct Preview {
    key: Key,
    cam: Drain<Camera>,
    slot: Option<Arc<FrameSlot>>,
    mic: Drain<MicCapture>,
    meter: Arc<Meter>,
}

impl Preview {
    /// (camera working, microphone working)
    pub(crate) fn health(&self) -> (bool, bool) {
        (self.cam.ok(), self.mic.ok())
    }
    pub(crate) fn peak_db(&self) -> f32 {
        self.meter.peak_db()
    }
    pub(crate) fn clipped(&self) -> u64 {
        self.meter.clipped()
    }
    pub(crate) fn error(&self) -> Option<String> {
        lock(&self.cam.failed)
            .clone()
            .map(|e| format!("camera: {e}"))
            .or_else(|| lock(&self.mic.failed).clone().map(|e| format!("microphone: {e}")))
    }
}

fn key(camera: &Option<String>, mic: &Option<String>, gain_db: f32) -> Key {
    let mic = mic.clone().filter(|m| m != "default");
    (camera.clone(), mic, gain_db.to_bits())
}

fn open_devices(inner: &Inner, k: &Key) -> ApiResult<(Camera, Option<Arc<FrameSlot>>, MicCapture)> {
    let gain_db = f32::from_bits(k.2);
    if !(-30.0..=30.0).contains(&gain_db) {
        return Err(ApiError::invalid(format!(
            "gain {gain_db} dB is outside -30–30 dB"
        )));
    }
    let (cam, slot): (Camera, _) = if k.0.as_deref() == Some(BARCODE_CAMERA) {
        if !inner.cfg.test_devices {
            return Err(ApiError::invalid(
                "the barcode test camera needs RS_TEST_DEVICES=1",
            ));
        }
        let sim = SimCamera::new(640, 360, (30, 1), inner.clock.now(), Ns(i64::MAX));
        (
            Box::new(Paced {
                inner: sim,
                clock: inner.clock.clone(),
            }),
            None,
        )
    } else {
        let c = CameraCapture::open(&camera_spec(k.0.as_deref())?, inner.clock.clone())
            .map_err(|e| ApiError::from(e).prefixed("camera"))?;
        let slot = c.preview();
        (Box::new(c), Some(slot))
    };
    if k.1.as_deref() == Some(rs_capture::TEST_MIC) && !inner.cfg.test_devices {
        return Err(ApiError::invalid("the test microphone needs RS_TEST_DEVICES=1"));
    }
    let mic = MicCapture::open(
        &MicSpec {
            device: k.1.clone(),
            want: AudioFormat {
                rate: 48_000,
                channels: 1,
            },
            gain_db,
        },
        inner.clock.clone(),
    )
    .map_err(|e| ApiError::from(e).prefixed("microphone"))?;
    Ok((cam, slot, mic))
}

/// Stop previewing (the devices are closed).
pub(crate) fn stop_preview(inner: &Inner) {
    if let Some(p) = lock(&inner.preview).take() {
        p.cam.stop.store(true, Ordering::Relaxed);
        p.mic.stop.store(true, Ordering::Relaxed);
        // wait for the drains to hand their devices back, and close them here: a device opened
        // again right after (another preview, a recording) must find it released. Bounded by
        // the devices' own stall and close timeouts.
        drop((p.cam.handle.join(), p.mic.handle.join()));
    }
    if lock(&inner.live).is_none() {
        *lock(&inner.cam_slot) = None;
    }
}

pub fn preview_start(st: &AppState, a: DeviceArgs) -> ApiResult<()> {
    let inner = &st.inner;
    if lock(&inner.live).is_some() {
        return Err(ApiError::busy("a recording is running"));
    }
    let k = key(&a.camera, &a.mic, a.gain_db);
    if lock(&inner.preview)
        .as_ref()
        .is_some_and(|p| p.key == k && p.health() == (true, true))
    {
        return Ok(());
    }
    stop_preview(inner);
    let (cam, slot, mic) = open_devices(inner, &k)?;
    let meter = mic.meter();
    let cam = drain("camera", cam, |c| Ok(c.next_frame()?.is_some()))?;
    let mic = drain("mic", mic, |m| Ok(m.next_chunk()?.is_some()))?;
    *lock(&inner.cam_slot) = slot.clone();
    *lock(&inner.preview) = Some(Preview {
        key: k,
        cam,
        slot,
        mic,
        meter,
    });
    Ok(())
}

pub fn preview_stop(st: &AppState) -> ApiResult<()> {
    stop_preview(&st.inner);
    Ok(())
}

/// Start recording a session of the open project while its source plays in the player.
/// Returns the session id.
pub fn record_start(st: &AppState, a: RecordArgs) -> ApiResult<String> {
    // the mixer's Listen would be recorded through the speakers
    super::mixpreview::mix_preview_stop(st)?;
    let inner = &st.inner;
    // one start or stop at a time; `live` itself is only locked briefly, since the player's
    // listener needs it
    let _op = lock(&inner.rec_op);
    if lock(&inner.live).is_some() {
        return Err(ApiError::busy("a recording is already running"));
    }
    if lock(&inner.player).is_none() {
        return Err(ApiError::invalid("open a video before recording"));
    }
    let (dir, src, path, id) = {
        let g = lock(&inner.project);
        let o = g
            .as_ref()
            .ok_or_else(|| ApiError::invalid("no project is open"))?;
        let id = uuid::Uuid::new_v4();
        (
            o.dir.clone(),
            o.p.source_media(&o.dir)?,
            o.p.session_path(&o.dir, id),
            id,
        )
    };
    let k = key(&a.camera, &a.mic, a.gain_db);
    let handed = match lock(&inner.preview).take() {
        Some(p) if p.key == k => {
            let slot = p.slot;
            match (p.cam.take(), p.mic.take()) {
                (Some(c), Some(m)) => Some((c, slot, m)),
                _ => None,
            }
        }
        Some(p) => {
            p.cam.stop.store(true, Ordering::Relaxed);
            p.mic.stop.store(true, Ordering::Relaxed);
            let _ = (p.cam.handle.join(), p.mic.handle.join());
            None
        }
        None => None,
    };
    let (cam, slot, mic) = match handed {
        Some(d) => d,
        None => open_devices(inner, &k)?,
    };
    let session = Arc::new(LiveSession::start(
        &path,
        &src,
        cam,
        Box::new(mic) as Box<dyn AudioCapture>,
        inner.clock.clone(),
        LiveOptions::default(),
    )?);
    // The timeline starts paused at 0 at 1× at the session's start: journal where the player was
    // then, stamped with that time, so no captured frame precedes it (a playing position is wound
    // back by the time since). The player lock is held until the session is live, so no command
    // slips in between.
    let pg = lock(&inner.player);
    if let Some(p) = pg.as_ref() {
        p.sync();
        let s = p.state();
        let behind = inner.clock.now() - session.started_at();
        if let Err(e) = session.journal_at_start(&initial_events(&s, behind)) {
            drop(pg);
            let _ = session.cancel();
            return Err(e.into());
        }
    }
    inner.mirror.store(a.mirror, Ordering::Relaxed);
    *lock(&inner.cam_slot) = slot;
    *lock(&inner.rec) = Some(Recording { id, dir });
    *lock(&inner.live) = Some(session);
    drop(pg);
    Ok(id.to_string())
}

fn current(st: &AppState) -> ApiResult<Arc<LiveSession>> {
    lock(&st.inner.live)
        .clone()
        .ok_or_else(|| ApiError::invalid("nothing is being recorded"))
}

pub fn record_pause(st: &AppState) -> ApiResult<()> {
    Ok(current(st)?.pause()?)
}

pub fn record_resume(st: &AppState) -> ApiResult<()> {
    Ok(current(st)?.resume()?)
}

/// Stop, keep the session and add it to its project. Returns the session id.
pub fn record_stop(st: &AppState) -> ApiResult<String> {
    let inner = &st.inner;
    let _op = lock(&inner.rec_op);
    let l = lock(&inner.live)
        .take()
        .ok_or_else(|| ApiError::invalid("nothing is being recorded"))?;
    let rec = lock(&inner.rec).take();
    *lock(&inner.cam_slot) = None;
    let stopped = l.stop();
    let Some(Recording { id, dir }) = rec else {
        return Err(ApiError::new("processing", "recording state lost"));
    };
    stopped?;
    let mut g = lock(&inner.project);
    let p = match g.as_mut().filter(|o| o.dir == dir) {
        Some(o) => {
            o.p.sessions.push(id);
            save(&o.dir, &o.p)?;
            o.p.clone()
        }
        None => {
            let mut p = load(&dir)?;
            p.sessions.push(id);
            save(&dir, &p)?;
            p
        }
    };
    drop(g);
    touch_index(st, &p, &dir);
    Ok(id.to_string())
}

/// The app is closing: stop and save a running recording, and close previewed devices. Returns
/// the saved session's id.
pub fn stop_for_exit(st: &AppState) -> Option<String> {
    stop_preview(&st.inner);
    if lock(&st.inner.live).is_none() {
        return None;
    }
    match record_stop(st) {
        Ok(id) => Some(id),
        Err(e) => {
            eprintln!("reactionstudio: recording not saved on exit: {}", e.message);
            None
        }
    }
}

/// Stop and delete the session.
pub fn record_cancel(st: &AppState) -> ApiResult<()> {
    let inner = &st.inner;
    let _op = lock(&inner.rec_op);
    let l = lock(&inner.live)
        .take()
        .ok_or_else(|| ApiError::invalid("nothing is being recorded"))?;
    lock(&inner.rec).take();
    *lock(&inner.cam_slot) = None;
    Ok(l.cancel()?)
}

/// The journal events that put a fresh timeline (paused at 0, 1×) where the player is, as of
/// `behind` before the moment `s` was read (a playing position is wound back by `behind × rate`).
fn initial_events(s: &rs_player::PlayerState, behind: Ns) -> Vec<Event> {
    let pos = if s.playing {
        Ns::from_secs_f64((s.position.as_secs_f64() - behind.as_secs_f64() * s.rate).max(0.0))
    } else {
        s.position
    };
    let mut v = Vec::new();
    if s.rate != 1.0 {
        v.push(Event::Rate { rate: s.rate });
    }
    if pos > Ns::ZERO {
        v.push(Event::Seek {
            from: Ns::ZERO,
            to: pos,
        });
    }
    if s.playing {
        v.push(Event::Play { src: pos });
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(playing: bool, rate: f64, pos_s: f64) -> rs_player::PlayerState {
        rs_player::PlayerState {
            playing,
            rate,
            position: Ns::from_secs_f64(pos_s),
            duration: Ns::from_secs_f64(30.0),
            ended: false,
            volume: 1.0,
            audio_track: None,
            subtitle_track: None,
        }
    }

    /// Review I1: the state is read after the session started; a playing position is wound back
    /// to where it was at the session's start, so the export does not run the source ahead.
    #[test]
    fn playing_state_is_wound_back_to_the_session_start() {
        let behind = Ns::from_secs_f64(0.25);
        assert_eq!(
            initial_events(&state(true, 2.0, 3.0), behind),
            vec![
                Event::Rate { rate: 2.0 },
                Event::Seek {
                    from: Ns::ZERO,
                    to: Ns::from_secs_f64(2.5)
                },
                Event::Play {
                    src: Ns::from_secs_f64(2.5)
                },
            ]
        );
        // paused: the position stands
        assert_eq!(
            initial_events(&state(false, 1.0, 3.0), behind),
            vec![Event::Seek {
                from: Ns::ZERO,
                to: Ns::from_secs_f64(3.0)
            }]
        );
        // never before the start of the video
        assert_eq!(
            initial_events(&state(true, 1.0, 0.1), behind),
            vec![Event::Play { src: Ns::ZERO }]
        );
    }
}
