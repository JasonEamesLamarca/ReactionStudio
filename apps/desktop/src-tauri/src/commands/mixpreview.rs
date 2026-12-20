//! The audio mixer's Listen (spec §9: "an interactive audio mixer with live preview"): a few
//! seconds of the export's audio chain, rendered with the project's current mix and played through
//! the same output as the player.
use super::export::{context, timeline};
use crate::state::{ApiError, ApiResult, AppState, lock};
use rs_core::CancelToken;
use rs_core::time::Ns;
use rs_export::audio::{RATE, render_excerpt};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

/// How much is played each time.
pub const LISTEN: Ns = Ns(8_000_000_000);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PreviewPart {
    Mixed,
    Commentary,
    Original,
}

#[derive(Debug, Clone, Serialize)]
pub struct MixPreviewDto {
    pub from_ms: f64,
    pub len_ms: f64,
    /// Peak dBFS of original, commentary, mix over what is played.
    pub levels: [f32; 3],
    /// Echo of the original stays in the voice: recommend headphones (spec §9).
    pub needs_headphones: bool,
}

/// A running Listen; stopping it drops what is queued.
pub struct Playback {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Playback {
    fn halt(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Listen's state. Every Listen, Stop and recording start takes a new `generation`; a Listen
/// plays only if no other one came after it while it was rendering (renders run concurrently).
#[derive(Default)]
pub struct Listen {
    generation: u64,
    playing: Option<Playback>,
}

/// Stereo 48 kHz to the output's rate and channel count (linear interpolation; it is a preview).
fn adapt(x: &[f32], rate: u32, ch: u16) -> Vec<f32> {
    let frames = x.len() / 2;
    let out_frames = (frames as u64 * rate as u64 / RATE as u64) as usize;
    let ch = ch.max(1) as usize;
    let mut y = Vec::with_capacity(out_frames * ch);
    for i in 0..out_frames {
        let p = i as f64 * RATE as f64 / rate as f64;
        let (k, f) = (p as usize, (p.fract()) as f32);
        let at = |c: usize, k: usize| {
            x.get(2 * k.min(frames.saturating_sub(1)) + c)
                .copied()
                .unwrap_or(0.0)
        };
        let (l, r) = (
            at(0, k) * (1.0 - f) + at(0, k + 1) * f,
            at(1, k) * (1.0 - f) + at(1, k + 1) * f,
        );
        for c in 0..ch {
            y.push(match (ch, c) {
                (1, _) => 0.5 * (l + r),
                (_, 0) => l,
                (_, 1) => r,
                _ => 0.0,
            });
        }
    }
    y
}

/// Stop what plays and what is being rendered; returns the new generation.
fn supersede(st: &AppState) -> u64 {
    let (g, p) = {
        let mut l = lock(&st.inner.mix_preview);
        l.generation += 1;
        (l.generation, l.playing.take())
    };
    if let Some(p) = p {
        p.halt();
    }
    g
}

pub fn mix_preview_stop(st: &AppState) -> ApiResult<()> {
    supersede(st);
    Ok(())
}

pub fn mix_preview(
    st: &AppState,
    session: String,
    at_ms: f64,
    part: PreviewPart,
) -> ApiResult<MixPreviewDto> {
    if lock(&st.inner.live).is_some() {
        return Err(ApiError::busy("stop the recording before listening to the mix"));
    }
    if !(at_ms.is_finite() && at_ms >= 0.0) {
        return Err(ApiError::invalid(format!("cannot listen from {at_ms} ms")));
    }
    let known = {
        let g = lock(&st.inner.project);
        let o = g
            .as_ref()
            .ok_or_else(|| ApiError::invalid("no project is open"))?;
        o.p.sessions.iter().any(|s| s.to_string() == session)
    };
    if !known {
        return Err(ApiError::invalid(format!(
            "'{session}' is not a recording of this project"
        )));
    }
    let c = context(st, &session)?;
    let tl = timeline(&c.sd)?;
    let from = Ns::from_secs_f64(at_ms / 1000.0);
    if from >= tl.duration {
        return Err(ApiError::invalid("that is past the end of the recording"));
    }
    let generation = supersede(st);
    if let Some(p) = lock(&st.inner.player).as_ref() {
        p.pause();
    }
    let x = render_excerpt(
        &tl,
        &c.sd,
        &c.source,
        &c.settings.mix,
        from,
        LISTEN,
        &CancelToken::new(),
    )?;
    let samples = match part {
        PreviewPart::Mixed => x.mixed,
        PreviewPart::Commentary => x.commentary,
        PreviewPart::Original => x.original,
    };
    let len_ms = samples.len() as f64 / 2.0 / RATE as f64 * 1000.0;
    // stopped, replaced or a recording started while this was rendering: play nothing
    let mut listen = lock(&st.inner.mix_preview);
    if listen.generation != generation {
        return Err(ApiError::new("cancelled", "listening was stopped"));
    }
    if lock(&st.inner.live).is_some() {
        return Err(ApiError::busy("stop the recording before listening to the mix"));
    }
    let mut out = (st.inner.cfg.audio)(st.inner.clock.clone())?;
    let y = adapt(&samples, out.rate(), out.channels());
    let (rate, ch) = (out.rate() as usize, out.channels().max(1) as usize);
    let stop = Arc::new(AtomicBool::new(false));
    let halt = stop.clone();
    let thread = std::thread::Builder::new()
        .name("mix-preview".into())
        .spawn(move || {
            let start = out.played();
            let total = (y.len() / ch) as u64;
            let ahead = (rate / 2) as u64; // keep half a second queued
            let chunk = rate / 10;
            let mut written = 0usize;
            while !halt.load(Ordering::SeqCst) {
                let played = out.played() - start;
                if played >= total {
                    break;
                }
                if written < y.len() && (written / ch) as u64 - played.min((written / ch) as u64) < ahead {
                    let end = (written + chunk * ch).min(y.len());
                    if out.write(&y[written..end]).is_err() {
                        break;
                    }
                    written = end;
                } else {
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            out.clear();
        })
        .map_err(|e| ApiError::invalid(format!("cannot start playback: {e}")))?;
    listen.playing = Some(Playback {
        stop,
        thread: Some(thread),
    });
    drop(listen);
    Ok(MixPreviewDto {
        from_ms: from.as_secs_f64() * 1000.0,
        len_ms,
        levels: x.levels,
        needs_headphones: x.voice.echo.is_some_and(|e| e.needs_headphones()),
    })
}
