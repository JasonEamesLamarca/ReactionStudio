//! Microphone capture through cpal.
//!
//! The cpal stream lives on its own thread (streams are not `Send` on every backend). Its callback
//! only copies: samples into a lock-free ring (4 s), and per callback a (frames so far, session
//! time) observation into a second ring. The reader (`next_chunk`) applies gain with counted
//! clipping, updates the meter, converts to the wanted rate/channels as s16 and stamps each 10 ms
//! chunk. The device clock is the sample counter: chunk times advance exactly with the samples
//! and the `Mapper` ties them to the session clock (see `timing`).
use crate::timing::Mapper;
use ffmpeg_next as ff;
use rs_core::time::Ns;
use rs_core::{Error, Result};
use rs_session::capture::{AudioCapture, AudioFormat, CapturedAudio};
use rs_session::clock::Clock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
pub struct MicSpec {
    /// Device id or name as `list_mics` gives it; `None` = the system default input.
    pub device: Option<String>,
    pub want: AudioFormat,
    pub gain_db: f32,
}

/// Level of the most recent 10 ms chunk after gain, plus a running clip count.
#[derive(Debug)]
pub struct Meter {
    peak: AtomicU32,
    rms: AtomicU32,
    clipped: AtomicU64,
}

const FLOOR_DB: f32 = -120.0;

impl Default for Meter {
    fn default() -> Self {
        Meter {
            peak: AtomicU32::new(FLOOR_DB.to_bits()),
            rms: AtomicU32::new(FLOOR_DB.to_bits()),
            clipped: AtomicU64::new(0),
        }
    }
}

fn to_db(x: f32) -> f32 {
    if x <= 0.0 {
        FLOOR_DB
    } else {
        (20.0 * x.log10()).max(FLOOR_DB)
    }
}

impl Meter {
    pub fn peak_db(&self) -> f32 {
        f32::from_bits(self.peak.load(Ordering::Relaxed))
    }
    pub fn rms_db(&self) -> f32 {
        f32::from_bits(self.rms.load(Ordering::Relaxed))
    }
    /// Samples that exceeded full scale after gain (held at full scale, never wrapped).
    pub fn clipped(&self) -> u64 {
        self.clipped.load(Ordering::Relaxed)
    }
    fn update(&self, x: &[f32], clipped: u64) {
        let peak = x.iter().fold(0f32, |m, v| m.max(v.abs()));
        let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt();
        self.peak.store(to_db(peak).to_bits(), Ordering::Relaxed);
        self.rms.store(to_db(rms).to_bits(), Ordering::Relaxed);
        self.clipped.fetch_add(clipped, Ordering::Relaxed);
    }
}

struct Status {
    failed: Mutex<Option<String>>,
    overruns: AtomicU64,
    /// Glitches the backend reported while the stream kept running (cpal `ErrorKind::Xrun`).
    xruns: AtomicU64,
    closed: AtomicBool,
}

/// Error callback of the cpal stream. cpal keeps the stream running after an xrun (a WASAPI data
/// discontinuity, an ALSA overrun) and after a default-device reroute: those are counted or
/// ignored. Anything else ends the recording; the first such error is the one reported.
fn on_stream_error(status: &Status, e: cpal::Error) {
    match e.kind() {
        cpal::ErrorKind::Xrun => {
            status.xruns.fetch_add(1, Ordering::Relaxed);
        }
        cpal::ErrorKind::DeviceChanged => {}
        _ => {
            let mut f = status.failed.lock().unwrap_or_else(|e| e.into_inner());
            f.get_or_insert_with(|| e.to_string());
        }
    }
}

pub struct MicCapture {
    want: AudioFormat,
    dev_rate: u32,
    dev_ch: u16,
    gain: f32,
    samples: rtrb::Consumer<f32>,
    marks: rtrb::Consumer<(u64, i64)>,
    status: Arc<Status>,
    meter: Arc<Meter>,
    mapper: Mapper,
    /// Device frames handed out so far.
    read: u64,
    swr: Option<ff::software::resampling::Context>,
    stop: Option<std::sync::mpsc::Sender<()>>,
}

fn io(msg: String) -> Error {
    Error::Io(std::io::Error::other(msg))
}

fn find_device(host: &cpal::Host, want: Option<&str>) -> Result<cpal::Device> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let Some(want) = want else {
        return host
            .default_input_device()
            .ok_or_else(|| Error::Unsupported("no default microphone".into()));
    };
    let devices = host
        .input_devices()
        .map_err(|e| io(format!("microphones: {e}")))?;
    for d in devices {
        let Ok(id) = d.id() else { continue };
        let name = d.description().map(|x| x.name().to_string()).ok();
        if id.to_string() == want || id.id() == want || name.as_deref() == Some(want) {
            return Ok(d);
        }
    }
    Err(Error::Unsupported(format!("no microphone named {want}")))
}

/// The wanted rate and channels when the device offers them (f32 or i16), else its default.
fn pick_config(dev: &cpal::Device, want: AudioFormat) -> Result<(cpal::StreamConfig, cpal::SampleFormat)> {
    use cpal::traits::DeviceTrait;
    if let Ok(cfgs) = dev.supported_input_configs() {
        let mut best: Option<cpal::SupportedStreamConfig> = None;
        for c in cfgs {
            let fits = c.channels() == want.channels
                && (c.min_sample_rate()..=c.max_sample_rate()).contains(&want.rate)
                && matches!(
                    c.sample_format(),
                    cpal::SampleFormat::F32 | cpal::SampleFormat::I16
                );
            if fits
                && best
                    .as_ref()
                    .is_none_or(|b| b.sample_format() != cpal::SampleFormat::F32)
            {
                best = Some(c.with_sample_rate(want.rate));
            }
        }
        if let Some(b) = best {
            return Ok((b.config(), b.sample_format()));
        }
    }
    let d = dev
        .default_input_config()
        .map_err(|e| io(format!("microphone config: {e}")))?;
    match d.sample_format() {
        cpal::SampleFormat::F32 | cpal::SampleFormat::I16 => Ok((d.config(), d.sample_format())),
        f => Err(Error::Unsupported(format!("microphone sample format {f:?}"))),
    }
}

trait ToF32: Copy {
    fn f(self) -> f32;
}
impl ToF32 for f32 {
    fn f(self) -> f32 {
        self
    }
}
impl ToF32 for i16 {
    fn f(self) -> f32 {
        self as f32 / 32768.0
    }
}

struct Producer {
    samples: rtrb::Producer<f32>,
    marks: rtrb::Producer<(u64, i64)>,
    frames: u64,
    ch: usize,
    clock: Arc<dyn Clock>,
    status: Arc<Status>,
}

impl Producer {
    fn push<T: ToF32>(&mut self, data: &[T]) {
        let now = self.clock.now().0;
        let frames = data.len() / self.ch;
        if self.samples.slots() < frames * self.ch {
            // reader is 4 s behind: drop this buffer, keep the sample clock continuous
            self.status.overruns.fetch_add(1, Ordering::Relaxed);
            return;
        }
        for &s in &data[..frames * self.ch] {
            let _ = self.samples.push(s.f());
        }
        self.frames += frames as u64;
        let _ = self.marks.push((self.frames, now));
    }
}

/// Device id of the software test microphone: a paced 1 kHz tone at -12 dBFS, delivered through
/// the same path as a real device (rings, timestamps, gain, meter). For tests on machines without
/// a sound device; never listed by `list_mics`.
pub const TEST_MIC: &str = "test";

/// Feed `p` a 1 kHz tone in 10 ms buffers, paced to real time, until `stop` says so.
fn run_test_tone(p: &mut Producer, rate: u32, stop: &std::sync::mpsc::Receiver<()>) {
    let per = (rate / 100) as usize;
    let step = std::f32::consts::TAU * 1000.0 / rate as f32;
    let (start, mut phase, mut sent) = (std::time::Instant::now(), 0f32, 0u64);
    let mut buf = vec![0f32; per];
    loop {
        // the next buffer is due when its last sample has "been recorded"
        let due = start + Duration::from_secs_f64((sent + per as u64) as f64 / rate as f64);
        // sleep, not recv_timeout: on Windows only sleep uses a high-resolution timer, and a
        // 15.6 ms wake-up jitter would deliver the tone in bursts, unlike a real device
        std::thread::sleep(due.saturating_duration_since(std::time::Instant::now()));
        match stop.try_recv() {
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            _ => return,
        }
        for s in &mut buf {
            *s = 0.25 * phase.sin();
            phase = (phase + step) % std::f32::consts::TAU;
        }
        p.push(&buf);
        sent += per as u64;
    }
}

impl MicCapture {
    pub fn open(spec: &MicSpec, clock: Arc<dyn Clock>) -> Result<MicCapture> {
        rs_media::init();
        if spec.want.rate == 0 || spec.want.channels == 0 {
            return Err(Error::InvalidInput("microphone format".into()));
        }
        let status = Arc::new(Status {
            failed: Mutex::new(None),
            overruns: AtomicU64::new(0),
            xruns: AtomicU64::new(0),
            closed: AtomicBool::new(false),
        });
        let (ready_tx, ready_rx) =
            std::sync::mpsc::channel::<Result<(u32, u16, rtrb::Consumer<f32>, rtrb::Consumer<(u64, i64)>)>>();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let (st, sp) = (status.clone(), spec.clone());
        std::thread::Builder::new()
            .name("rs-mic".into())
            .spawn(move || {
                use cpal::traits::{DeviceTrait, StreamTrait};
                if sp.device.as_deref() == Some(TEST_MIC) {
                    let rate = 48000;
                    let (sp_tx, sc_rx) = rtrb::RingBuffer::<f32>::new(rate as usize * 4);
                    let (mp_tx, mc_rx) = rtrb::RingBuffer::<(u64, i64)>::new(4096);
                    let mut p = Producer {
                        samples: sp_tx,
                        marks: mp_tx,
                        frames: 0,
                        ch: 1,
                        clock,
                        status: st.clone(),
                    };
                    let _ = ready_tx.send(Ok((rate, 1, sc_rx, mc_rx)));
                    run_test_tone(&mut p, rate, &stop_rx);
                    st.closed.store(true, Ordering::SeqCst);
                    return;
                }
                let build = || -> Result<_> {
                    let host = cpal::default_host();
                    let dev = find_device(&host, sp.device.as_deref())?;
                    let (cfg, fmt) = pick_config(&dev, sp.want)?;
                    let (rate, ch) = (cfg.sample_rate, cfg.channels);
                    let cap = rate as usize * ch as usize * 4;
                    let (sp_tx, sc_rx) = rtrb::RingBuffer::<f32>::new(cap);
                    let (mp_tx, mc_rx) = rtrb::RingBuffer::<(u64, i64)>::new(4096);
                    let mut p = Producer {
                        samples: sp_tx,
                        marks: mp_tx,
                        frames: 0,
                        ch: ch as usize,
                        clock,
                        status: st.clone(),
                    };
                    let st2 = st.clone();
                    let on_err = move |e: cpal::Error| on_stream_error(&st2, e);
                    let stream = match fmt {
                        cpal::SampleFormat::I16 => dev.build_input_stream(
                            cfg,
                            move |d: &[i16], _: &cpal::InputCallbackInfo| p.push(d),
                            on_err,
                            None,
                        ),
                        _ => dev.build_input_stream(
                            cfg,
                            move |d: &[f32], _: &cpal::InputCallbackInfo| p.push(d),
                            on_err,
                            None,
                        ),
                    }
                    .map_err(|e| io(format!("open microphone: {e}")))?;
                    stream.play().map_err(|e| io(format!("start microphone: {e}")))?;
                    Ok((stream, rate, ch, sc_rx, mc_rx))
                };
                match build() {
                    Ok((stream, rate, ch, s, m)) => {
                        let _ = ready_tx.send(Ok((rate, ch, s, m)));
                        let _ = stop_rx.recv();
                        drop(stream);
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
                st.closed.store(true, Ordering::SeqCst);
            })
            .map_err(Error::Io)?;
        let (dev_rate, dev_ch, samples, marks) = ready_rx
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| io("microphone did not open within 10 s".into()))??;
        let swr = if (dev_rate, dev_ch) == (spec.want.rate, spec.want.channels) {
            None
        } else {
            Some(
                ff::software::resampling::Context::get(
                    ff::format::Sample::F32(ff::format::sample::Type::Packed),
                    ff::ChannelLayout::default(dev_ch as i32),
                    dev_rate,
                    ff::format::Sample::I16(ff::format::sample::Type::Packed),
                    ff::ChannelLayout::default(spec.want.channels as i32),
                    spec.want.rate,
                )
                .map_err(|e| Error::Media(format!("microphone resampler: {e}")))?,
            )
        };
        Ok(MicCapture {
            want: spec.want,
            dev_rate,
            dev_ch,
            gain: 10f32.powf(spec.gain_db / 20.0),
            samples,
            marks,
            status,
            meter: Arc::new(Meter::default()),
            mapper: Mapper::new(),
            read: 0,
            swr,
            stop: Some(stop_tx),
        })
    }

    pub fn meter(&self) -> Arc<Meter> {
        self.meter.clone()
    }

    /// Sample clock against the session clock, ppm (positive: device fast).
    pub fn drift_ppm(&self) -> f64 {
        self.mapper.drift_ppm()
    }

    /// Device buffers lost because the reader fell 4 s behind.
    pub fn overruns(&self) -> u64 {
        self.status.overruns.load(Ordering::Relaxed)
    }

    /// Glitches the audio backend reported (lost device buffers) while the stream kept running.
    pub fn xruns(&self) -> u64 {
        self.status.xruns.load(Ordering::Relaxed)
    }

    fn device_us(&self, frames: u64) -> i64 {
        (frames as i128 * 1_000_000 / self.dev_rate as i128) as i64
    }

    fn drain_marks(&mut self) {
        while let Ok((frames, obs)) = self.marks.pop() {
            let us = self.device_us(frames);
            self.mapper.observe(us, Ns(obs));
        }
    }

    fn failure(&self) -> Option<String> {
        self.status
            .failed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn s16_frame(&self, x: &[f32], ch: u16, rate: u32) -> ff::frame::Audio {
        let n = x.len() / ch as usize;
        let mut f = ff::frame::Audio::new(
            ff::format::Sample::I16(ff::format::sample::Type::Packed),
            n,
            ff::ChannelLayout::default(ch as i32),
        );
        f.set_rate(rate);
        let d = f.data_mut(0);
        for (o, s) in d.as_chunks_mut::<2>().0.iter_mut().zip(x) {
            let v = (s * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
            o.copy_from_slice(&v.to_le_bytes());
        }
        f
    }
}

impl AudioCapture for MicCapture {
    fn format(&self) -> AudioFormat {
        self.want
    }

    fn next_chunk(&mut self) -> Result<Option<CapturedAudio>> {
        let chunk = (self.dev_rate / 100).max(1) as usize;
        let ch = self.dev_ch as usize;
        let waited = Instant::now();
        loop {
            self.drain_marks();
            if self.samples.slots() >= chunk * ch && self.mapper.is_anchored() {
                break;
            }
            if let Some(e) = self.failure() {
                return Err(io(format!("microphone: {e}")));
            }
            if self.status.closed.load(Ordering::SeqCst) {
                return Ok(None);
            }
            if waited.elapsed() > Duration::from_secs(5) {
                return Err(io("microphone delivered nothing for 5 s".into()));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut x = Vec::with_capacity(chunk * ch);
        let rc = self
            .samples
            .read_chunk(chunk * ch)
            .map_err(|e| io(format!("microphone ring: {e}")))?;
        x.extend(rc);
        let mut clipped = 0u64;
        for s in &mut x {
            let v = *s * self.gain;
            if v.abs() > 1.0 {
                clipped += 1;
            }
            *s = v.clamp(-1.0, 1.0);
        }
        self.meter.update(&x, clipped);
        let t = self.mapper.map(self.device_us(self.read));
        self.read += chunk as u64;
        let frame = match self.swr.as_mut() {
            None => self.s16_frame(&x, self.dev_ch, self.dev_rate),
            Some(swr) => {
                let mut src = ff::frame::Audio::new(
                    ff::format::Sample::F32(ff::format::sample::Type::Packed),
                    chunk,
                    ff::ChannelLayout::default(self.dev_ch as i32),
                );
                src.set_rate(self.dev_rate);
                for (o, s) in src.data_mut(0).as_chunks_mut::<4>().0.iter_mut().zip(&x) {
                    o.copy_from_slice(&s.to_le_bytes());
                }
                let mut out = ff::frame::Audio::empty();
                swr.run(&src, &mut out)
                    .map_err(|e| Error::Media(format!("microphone resample: {e}")))?;
                out
            }
        };
        if frame.samples() == 0 {
            // the resampler is still filling its delay line
            return self.next_chunk();
        }
        Ok(Some(CapturedAudio { t, frame }))
    }
}

impl Drop for MicCapture {
    fn drop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status() -> Status {
        Status {
            failed: Mutex::new(None),
            overruns: AtomicU64::new(0),
            xruns: AtomicU64::new(0),
            closed: AtomicBool::new(false),
        }
    }

    fn failed(st: &Status) -> Option<String> {
        st.failed.lock().unwrap().clone()
    }

    /// cpal reports a lost buffer (WASAPI data discontinuity, ALSA xrun) as `ErrorKind::Xrun`
    /// and keeps the stream running: a glitch, counted, not the end of the recording.
    #[test]
    fn xrun_is_counted_not_fatal() {
        let st = status();
        on_stream_error(&st, cpal::Error::from(cpal::ErrorKind::Xrun));
        on_stream_error(&st, cpal::Error::from(cpal::ErrorKind::Xrun));
        assert_eq!(failed(&st), None);
        assert_eq!(st.xruns.load(Ordering::Relaxed), 2);
    }

    /// A rerouted default device keeps streaming too.
    #[test]
    fn device_change_is_not_fatal() {
        let st = status();
        on_stream_error(&st, cpal::Error::from(cpal::ErrorKind::DeviceChanged));
        assert_eq!(failed(&st), None);
    }

    #[test]
    fn lost_device_is_fatal() {
        let st = status();
        on_stream_error(&st, cpal::Error::from(cpal::ErrorKind::DeviceNotAvailable));
        on_stream_error(&st, cpal::Error::from(cpal::ErrorKind::StreamInvalidated));
        let f = failed(&st).expect("failure recorded");
        assert!(f.contains("not available"), "first failure kept: {f}");
    }
}
