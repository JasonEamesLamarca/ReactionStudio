//! Playback engine (spec §5): FFmpeg decoding on one worker thread, an audio-master clock, and the
//! latest decoded picture in a [`FrameSlot`] for the stage to paint (frames never go through IPC).
//!
//! The source position is derived from how much audio the output has actually played; sources
//! without audio (or with audio turned off) run on the injected [`Clock`]. Every user action that
//! changes what is on screen is reported to the listener as a journal [`Event`].
pub mod output;
pub mod subs;

pub use output::{AudioOutput, CpalOutput, NullOutput};

use ff::{format, frame, software};
use ffmpeg_next as ff;
use rs_core::time::Ns;
use rs_core::{Error, Result};
use rs_media::audio::{AudioReader, Tempo};
use rs_media::cursor::VideoCursor;
use rs_media::slot::{BgraFrame, FrameSlot};
use rs_media::{MediaInfo, MediaSource, StreamKind, probe};
use rs_session::clock::Clock;
use rs_session::journal::Event;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// Audio queued ahead of what has been played.
const AUDIO_LEAD_S: f64 = 0.2;
/// Worker wake-up interval when idle.
const TICK: Duration = Duration::from_millis(10);
pub const MIN_RATE: f64 = 0.25;
pub const MAX_RATE: f64 = 4.0;

#[derive(Debug, Clone, Default)]
pub struct PlayerOptions {
    /// Largest picture put in the slot (fit inside, aspect kept, never upscaled). None = display size.
    pub video_size: Option<(u32, u32)>,
    /// Audio stream (container index) to play; None = the best audio stream.
    pub audio_track: Option<usize>,
    /// Text subtitle stream (container index) to show.
    pub subtitle_track: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerState {
    pub playing: bool,
    pub rate: f64,
    pub position: Ns,
    pub duration: Ns,
    pub ended: bool,
    pub volume: f32,
    pub audio_track: Option<usize>,
    pub subtitle_track: Option<usize>,
}

/// A user action that took effect, with the source position actually reached. `at` is the
/// player clock's time when it took effect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerEvent {
    pub at: Ns,
    pub ev: Event,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DebugStats {
    /// Decoded pictures held by the decoder side (current + look-ahead).
    pub video_frames_held: usize,
    /// Audio written to the output and not yet played.
    pub audio_buffered_s: f64,
}

type Listener = Box<dyn FnMut(PlayerEvent) + Send>;

enum Cmd {
    Play,
    Pause,
    Seek(Ns),
    Rate(f64),
    Step(i32),
    Volume(f32),
    Audio(Option<usize>),
    Subtitle(Option<usize>),
    Listener(Listener),
    Sync(Sender<()>),
}

struct Shared {
    state: PlayerState,
    subtitle: Option<String>,
    stats: DebugStats,
}

pub struct Player {
    tx: Option<Sender<Cmd>>,
    shared: Arc<Mutex<Shared>>,
    slot: Arc<FrameSlot>,
    info: MediaInfo,
    worker: Option<JoinHandle<()>>,
}

fn secs(n: Ns) -> f64 {
    n.0 as f64 / 1e9
}

fn ns(s: f64) -> Ns {
    Ns((s * 1e9).round() as i64)
}

impl Player {
    /// Open `src` for playback, paused at 0. Fails if the source cannot be read or has no
    /// playable stream.
    pub fn open(
        src: &MediaSource,
        out: Box<dyn AudioOutput>,
        clock: Arc<dyn Clock>,
        opts: PlayerOptions,
    ) -> Result<Player> {
        let info = probe(src)?;
        let duration = info.duration.unwrap_or(Ns::ZERO);
        if duration <= Ns::ZERO {
            return Err(Error::Media("source has no duration".into()));
        }
        let slot = Arc::new(FrameSlot::new());
        let shared = Arc::new(Mutex::new(Shared {
            state: PlayerState {
                playing: false,
                rate: 1.0,
                position: Ns::ZERO,
                duration,
                ended: false,
                volume: 1.0,
                audio_track: None,
                subtitle_track: None,
            },
            subtitle: None,
            stats: DebugStats::default(),
        }));
        let (tx, rx) = channel();
        let (ready_tx, ready_rx) = channel::<Result<()>>();
        let (src2, slot2, shared2, info2) = (src.clone(), slot.clone(), shared.clone(), info.clone());
        let worker = std::thread::Builder::new()
            .name("rs-player".into())
            .spawn(
                move || match Worker::new(src2, out, clock, opts, slot2, shared2, &info2) {
                    Ok(mut w) => {
                        let _ = ready_tx.send(Ok(()));
                        w.run(rx);
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                },
            )
            .map_err(Error::Io)?;
        ready_rx
            .recv()
            .map_err(|_| Error::Media("player thread died".into()))??;
        Ok(Player {
            tx: Some(tx),
            shared,
            slot,
            info,
            worker: Some(worker),
        })
    }

    fn send(&self, c: Cmd) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(c);
        }
    }

    pub fn play(&self) {
        self.send(Cmd::Play)
    }
    pub fn pause(&self) {
        self.send(Cmd::Pause)
    }
    pub fn seek(&self, to: Ns) {
        self.send(Cmd::Seek(to))
    }
    /// Playback speed, clamped to 0.25–4.0. Pitch is kept.
    pub fn set_rate(&self, r: f64) {
        self.send(Cmd::Rate(r))
    }
    /// Pause and move `frames` frames forward (negative: back).
    pub fn step(&self, frames: i32) {
        self.send(Cmd::Step(frames))
    }
    /// 0.0–2.0.
    pub fn set_volume(&self, v: f32) {
        self.send(Cmd::Volume(v))
    }
    /// Audio stream to play (container index), or None for no audio.
    pub fn select_audio(&self, idx: Option<usize>) {
        self.send(Cmd::Audio(idx))
    }
    /// Text subtitle stream to show (container index), or None.
    pub fn select_subtitle(&self, idx: Option<usize>) {
        self.send(Cmd::Subtitle(idx))
    }
    pub fn set_listener(&self, f: Listener) {
        self.send(Cmd::Listener(f))
    }

    /// Wait until every command sent so far has been handled and the current position presented.
    pub fn sync(&self) {
        let (tx, rx) = channel();
        self.send(Cmd::Sync(tx));
        let _ = rx.recv();
    }

    fn shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn state(&self) -> PlayerState {
        self.shared().state
    }
    pub fn position(&self) -> Ns {
        self.state().position
    }
    pub fn subtitle_text(&self) -> Option<String> {
        self.shared().subtitle.clone()
    }
    pub fn debug_stats(&self) -> DebugStats {
        self.shared().stats
    }
    pub fn slot(&self) -> Arc<FrameSlot> {
        self.slot.clone()
    }
    pub fn media(&self) -> &MediaInfo {
        &self.info
    }
    /// Container indices of the audio streams.
    pub fn audio_tracks(&self) -> Vec<usize> {
        self.info
            .streams
            .iter()
            .filter(|s| s.kind == StreamKind::Audio)
            .map(|s| s.index)
            .collect()
    }
    /// Container indices of the text subtitle streams.
    pub fn subtitle_tracks(&self) -> Vec<usize> {
        self.info
            .streams
            .iter()
            .filter(|s| s.kind == StreamKind::Subtitle && is_text_subtitle(&s.codec))
            .map(|s| s.index)
            .collect()
    }
}

fn is_text_subtitle(codec: &str) -> bool {
    matches!(
        codec,
        "subrip" | "srt" | "ass" | "ssa" | "mov_text" | "webvtt" | "text"
    )
}

impl Drop for Player {
    fn drop(&mut self) {
        self.tx = None; // worker sees the channel close
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

struct Worker {
    src: MediaSource,
    clock: Arc<dyn Clock>,
    out: Box<dyn AudioOutput>,
    video: Option<VideoCursor>,
    fps: f64,
    frame_size: (u32, u32),
    scaler: Option<(software::scaling::Context, (format::Pixel, u32, u32))>,
    shown: Option<f64>,
    audio: Option<AudioReader>,
    audio_track: Option<usize>,
    tempo: Option<Tempo>,
    slot: Arc<FrameSlot>,
    shared: Arc<Mutex<Shared>>,
    listener: Option<Listener>,
    duration: f64,
    playing: bool,
    ended: bool,
    rate: f64,
    volume: f32,
    anchor_pos: f64,
    anchor_clock: Ns,
    anchor_played: u64,
    written: u64,
    subtitle_track: Option<usize>,
    cues: Vec<subs::Cue>,
    loading_subs: Option<JoinHandle<Result<Vec<subs::Cue>>>>,
}

/// Fit `w`x`h` inside `max` keeping the aspect ratio; never upscale; even sizes.
fn fit_box(w: u32, h: u32, max: Option<(u32, u32)>) -> (u32, u32) {
    let Some((mw, mh)) = max else { return (w, h) };
    let k = (mw as f64 / w as f64).min(mh as f64 / h as f64).min(1.0);
    let even = |v: f64| ((v / 2.0).floor() as u32 * 2).max(2);
    if k >= 1.0 {
        (w, h)
    } else {
        (even(w as f64 * k), even(h as f64 * k))
    }
}

impl Worker {
    fn new(
        src: MediaSource,
        out: Box<dyn AudioOutput>,
        clock: Arc<dyn Clock>,
        opts: PlayerOptions,
        slot: Arc<FrameSlot>,
        shared: Arc<Mutex<Shared>>,
        info: &MediaInfo,
    ) -> Result<Worker> {
        let has_video = info.streams.iter().any(|s| s.kind == StreamKind::Video);
        let video = if has_video {
            Some(VideoCursor::open(&src)?)
        } else {
            None
        };
        let fps = video
            .as_ref()
            .and_then(|v| v.fps)
            .map(|(n, d)| n as f64 / d.max(1) as f64)
            .unwrap_or(30.0);
        let frame_size = video
            .as_ref()
            .map(|v| fit_box(v.width, v.height, opts.video_size))
            .unwrap_or((2, 2));
        let duration = secs(info.duration.unwrap_or(Ns::ZERO));
        let anchor_clock = clock.now();
        let anchor_played = out.played();
        let mut w = Worker {
            src,
            clock,
            out,
            video,
            fps,
            frame_size,
            scaler: None,
            shown: None,
            audio: None,
            audio_track: None,
            tempo: None,
            slot,
            shared,
            listener: None,
            duration,
            playing: false,
            ended: false,
            rate: 1.0,
            volume: 1.0,
            anchor_pos: 0.0,
            anchor_clock,
            anchor_played,
            written: 0,
            subtitle_track: None,
            cues: Vec::new(),
            loading_subs: None,
        };
        w.open_audio(opts.audio_track)?;
        if opts.subtitle_track.is_some() {
            w.load_subs(opts.subtitle_track);
        }
        if w.video.is_none() && w.audio.is_none() {
            return Err(Error::Unsupported("no audio or video stream to play".into()));
        }
        w.present(0.0)?;
        Ok(w)
    }

    fn open_audio(&mut self, track: Option<usize>) -> Result<()> {
        let layout = ff::ChannelLayout::default(self.out.channels() as i32);
        self.audio = AudioReader::open_stream(&self.src, track, self.out.rate(), Some(layout))?;
        self.audio_track = match (&self.audio, track) {
            (None, _) => None,
            (Some(_), Some(t)) => Some(t),
            (Some(_), None) => probe_best_audio(&self.src),
        };
        Ok(())
    }

    fn load_subs(&mut self, track: Option<usize>) {
        self.subtitle_track = track;
        self.cues.clear();
        self.loading_subs = track.map(|t| {
            let src = self.src.clone();
            std::thread::spawn(move || subs::load(&src, t))
        });
    }

    fn finish_subs(&mut self, wait: bool) {
        if let Some(h) = self.loading_subs.take() {
            if wait || h.is_finished() {
                match h.join() {
                    Ok(Ok(c)) => self.cues = c,
                    Ok(Err(e)) => eprintln!("subtitles: {e}"),
                    Err(_) => eprintln!("subtitles: loader panicked"),
                }
            } else {
                self.loading_subs = Some(h);
            }
        }
    }

    fn emit(&mut self, ev: Event) {
        let at = self.clock.now();
        if let Some(l) = self.listener.as_mut() {
            l(PlayerEvent { at, ev });
        }
    }

    fn position(&mut self) -> f64 {
        let p = if !self.playing {
            self.anchor_pos
        } else if self.audio.is_some() {
            let played = self.out.played().saturating_sub(self.anchor_played);
            self.anchor_pos + played as f64 / self.out.rate() as f64 * self.rate
        } else {
            self.anchor_pos + secs(Ns(self.clock.now().0 - self.anchor_clock.0)) * self.rate
        };
        p.clamp(0.0, self.duration)
    }

    /// Restart the clock and the audio at `pos`.
    fn reanchor(&mut self, pos: f64) -> Result<()> {
        self.anchor_pos = pos.clamp(0.0, self.duration);
        self.anchor_clock = self.clock.now();
        self.out.clear();
        self.anchor_played = self.out.played();
        self.written = 0;
        if let Some(a) = self.audio.as_mut() {
            a.seek(ns(self.anchor_pos))?;
            let layout = a.layout();
            self.tempo = if (self.rate - 1.0).abs() > 1e-9 {
                Some(Tempo::new(self.rate, self.out.rate(), layout)?)
            } else {
                None
            };
        }
        Ok(())
    }

    fn handle(&mut self, c: Cmd) -> Result<()> {
        match c {
            Cmd::Play => {
                if !self.playing && !self.ended {
                    let pos = self.position();
                    self.playing = true;
                    self.reanchor(pos)?;
                    self.emit(Event::Play { src: ns(pos) });
                }
            }
            Cmd::Pause => {
                if self.playing {
                    let pos = self.position();
                    self.playing = false;
                    self.anchor_pos = pos;
                    self.out.clear();
                    self.emit(Event::Pause { src: ns(pos) });
                }
            }
            Cmd::Seek(to) => {
                let from = self.position();
                let to = secs(to).clamp(0.0, self.duration);
                self.ended = false;
                self.reanchor(to)?;
                self.emit(Event::Seek {
                    from: ns(from),
                    to: ns(to),
                });
            }
            Cmd::Rate(r) => {
                let r = if r.is_finite() {
                    r.clamp(MIN_RATE, MAX_RATE)
                } else {
                    1.0
                };
                let pos = self.position();
                self.rate = r;
                self.reanchor(pos)?;
                self.emit(Event::Rate { rate: r });
            }
            Cmd::Step(n) => {
                if self.playing {
                    self.handle(Cmd::Pause)?;
                }
                let from = self.position();
                let base = self.video.as_ref().and_then(|v| v.current_time()).unwrap_or(from);
                let to = (base + n as f64 / self.fps).clamp(0.0, self.duration);
                self.ended = false;
                self.reanchor(to)?;
                self.emit(Event::Seek {
                    from: ns(from),
                    to: ns(to),
                });
            }
            Cmd::Volume(v) => self.volume = if v.is_finite() { v.clamp(0.0, 2.0) } else { 1.0 },
            Cmd::Audio(t) => {
                let pos = self.position();
                match t {
                    Some(t) => self.open_audio(Some(t))?,
                    None => {
                        self.audio = None;
                        self.audio_track = None;
                        self.tempo = None;
                    }
                }
                self.reanchor(pos)?;
            }
            Cmd::Subtitle(t) => self.load_subs(t),
            Cmd::Listener(l) => self.listener = Some(l),
            Cmd::Sync(_) => unreachable!("handled by run"),
        }
        Ok(())
    }

    fn fill_audio(&mut self) -> Result<()> {
        let Some(a) = self.audio.as_mut() else {
            return Ok(());
        };
        let (rate, ch) = (self.out.rate() as f64, a.channels());
        let lead = (AUDIO_LEAD_S * rate) as u64;
        for _ in 0..64 {
            let played = self.out.played().saturating_sub(self.anchor_played);
            if self.written.saturating_sub(played) >= lead {
                break;
            }
            let mut x = a.read(1024)?;
            if let Some(t) = self.tempo.as_mut() {
                x = t.push(&x)?;
            }
            if self.volume != 1.0 {
                for s in x.iter_mut() {
                    *s *= self.volume;
                }
            }
            if !x.is_empty() {
                self.out.write(&x)?;
                self.written += (x.len() / ch) as u64;
            }
        }
        Ok(())
    }

    /// Put the picture for `pos` in the slot if it changed.
    fn present(&mut self, pos: f64) -> Result<()> {
        let Some(v) = self.video.as_mut() else {
            return Ok(());
        };
        if v.frame_at(pos)?.is_none() {
            return Ok(());
        }
        let t = v.current_time();
        if t == self.shown {
            return Ok(());
        }
        // same position again: no decoding, returns the frame just found
        let Some(f) = v.frame_at(pos)? else { return Ok(()) };
        let (w, h) = self.frame_size;
        let key = (f.format(), f.width(), f.height());
        if self.scaler.as_ref().is_none_or(|(_, k)| *k != key) {
            let ctx = software::scaling::Context::get(
                f.format(),
                f.width(),
                f.height(),
                format::Pixel::BGRA,
                w,
                h,
                software::scaling::Flags::BILINEAR,
            )
            .map_err(|e| Error::Media(e.to_string()))?;
            self.scaler = Some((ctx, key));
        }
        let mut o = frame::Video::empty();
        let (ctx, _) = self.scaler.as_mut().expect("scaler set above");
        ctx.run(f, &mut o).map_err(|e| Error::Media(e.to_string()))?;
        let mut b = BgraFrame::new(w, h, ns(t.unwrap_or(pos)));
        let (src, stride) = (o.data(0), o.stride(0));
        for y in 0..h as usize {
            b.data[y * b.stride..(y + 1) * b.stride].copy_from_slice(&src[y * stride..y * stride + b.stride]);
        }
        self.slot.put(b);
        self.shown = t;
        Ok(())
    }

    fn tick(&mut self) -> Result<()> {
        if self.playing {
            self.fill_audio()?;
            if self.position() >= self.duration {
                self.playing = false;
                self.ended = true;
                self.anchor_pos = self.duration;
                self.out.clear();
            }
        }
        let pos = self.position();
        self.present(pos)?;
        self.finish_subs(false);
        let text = subs::text_at(&self.cues, pos);
        let played = self.out.played().saturating_sub(self.anchor_played);
        let buffered = if self.playing {
            self.written.saturating_sub(played)
        } else {
            0
        };
        let mut sh = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        sh.state = PlayerState {
            playing: self.playing,
            rate: self.rate,
            position: ns(pos),
            duration: ns(self.duration),
            ended: self.ended,
            volume: self.volume,
            audio_track: self.audio_track,
            subtitle_track: self.subtitle_track,
        };
        sh.subtitle = text;
        sh.stats = DebugStats {
            video_frames_held: if self.video.is_some() { 2 } else { 0 },
            audio_buffered_s: buffered as f64 / self.out.rate() as f64,
        };
        Ok(())
    }

    fn run(&mut self, rx: Receiver<Cmd>) {
        loop {
            let first = match rx.recv_timeout(TICK) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let mut syncs = Vec::new();
            let mut cmds: Vec<Cmd> = first.into_iter().chain(rx.try_iter()).collect();
            // a command's effect must be visible before the next one reads the position
            for c in cmds.drain(..) {
                match c {
                    Cmd::Sync(tx) => syncs.push(tx),
                    c => {
                        if let Err(e) = self.handle(c) {
                            eprintln!("player: {e}");
                        }
                    }
                }
            }
            if !syncs.is_empty() {
                self.finish_subs(true);
            }
            if let Err(e) = self.tick() {
                eprintln!("player: {e}");
            }
            for s in syncs {
                let _ = s.send(());
            }
        }
    }
}

fn probe_best_audio(src: &MediaSource) -> Option<usize> {
    let ictx = src.open().ok()?;
    ictx.streams().best(ff::media::Type::Audio).map(|s| s.index())
}
