//! Simulated devices for deterministic tests and `session record --simulate`.
//! The camera shows the session frame index as a barcode; the mic beeps at every whole session second.
use crate::capture::{AudioCapture, AudioFormat, CapturedAudio, CapturedFrame, VideoCapture, VideoFormat};
use crate::clock::Clock;
use ffmpeg_next as ff;
use rs_core::Result;
use rs_core::time::Ns;
use std::sync::Arc;
use std::time::Duration;

pub struct SimCamera {
    fmt: VideoFormat,
    next: u64,
    start: Ns,
    end: Ns,
}

impl SimCamera {
    /// Frames at `start + i/fps` until `end` (exclusive).
    pub fn new(width: u32, height: u32, fps: (u32, u32), start: Ns, end: Ns) -> Self {
        SimCamera {
            fmt: VideoFormat { width, height, fps },
            next: 0,
            start,
            end,
        }
    }
}

impl VideoCapture for SimCamera {
    fn format(&self) -> VideoFormat {
        self.fmt
    }
    fn next_frame(&mut self) -> Result<Option<CapturedFrame>> {
        let (n, d) = self.fmt.fps;
        let t = self.start + Ns((self.next as i128 * 1_000_000_000 * d as i128 / n as i128) as i64);
        if t >= self.end {
            return Ok(None);
        }
        // barcode = session frame index (time-based, so it survives start offsets)
        let den = d as i128 * 1_000_000_000;
        let index = ((t.0 as i128 * n as i128 + den / 2) / den) as u32; // rounded: t is truncated to ns
        let mut f = ff::frame::Video::new(ff::format::Pixel::YUV420P, self.fmt.width, self.fmt.height);
        let stride = f.stride(0);
        f.data_mut(0).fill(60);
        f.data_mut(1).fill(128);
        f.data_mut(2).fill(128);
        rs_media::barcode::draw(
            f.data_mut(0),
            stride,
            0,
            0,
            self.fmt.width as usize,
            self.fmt.height as usize,
            index,
        );
        self.next += 1;
        Ok(Some(CapturedFrame { t, frame: f }))
    }
}

pub struct SimMic {
    fmt: AudioFormat,
    tone_hz: f64,
    period_s: f64,
    beep_s: f64,
    /// Mono samples at the mic rate, mixed in starting at `clip_at` (session time).
    clip: Vec<f32>,
    clip_at: Ns,
    next: u64,
    start: Ns,
    end: Ns,
}

pub const SIM_MIC_CHUNK: usize = 960; // 20 ms at 48 kHz

impl SimMic {
    pub fn new(rate: u32, channels: u16, tone_hz: f32, start: Ns, end: Ns) -> Self {
        SimMic {
            fmt: AudioFormat { rate, channels },
            tone_hz: tone_hz as f64,
            period_s: 1.0,
            beep_s: 0.1,
            clip: Vec::new(),
            clip_at: Ns::ZERO,
            next: 0,
            start,
            end,
        }
    }

    /// Beep for `beep_ms` at the start of every `period_s` of session time (default 1 s / 100 ms).
    pub fn with_pattern(mut self, period_s: f64, beep_ms: u32) -> Self {
        self.period_s = period_s;
        self.beep_s = beep_ms as f64 / 1000.0;
        self
    }

    /// Mix `clip` (mono, at the mic rate, -1..1) in at session time `at`, e.g. recorded speech.
    pub fn with_clip(mut self, clip: Vec<f32>, at: Ns) -> Self {
        self.clip = clip;
        self.clip_at = at;
        self
    }

    fn value(&self, session_t: f64) -> i16 {
        let in_beep = self.beep_s > 0.0 && session_t.rem_euclid(self.period_s) < self.beep_s;
        let mut v = if in_beep {
            0.25 * (2.0 * std::f64::consts::PI * self.tone_hz * session_t).sin()
        } else {
            0.0
        };
        let k = ((session_t - self.clip_at.as_secs_f64()) * self.fmt.rate as f64).round();
        if k >= 0.0 && (k as usize) < self.clip.len() {
            v += self.clip[k as usize] as f64;
        }
        (v.clamp(-1.0, 1.0) * 32767.0) as i16
    }
}

impl AudioCapture for SimMic {
    fn format(&self) -> AudioFormat {
        self.fmt
    }
    fn next_chunk(&mut self) -> Result<Option<CapturedAudio>> {
        let rate = self.fmt.rate as i128;
        let t = self.start + Ns((self.next as i128 * 1_000_000_000 / rate) as i64);
        if t >= self.end {
            return Ok(None);
        }
        let ch = self.fmt.channels as usize;
        let mut f = ff::frame::Audio::new(
            ff::format::Sample::I16(ff::format::sample::Type::Packed),
            SIM_MIC_CHUNK,
            ff::ChannelLayout::default(ch as i32),
        );
        f.set_rate(self.fmt.rate);
        let base = self.next;
        let vals: Vec<i16> = (0..SIM_MIC_CHUNK)
            .map(|k| self.value(t.as_secs_f64() + k as f64 / self.fmt.rate as f64))
            .collect();
        // packed multi-channel planes are byte buffers in ffmpeg-next; write native-endian i16
        let data = f.data_mut(0);
        for (k, v) in vals.iter().enumerate() {
            for c in 0..ch {
                let o = (k * ch + c) * 2;
                data[o..o + 2].copy_from_slice(&v.to_ne_bytes());
            }
        }
        self.next = base + SIM_MIC_CHUNK as u64;
        Ok(Some(CapturedAudio { t, frame: f }))
    }
}

/// A simulated device delivered in real time: each frame or chunk is handed out no earlier than
/// its timestamp on `clock`, like a real device.
pub struct Paced<T> {
    pub inner: T,
    pub clock: Arc<dyn Clock>,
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

impl<T: VideoCapture> VideoCapture for Paced<T> {
    fn format(&self) -> VideoFormat {
        self.inner.format()
    }
    fn next_frame(&mut self) -> Result<Option<CapturedFrame>> {
        let f = self.inner.next_frame()?;
        if let Some(f) = &f {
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

/// The barcode camera for live test recordings: a [`SimCamera`] paced to `clock` whose first
/// frame is the one due when it is first read, like a real camera, which starts delivering when
/// the recorder starts reading it. A camera made earlier would hand out a backlog of frames
/// timed before the session at once.
pub struct LiveSimCamera {
    fmt: VideoFormat,
    end: Ns,
    clock: Arc<dyn Clock>,
    inner: Option<Paced<SimCamera>>,
}

impl LiveSimCamera {
    pub fn new(width: u32, height: u32, fps: (u32, u32), end: Ns, clock: Arc<dyn Clock>) -> Self {
        LiveSimCamera {
            fmt: VideoFormat { width, height, fps },
            end,
            clock,
            inner: None,
        }
    }
}

impl VideoCapture for LiveSimCamera {
    fn format(&self) -> VideoFormat {
        self.fmt
    }
    fn next_frame(&mut self) -> Result<Option<CapturedFrame>> {
        let (fmt, end, clock) = (self.fmt, self.end, &self.clock);
        self.inner
            .get_or_insert_with(|| Paced {
                inner: SimCamera::new(fmt.width, fmt.height, fmt.fps, clock.now(), end),
                clock: clock.clone(),
            })
            .next_frame()
    }
}
