//! Where decoded audio goes. The audio output's progress is the player's master clock.
use rs_core::time::Ns;
use rs_core::{Error, Result};
use rs_session::clock::Clock;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub trait AudioOutput: Send {
    fn rate(&self) -> u32;
    fn channels(&self) -> u16;
    /// Queue interleaved samples for playback.
    fn write(&mut self, interleaved: &[f32]) -> Result<()>;
    /// Frames actually played so far (monotonic, never reset).
    fn played(&self) -> u64;
    /// Drop everything queued but not yet played.
    fn clear(&mut self);
}

struct NullInner {
    rate: u32,
    ch: u16,
    clock: Arc<dyn Clock>,
    written: u64,
    consumed: u64,
    base: u64,
    anchor: Ns,
    /// Channel 0 of the last second written.
    recent: VecDeque<f32>,
}

impl NullInner {
    fn advance(&mut self) {
        let now = self.clock.now();
        let ideal =
            self.base + ((now.0 - self.anchor.0).max(0) as u128 * self.rate as u128 / 1_000_000_000) as u64;
        if ideal >= self.written {
            self.consumed = self.written;
            self.base = self.written;
            self.anchor = now;
        } else {
            self.consumed = ideal;
        }
    }
}

/// An output that plays nothing but consumes samples in real time on the given clock. Used for
/// headless recording and deterministic tests. Clones share the same state.
#[derive(Clone)]
pub struct NullOutput(Arc<Mutex<NullInner>>);

impl NullOutput {
    pub fn new(rate: u32, channels: u16, clock: Arc<dyn Clock>) -> NullOutput {
        let anchor = clock.now();
        NullOutput(Arc::new(Mutex::new(NullInner {
            rate,
            ch: channels,
            clock,
            written: 0,
            consumed: 0,
            base: 0,
            anchor,
            recent: VecDeque::new(),
        })))
    }

    fn inner(&self) -> std::sync::MutexGuard<'_, NullInner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Total frames written.
    pub fn written(&self) -> u64 {
        self.inner().written
    }

    /// Channel 0 of the last `frames` frames written (fewer if less was written).
    pub fn recent(&self, frames: usize) -> Vec<f32> {
        let g = self.inner();
        let n = frames.min(g.recent.len());
        g.recent.iter().skip(g.recent.len() - n).copied().collect()
    }
}

impl AudioOutput for NullOutput {
    fn rate(&self) -> u32 {
        self.inner().rate
    }
    fn channels(&self) -> u16 {
        self.inner().ch
    }
    fn write(&mut self, x: &[f32]) -> Result<()> {
        let mut g = self.inner();
        g.advance();
        let ch = g.ch.max(1) as usize;
        g.written += (x.len() / ch) as u64;
        let cap = g.rate as usize;
        for f in x.chunks_exact(ch) {
            g.recent.push_back(f[0]);
        }
        while g.recent.len() > cap {
            g.recent.pop_front();
        }
        Ok(())
    }
    fn played(&self) -> u64 {
        let mut g = self.inner();
        g.advance();
        g.consumed
    }
    fn clear(&mut self) {
        let mut g = self.inner();
        g.advance();
        g.written = g.consumed;
        g.base = g.consumed;
        g.anchor = g.clock.now();
    }
}

/// The system's default audio output through cpal. The cpal stream lives on its own thread (it is
/// not `Send` on every backend); samples pass through a shared queue.
pub struct CpalOutput {
    rate: u32,
    ch: u16,
    queue: Arc<Mutex<VecDeque<f32>>>,
    consumed: Arc<AtomicU64>,
    latency_frames: Arc<AtomicU64>,
    stop: Option<std::sync::mpsc::Sender<()>>,
}

impl CpalOutput {
    pub fn open_default() -> Result<CpalOutput> {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(u32, u16)>>();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let queue = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let consumed = Arc::new(AtomicU64::new(0));
        let latency = Arc::new(AtomicU64::new(0));
        let (q, c, l) = (queue.clone(), consumed.clone(), latency.clone());
        std::thread::Builder::new()
            .name("rs-audio-out".into())
            .spawn(move || {
                use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
                let err = |e: &dyn std::fmt::Display| {
                    Error::Io(std::io::Error::other(format!("audio output: {e}")))
                };
                let build = || -> Result<(cpal::Stream, u32, u16)> {
                    let host = cpal::default_host();
                    let dev = host
                        .default_output_device()
                        .ok_or_else(|| Error::Unsupported("no audio output device".into()))?;
                    let cfg = dev.default_output_config().map_err(|e| err(&e))?.config();
                    let (rate, ch) = (cfg.sample_rate, cfg.channels);
                    let chu = ch as usize;
                    let stream = dev
                        .build_output_stream(
                            cfg,
                            move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
                                let ts = info.timestamp();
                                let lat = ts.playback.duration_since(ts.callback);
                                l.store((lat.as_secs_f64() * rate as f64) as u64, Ordering::Relaxed);
                                let mut q = q.lock().unwrap_or_else(|e| e.into_inner());
                                let n = data.len().min(q.len());
                                for (d, s) in data.iter_mut().zip(q.drain(..n)) {
                                    *d = s;
                                }
                                data[n..].fill(0.0);
                                c.fetch_add((n / chu) as u64, Ordering::Relaxed);
                            },
                            |e| eprintln!("audio output error: {e}"),
                            None,
                        )
                        .map_err(|e| err(&e))?;
                    stream.play().map_err(|e| err(&e))?;
                    Ok((stream, rate, ch))
                };
                match build() {
                    Ok((stream, rate, ch)) => {
                        let _ = ready_tx.send(Ok((rate, ch)));
                        let _ = stop_rx.recv();
                        drop(stream);
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            })
            .map_err(Error::Io)?;
        let (rate, ch) = ready_rx
            .recv()
            .map_err(|_| Error::Media("audio output thread died".into()))??;
        Ok(CpalOutput {
            rate,
            ch,
            queue,
            consumed,
            latency_frames: latency,
            stop: Some(stop_tx),
        })
    }
}

impl AudioOutput for CpalOutput {
    fn rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u16 {
        self.ch
    }
    fn write(&mut self, x: &[f32]) -> Result<()> {
        self.queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(x.iter().copied());
        Ok(())
    }
    fn played(&self) -> u64 {
        // frames handed to the device minus those still in its buffer
        self.consumed
            .load(Ordering::Relaxed)
            .saturating_sub(self.latency_frames.load(Ordering::Relaxed))
    }
    fn clear(&mut self) {
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

impl Drop for CpalOutput {
    fn drop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
    }
}
