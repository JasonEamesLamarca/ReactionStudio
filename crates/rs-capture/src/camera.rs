//! Camera capture through libavdevice: V4L2 on Linux, or the lavfi `testsrc2` pattern as a
//! stand-in device (paced in real time like a camera).
//!
//! A reader thread demuxes, decodes, converts to YUV420P at the device's size and stamps each
//! frame on the session clock (`Mapper`). Frames wait in a 4-frame queue; when the consumer falls
//! behind the oldest is dropped and counted. Every frame also goes to the preview slot, which
//! never blocks (§19: preview gives way to recording).
use crate::timing::Mapper;
use ffmpeg_next as ff;
use rs_core::time::Ns;
use rs_core::{Error, Result};
use rs_media::slot::{BgraFrame, FrameSlot};
use rs_session::capture::{CapturedFrame, VideoCapture, VideoFormat};
use rs_session::clock::Clock;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const QUEUE: usize = 4;
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// A camera that delivers nothing for this long is treated as failed (a stalled driver would
/// otherwise block the recording, and its Stop, for ever).
const STALL_TIMEOUT: Duration = Duration::from_secs(5);
/// How long closing waits for the reader to release the device.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
/// Consecutive undecodable packets before the camera counts as failed (about 1 s at 30 fps).
const MAX_BAD_PACKETS: u32 = 30;

/// Truncated or corrupt packets (routine on USB webcams, mostly MJPEG) are skipped; only a run of
/// them, or any other decoding error, ends the capture.
#[derive(Debug, Default)]
struct DecodeErrors {
    in_a_row: u32,
}

impl DecodeErrors {
    fn on_error(&mut self, e: ff::Error) -> Result<()> {
        match e {
            ff::Error::InvalidData if self.in_a_row + 1 < MAX_BAD_PACKETS => {
                self.in_a_row += 1;
                Ok(())
            }
            e => Err(ff_err("camera decode", e)),
        }
    }
    fn on_ok(&mut self) {
        self.in_a_row = 0;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CameraBackend {
    V4l2 {
        device: String,
    },
    /// DirectShow device by friendly name (Windows).
    Dshow {
        name: String,
    },
    /// lavfi `testsrc2`: a moving test picture at the wanted size and rate.
    TestPattern,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraSpec {
    pub backend: CameraBackend,
    pub want: VideoFormat,
}

#[derive(Default)]
struct Queue {
    frames: VecDeque<CapturedFrame>,
    /// Set when the reader stops: `Some(None)` = clean end, `Some(Some(e))` = failure.
    end: Option<Option<Error>>,
}

struct Shared {
    q: Mutex<Queue>,
    cv: Condvar,
    dropped: AtomicU64,
    stop: AtomicBool,
    drift_ppm: AtomicU64,
}

pub struct CameraCapture {
    fmt: VideoFormat,
    shared: Arc<Shared>,
    preview: Arc<FrameSlot>,
    reader: Option<std::thread::JoinHandle<()>>,
    stall: Duration,
}

fn ff_err(what: &str, e: ff::Error) -> Error {
    match e {
        ff::Error::Other { errno }
            if [
                libc::ENOENT,
                libc::ENODEV,
                libc::ENXIO,
                libc::EACCES,
                libc::EBUSY,
                libc::EIO,
            ]
            .contains(&errno) =>
        {
            Error::Io(std::io::Error::new(
                std::io::Error::from_raw_os_error(errno).kind(),
                format!("{what}: {e}"),
            ))
        }
        e => Error::Media(format!("{what}: {e}")),
    }
}

fn open_input(spec: &CameraSpec) -> Result<ff::format::context::Input> {
    let (fmt_name, url, mut opts) = match &spec.backend {
        CameraBackend::TestPattern => {
            let w = &spec.want;
            let url = format!(
                "testsrc2=size={}x{}:rate={}/{}",
                w.width, w.height, w.fps.0, w.fps.1
            );
            ("lavfi", url, ff::Dictionary::new())
        }
        CameraBackend::V4l2 { device } => {
            if !std::path::Path::new(device).exists() {
                return Err(Error::Io(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("camera {device} not found"),
                )));
            }
            let w = &spec.want;
            let mut d = ff::Dictionary::new();
            d.set("video_size", &format!("{}x{}", w.width, w.height));
            d.set("framerate", &format!("{}/{}", w.fps.0, w.fps.1));
            #[cfg(target_os = "linux")]
            if let Some(pf) = crate::devices::v4l2_input_format(device, w) {
                d.set("input_format", pf);
            }
            ("video4linux2", device.clone(), d)
        }
        CameraBackend::Dshow { name } => {
            let w = &spec.want;
            let mut d = ff::Dictionary::new();
            d.set("video_size", &format!("{}x{}", w.width, w.height));
            d.set("framerate", &format!("{}/{}", w.fps.0, w.fps.1));
            ("dshow", format!("video={name}"), d)
        }
    };
    opts.set("thread_queue_size", "16");
    let name = std::ffi::CString::new(fmt_name).expect("static name");
    // SAFETY: av_find_input_format returns a static descriptor or null.
    let ptr = unsafe { ff::ffi::av_find_input_format(name.as_ptr()) };
    if ptr.is_null() {
        return Err(Error::Unsupported(format!(
            "this FFmpeg has no {fmt_name} input device"
        )));
    }
    // SAFETY: non-null static AVInputFormat.
    let fmt = unsafe { ff::format::format::Input::wrap(ptr as *mut _) };
    let ctx = match ff::format::open_with(&url, &ff::format::format::Format::Input(fmt), opts) {
        // a DirectShow camera that does not offer the wanted size or rate: its default
        Err(_) if matches!(spec.backend, CameraBackend::Dshow { .. }) => {
            let mut d = ff::Dictionary::new();
            d.set("thread_queue_size", "16");
            // SAFETY: the same non-null static AVInputFormat as above.
            let again = unsafe { ff::format::format::Input::wrap(ptr as *mut _) };
            ff::format::open_with(&url, &ff::format::format::Format::Input(again), d)
        }
        r => r,
    }
    .map_err(|e| ff_err(&format!("open camera {url}"), e))?;
    Ok(ctx.input())
}

impl CameraCapture {
    pub fn open(spec: &CameraSpec, clock: Arc<dyn Clock>) -> Result<CameraCapture> {
        rs_media::init();
        let shared = Arc::new(Shared {
            q: Mutex::new(Queue::default()),
            cv: Condvar::new(),
            dropped: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            drift_ppm: AtomicU64::new(0f64.to_bits()),
        });
        let preview = Arc::new(FrameSlot::default());
        let (tx, rx) = std::sync::mpsc::channel::<Result<VideoFormat>>();
        let (sh, pv, sp) = (shared.clone(), preview.clone(), spec.clone());
        let handle = std::thread::Builder::new()
            .name("rs-camera".into())
            .spawn(move || reader(sp, clock, sh, pv, tx))
            .map_err(Error::Io)?;
        let fmt = match rx.recv_timeout(OPEN_TIMEOUT) {
            Ok(r) => r?,
            Err(_) => {
                shared.stop.store(true, Ordering::SeqCst);
                return Err(Error::Io(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "camera did not open within 10 s",
                )));
            }
        };
        Ok(CameraCapture {
            fmt,
            shared,
            preview,
            reader: Some(handle),
            stall: STALL_TIMEOUT,
        })
    }

    /// How long `next_frame` waits for a frame before failing (default 5 s).
    pub fn set_stall_timeout(&mut self, d: Duration) {
        self.stall = d;
    }

    /// Stop capturing and wait (up to 1 s) for the reader to release the device, so it can be
    /// opened again at once. Returns whether it did; a reader stuck in the driver is left behind.
    pub fn close(mut self) -> bool {
        self.stop_reader()
    }

    fn stop_reader(&mut self) -> bool {
        self.shared.stop.store(true, Ordering::SeqCst);
        let Some(h) = self.reader.take() else {
            return true;
        };
        let until = Instant::now() + CLOSE_TIMEOUT;
        while !h.is_finished() {
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = h.join();
        true
    }

    /// Latest frame for display (BGRA); unread frames are replaced, never queued.
    pub fn preview(&self) -> Arc<FrameSlot> {
        self.preview.clone()
    }

    /// Frames dropped because the consumer fell 4 frames behind.
    pub fn dropped(&self) -> u64 {
        self.shared.dropped.load(Ordering::Relaxed)
    }

    /// Camera clock against the session clock, ppm (positive: camera fast).
    pub fn drift_ppm(&self) -> f64 {
        f64::from_bits(self.shared.drift_ppm.load(Ordering::Relaxed))
    }
}

impl VideoCapture for CameraCapture {
    fn format(&self) -> VideoFormat {
        self.fmt
    }

    fn next_frame(&mut self) -> Result<Option<CapturedFrame>> {
        let mut q = self.shared.q.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(f) = q.frames.pop_front() {
                return Ok(Some(f));
            }
            if let Some(end) = q.end.as_mut() {
                return match end.take() {
                    Some(e) => Err(e),
                    None => Ok(None),
                };
            }
            let (g, timeout) = self
                .shared
                .cv
                .wait_timeout(q, self.stall)
                .unwrap_or_else(|e| e.into_inner());
            q = g;
            if timeout.timed_out() && q.frames.is_empty() && q.end.is_none() {
                return Err(Error::Io(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("camera delivered nothing for {} s", self.stall.as_secs_f64()),
                )));
            }
        }
    }
}

impl Drop for CameraCapture {
    fn drop(&mut self) {
        // the reader notices within one frame; a reader stuck in the driver is waited for 1 s
        // at most, so a stalled device cannot hang us
        self.stop_reader();
    }
}

fn finish(sh: &Shared, r: Result<()>) {
    let mut q = sh.q.lock().unwrap_or_else(|e| e.into_inner());
    q.end = Some(r.err());
    sh.cv.notify_all();
}

fn reader(
    spec: CameraSpec,
    clock: Arc<dyn Clock>,
    sh: Arc<Shared>,
    preview: Arc<FrameSlot>,
    ready: std::sync::mpsc::Sender<Result<VideoFormat>>,
) {
    let setup = (|| -> Result<_> {
        let ictx = open_input(&spec)?;
        let st = ictx
            .streams()
            .best(ff::media::Type::Video)
            .ok_or_else(|| Error::Media("camera has no video stream".into()))?;
        let (idx, tb, rate) = (st.index(), st.time_base(), st.avg_frame_rate());
        let dec = ff::codec::Context::from_parameters(st.parameters())
            .and_then(|c| c.decoder().video())
            .map_err(|e| ff_err("camera decoder", e))?;
        let fps = if rate.numerator() > 0 && rate.denominator() > 0 {
            (rate.numerator() as u32, rate.denominator() as u32)
        } else {
            spec.want.fps
        };
        let fmt = VideoFormat {
            width: dec.width(),
            height: dec.height(),
            fps,
        };
        Ok((ictx, idx, tb, dec, fmt))
    })();
    let (mut ictx, idx, tb, mut dec, fmt) = match setup {
        Ok(v) => v,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let _ = ready.send(Ok(fmt));
    let paced = spec.backend == CameraBackend::TestPattern;
    let r = run(&mut ictx, idx, tb, &mut dec, fmt, paced, &*clock, &sh, &preview);
    finish(&sh, r);
}

#[allow(clippy::too_many_arguments)]
fn run(
    ictx: &mut ff::format::context::Input,
    idx: usize,
    tb: ff::Rational,
    dec: &mut ff::decoder::Video,
    fmt: VideoFormat,
    paced: bool,
    clock: &dyn Clock,
    sh: &Shared,
    preview: &FrameSlot,
) -> Result<()> {
    let mut mapper = Mapper::new();
    let mut to_yuv: Option<(ff::software::scaling::Context, ff::format::Pixel)> = None;
    let mut to_bgra: Option<ff::software::scaling::Context> = None;
    let mut last_t = i64::MIN;
    let start = Instant::now();
    let mut first_us: Option<i64> = None;
    let us = |ts: i64| -> i64 {
        (ts as i128 * tb.numerator() as i128 * 1_000_000 / tb.denominator().max(1) as i128) as i64
    };
    let mut decoded = ff::frame::Video::empty();
    let mut bad = DecodeErrors::default();
    while !sh.stop.load(Ordering::SeqCst) {
        // a fresh packet per read: av_read_frame does not release what the packet held, so a
        // reused one keeps every frame (about 10 MiB/s at 720p)
        let mut pkt = ff::Packet::empty();
        match pkt.read(ictx) {
            Ok(()) => {}
            Err(ff::Error::Eof) => return Ok(()),
            Err(ff::Error::Other { errno }) if errno == libc::EAGAIN => {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            Err(e) => return Err(ff_err("camera read", e)),
        }
        if pkt.stream() != idx {
            continue;
        }
        let dev_us = pkt.pts().or(pkt.dts()).map(us);
        if paced && let Some(d) = dev_us {
            let f = *first_us.get_or_insert(d);
            let due = start + Duration::from_micros((d - f).max(0) as u64);
            // in short steps, so a close is noticed at once
            while let Some(wait) = due.checked_duration_since(Instant::now()) {
                if sh.stop.load(Ordering::SeqCst) {
                    return Ok(());
                }
                std::thread::sleep(wait.min(Duration::from_millis(20)));
            }
        }
        let observed = clock.now();
        match dec.send_packet(&pkt) {
            Ok(()) => bad.on_ok(),
            Err(e) => {
                bad.on_error(e)?;
                continue;
            }
        }
        while dec.receive_frame(&mut decoded).is_ok() {
            let d = decoded.pts().map(us).or(dev_us).unwrap_or(observed.0 / 1000);
            mapper.observe(d, observed);
            sh.drift_ppm
                .store(mapper.drift_ppm().to_bits(), Ordering::Relaxed);
            // frames must reach the writer in order even across a re-anchor
            let t = mapper.map(d).0.max(last_t.saturating_add(1));
            last_t = t;
            let yuv = to_yuv420p(&decoded, fmt, &mut to_yuv)?;
            put_preview(&yuv, Ns(t), &mut to_bgra, preview)?;
            push(sh, CapturedFrame { t: Ns(t), frame: yuv });
        }
    }
    Ok(())
}

fn to_yuv420p(
    src: &ff::frame::Video,
    fmt: VideoFormat,
    sws: &mut Option<(ff::software::scaling::Context, ff::format::Pixel)>,
) -> Result<ff::frame::Video> {
    let (w, h) = (fmt.width, fmt.height);
    if src.format() == ff::format::Pixel::YUV420P && src.width() == w && src.height() == h {
        let mut f = src.clone();
        f.set_pts(None);
        return Ok(f);
    }
    if sws.as_ref().is_none_or(|(_, p)| *p != src.format()) {
        let c = ff::software::scaling::Context::get(
            src.format(),
            src.width(),
            src.height(),
            ff::format::Pixel::YUV420P,
            w,
            h,
            ff::software::scaling::Flags::BILINEAR,
        )
        .map_err(|e| ff_err("camera convert", e))?;
        *sws = Some((c, src.format()));
    }
    let mut out = ff::frame::Video::empty();
    let (c, _) = sws.as_mut().expect("set above");
    c.run(src, &mut out).map_err(|e| ff_err("camera convert", e))?;
    Ok(out)
}

fn put_preview(
    yuv: &ff::frame::Video,
    t: Ns,
    sws: &mut Option<ff::software::scaling::Context>,
    slot: &FrameSlot,
) -> Result<()> {
    let (w, h) = (yuv.width(), yuv.height());
    if sws.is_none() {
        *sws = Some(
            ff::software::scaling::Context::get(
                ff::format::Pixel::YUV420P,
                w,
                h,
                ff::format::Pixel::BGRA,
                w,
                h,
                ff::software::scaling::Flags::BILINEAR,
            )
            .map_err(|e| ff_err("camera preview", e))?,
        );
    }
    let mut out = ff::frame::Video::empty();
    sws.as_mut()
        .expect("set above")
        .run(yuv, &mut out)
        .map_err(|e| ff_err("camera preview", e))?;
    let mut f = BgraFrame::new(w, h, t);
    let (src, stride) = (out.data(0), out.stride(0));
    for y in 0..h as usize {
        let row = &src[y * stride..y * stride + f.stride];
        f.data[y * f.stride..(y + 1) * f.stride].copy_from_slice(row);
    }
    slot.put(f);
    Ok(())
}

fn push(sh: &Shared, f: CapturedFrame) {
    let mut q = sh.q.lock().unwrap_or_else(|e| e.into_inner());
    if q.frames.len() >= QUEUE {
        q.frames.pop_front();
        sh.dropped.fetch_add(1, Ordering::Relaxed);
    }
    q.frames.push_back(f);
    sh.cv.notify_all();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review I6: a corrupt packet now and then (routine on USB webcams) is skipped; only a run
    /// of them, or another kind of error, ends the capture.
    #[test]
    fn isolated_bad_packets_are_skipped() {
        let mut d = DecodeErrors::default();
        for _ in 0..5 {
            assert!(d.on_error(ff::Error::InvalidData).is_ok());
            d.on_ok();
        }
        for _ in 1..MAX_BAD_PACKETS {
            assert!(d.on_error(ff::Error::InvalidData).is_ok());
        }
        assert!(d.on_error(ff::Error::InvalidData).is_err());
        assert!(DecodeErrors::default().on_error(ff::Error::Bug).is_err());
    }
}
