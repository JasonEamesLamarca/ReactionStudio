//! `devices list` and `session record --live`: real capture while a headless player plays the
//! source on the session clock and journals what it does.
use super::open_project;
use super::project::index;
use crate::{Ctx, Out};
use rs_capture::{CameraBackend, CameraCapture, CameraSpec, MicCapture, MicSpec, list_cameras, list_mics};
use rs_core::time::Ns;
use rs_core::{Error, Result};
use rs_player::{NullOutput, Player, PlayerOptions};
use rs_project::store::save;
use rs_session::capture::{AudioFormat, VideoFormat};
use rs_session::clock::{Clock, MonotonicClock};
use rs_session::journal::Event;
use rs_session::live::{LiveOptions, LiveSession, LiveState};
use rs_session::record::Script;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

pub fn devices() -> Result<Out> {
    let cams = list_cameras()?;
    let mut warnings = Vec::new();
    let mics = list_mics().unwrap_or_else(|e| {
        warnings.push(format!("microphones not listed: {e}"));
        Vec::new()
    });
    let cj: Vec<_> = cams
        .iter()
        .map(|c| {
            json!({
                "id": c.id, "name": c.name,
                "formats": c.formats.iter().map(|f| json!({"width": f.width, "height": f.height, "fps": [f.fps.0, f.fps.1]})).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mj: Vec<_> = mics
        .iter()
        .map(|m| json!({"id": m.id, "name": m.name, "default": m.default, "rates": m.rates, "channels": m.channels}))
        .collect();
    let mut text = Vec::new();
    text.push(format!("cameras ({}):", cams.len()));
    for c in &cams {
        text.push(format!("  {}  {} ({} formats)", c.id, c.name, c.formats.len()));
    }
    text.push(format!("microphones ({}):", mics.len()));
    for m in &mics {
        let d = if m.default { " [default]" } else { "" };
        text.push(format!("  {}  {}{d}", m.id, m.name));
    }
    text.extend(warnings.iter().map(|w| format!("warning: {w}")));
    Ok(Out::ok(
        json!({"cameras": cj, "mics": mj, "warnings": warnings}),
        text.join("\n"),
    ))
}

/// The format to ask a camera for: 1280x720 at 30 fps when offered, else the largest offered size
/// up to 1920x1080 at the rate closest to 30, else 1280x720 at 30 (the driver picks the nearest).
fn camera_format(offered: &[VideoFormat]) -> VideoFormat {
    let want = VideoFormat {
        width: 1280,
        height: 720,
        fps: (30, 1),
    };
    let fps = |f: &VideoFormat| f.fps.0 as f64 / f.fps.1.max(1) as f64;
    if offered
        .iter()
        .any(|f| f.width == 1280 && f.height == 720 && (fps(f) - 30.0).abs() < 0.5)
    {
        return want;
    }
    offered
        .iter()
        .filter(|f| f.width <= 1920 && f.height <= 1080 && fps(f) >= 14.0)
        .max_by(|a, b| {
            (a.width * a.height)
                .cmp(&(b.width * b.height))
                .then((fps(b) - 30.0).abs().total_cmp(&(fps(a) - 30.0).abs()))
        })
        .copied()
        .unwrap_or(want)
}

fn camera_spec(id: Option<&str>) -> Result<CameraSpec> {
    match id {
        Some("test") => Ok(CameraSpec {
            backend: CameraBackend::TestPattern,
            want: VideoFormat {
                width: 640,
                height: 360,
                fps: (30, 1),
            },
        }),
        Some(dev) => {
            let offered = list_cameras()?
                .into_iter()
                .find(|c| c.id == dev)
                .map(|c| c.formats)
                .unwrap_or_default();
            Ok(CameraSpec {
                backend: CameraBackend::V4l2 { device: dev.into() },
                want: camera_format(&offered),
            })
        }
        None => {
            let c = list_cameras()?.into_iter().next().ok_or_else(|| {
                Error::Unsupported("no camera found (`--camera test` records a test pattern)".into())
            })?;
            Ok(CameraSpec {
                want: camera_format(&c.formats),
                backend: CameraBackend::V4l2 { device: c.id },
            })
        }
    }
}

pub struct LiveArgs<'a> {
    pub duration: f64,
    pub camera: Option<&'a str>,
    pub mic: Option<&'a str>,
    pub script: Option<&'a Path>,
}

/// Apply a scripted user action to the player (session markers go to the session).
fn apply(ev: Event, player: &Player, live: &LiveSession) -> Result<()> {
    match ev {
        Event::Play { src } => {
            if (player.position() - src).0.abs() > 50_000_000 {
                player.seek(src);
            }
            player.play();
        }
        Event::Pause { .. } => player.pause(),
        Event::Seek { to, .. } => player.seek(to),
        Event::Rate { rate } => player.set_rate(rate),
        Event::SessionPause => live.pause()?,
        Event::SessionResume => live.resume()?,
        Event::SessionStart | Event::Stop => {}
    }
    Ok(())
}

pub fn record(dir: &Path, a: LiveArgs, ctx: &Ctx) -> Result<Out> {
    if !(a.duration.is_finite() && a.duration > 0.0 && a.duration <= 24.0 * 3600.0) {
        return Err(Error::InvalidInput(
            "--duration must be between 0 and 24 h (seconds)".into(),
        ));
    }
    let script = a
        .script
        .map(|p| {
            let text = std::fs::read_to_string(p)
                .map_err(|e| Error::InvalidInput(format!("cannot read {}: {e}", p.display())))?;
            Script::from_json(&text)
        })
        .transpose()?;
    let mut p = open_project(dir)?;
    let source = p.source_media(dir)?;
    let clock: Arc<dyn Clock> = Arc::new(MonotonicClock::new());

    let cam = CameraCapture::open(&camera_spec(a.camera)?, clock.clone())?;
    let mic = MicCapture::open(
        &MicSpec {
            device: a.mic.filter(|m| *m != "default").map(String::from),
            want: AudioFormat {
                rate: 48_000,
                channels: 1,
            },
            gain_db: 0.0,
        },
        clock.clone(),
    )?;
    let player = Player::open(
        &source,
        Box::new(NullOutput::new(48_000, 2, clock.clone())),
        clock.clone(),
        PlayerOptions {
            video_size: Some((320, 180)),
            ..PlayerOptions::default()
        },
    )?;
    let id = uuid::Uuid::new_v4();
    let live = Arc::new(LiveSession::start(
        &p.session_path(dir, id),
        &source,
        Box::new(cam),
        Box::new(mic),
        clock.clone(),
        LiveOptions::default(),
    )?);
    let l = live.clone();
    player.set_listener(Box::new(move |pe| {
        let _ = l.event(pe.ev);
    }));
    ctx.note(&format!(
        "recording live session {id} for {:.0} s (Ctrl-C stops)…",
        a.duration
    ));

    let t0 = clock.now();
    let end = t0 + Ns::from_secs_f64(a.duration);
    let mut pending: std::collections::VecDeque<_> = match &script {
        Some(s) => s.events.iter().copied().collect(),
        None => {
            player.play();
            Default::default()
        }
    };
    loop {
        let now = clock.now();
        if now >= end
            || ctx.cancel.is_cancelled()
            || matches!(live.status().state, LiveState::Failed(ref m) if m.starts_with("disk"))
        {
            break;
        }
        while let Some(e) = pending.front().copied() {
            if t0 + e.t > now {
                break;
            }
            pending.pop_front();
            apply(e.ev, &player, &live)?;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let stopped = live.stop();
    drop(player);
    stopped?;
    let st = live.status();
    let mut warnings: Vec<String> = Vec::new();
    if let LiveState::Failed(m) = &st.state {
        warnings.push(m.clone());
    }
    if st.dropped_frames > 0 {
        warnings.push(format!(
            "{} camera frames dropped (encoder too slow)",
            st.dropped_frames
        ));
    }
    p.sessions.push(id);
    save(dir, &p)?;
    warnings.extend(index(&p, dir));
    Ok(Out::ok(
        json!({
            "session": id, "duration_s": st.elapsed.as_secs_f64(), "live": true,
            "camera_frames": st.camera_frames, "dropped_frames": st.dropped_frames,
            "warnings": warnings,
        }),
        format!(
            "recorded live session {id} ({:.1} s, {} camera frames)",
            st.elapsed.as_secs_f64(),
            st.camera_frames
        ),
    ))
}
