//! Recording a session to disk: journal, camera (H.264 in Matroska), microphone (FLAC in Matroska)
//! and `session.json`. Matroska stays readable when the process dies mid-recording.
use crate::capture::{AudioCapture, AudioFormat, CapturedAudio, CapturedFrame, VideoCapture, VideoFormat};
use crate::journal::{Entry, Event, JournalWriter};
use ff::{Rational, format};
use ffmpeg_next as ff;
use rs_core::time::Ns;
use rs_core::{Error, Result};
use rs_media::{MediaSource, encode, probe};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, sync_channel};

/// What the simulated user does: events with explicit source positions, on the session clock.
/// The recorder adds `SessionStart` at 0 and `Stop` at `end`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Script {
    pub end: Ns,
    pub events: Vec<Entry>,
}

impl Script {
    pub fn from_json(s: &str) -> Result<Script> {
        let sc: Script = serde_json::from_str(s).map_err(|e| Error::InvalidInput(format!("script: {e}")))?;
        sc.validate()?;
        Ok(sc)
    }

    pub fn validate(&self) -> Result<()> {
        if self.end <= Ns::ZERO {
            return Err(Error::InvalidInput("script end must be > 0".into()));
        }
        let mut prev = Ns::ZERO;
        for e in &self.events {
            if e.t < prev || e.t > self.end {
                return Err(Error::InvalidInput(format!(
                    "script event at {:?} out of order or range",
                    e.t
                )));
            }
            if matches!(e.ev, Event::SessionStart | Event::Stop) {
                return Err(Error::InvalidInput(
                    "SessionStart/Stop are added by the recorder".into(),
                ));
            }
            prev = e.t;
        }
        Ok(())
    }
}

/// Metadata written next to the captures (`session.json`, version 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionMeta {
    pub version: u32,
    pub source: String,
    pub source_sha256: Option<String>,
    pub source_duration: Ns,
    /// Session-clock time of the first camera frame / mic sample (file time 0).
    pub camera_start: Ns,
    pub mic_start: Ns,
    pub camera: (u32, u32, u32, u32), // width, height, fps num, fps den
    pub mic: (u32, u16),              // rate, channels
    pub created_unix_s: u64,
}

/// A recorded session directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionDir {
    pub root: PathBuf,
}

impl SessionDir {
    pub fn camera(&self) -> PathBuf {
        self.root.join("camera.mkv")
    }
    pub fn mic(&self) -> PathBuf {
        self.root.join("mic.mkv")
    }
    pub fn journal(&self) -> PathBuf {
        self.root.join("journal.jsonl")
    }
    pub fn meta_path(&self) -> PathBuf {
        self.root.join("session.json")
    }
    pub fn meta(&self) -> Result<SessionMeta> {
        let s = std::fs::read_to_string(self.meta_path())?;
        let m: SessionMeta =
            serde_json::from_str(&s).map_err(|e| Error::InvalidInput(format!("session.json: {e}")))?;
        if m.version != 1 {
            return Err(Error::Unsupported(format!("session.json version {}", m.version)));
        }
        Ok(m)
    }
}

/// SHA-256 of a file, streamed.
pub fn sha256_file(p: &Path) -> Result<String> {
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn paused_intervals(entries: &[Entry]) -> Vec<(Ns, Ns)> {
    let mut out = Vec::new();
    let mut since = None;
    for e in entries {
        match e.ev {
            Event::SessionPause => since = Some(e.t),
            Event::SessionResume | Event::Stop => {
                if let Some(s) = since.take() {
                    out.push((s, e.t));
                }
            }
            _ => {}
        }
    }
    out
}

fn is_paused(p: &[(Ns, Ns)], t: Ns) -> bool {
    p.iter().any(|&(a, b)| a <= t && t < b)
}

fn mkv_opts() -> ff::Dictionary<'static> {
    let mut o = ff::Dictionary::new();
    o.set("cluster_time_limit", "1000"); // ms: at most ~1 s lost on a crash
    // hand every packet to the OS at once, so a killed process loses only the open cluster
    o.set("flush_packets", "1");
    o
}

/// The camera file, open and ready for frames: the file is created, x264 opened and the
/// header written. Opening takes long enough (a few hundred ms on a slow machine) that a
/// camera started first fills its queue and drops frames, so the live recorder opens this
/// before it reads the camera.
pub(crate) struct CameraWriter {
    octx: format::context::Output,
    enc: ff::encoder::Video,
    os: encode::OutStream,
}

impl CameraWriter {
    pub(crate) fn open(path: &Path, fmt: VideoFormat) -> Result<CameraWriter> {
        rs_media::init();
        let mut octx = format::output_as(path, "matroska").map_err(|e| Error::Media(e.to_string()))?;
        let mut xo = ff::Dictionary::new();
        xo.set("preset", "veryfast");
        xo.set("crf", "20");
        let tb = Rational(1, 1000);
        let rate = Rational(fmt.fps.0 as i32, fmt.fps.1 as i32);
        let (enc, os) = encode::video_encoder(&mut octx, "libx264", fmt.width, fmt.height, tb, rate, xo)?;
        octx.write_header_with(mkv_opts())
            .map_err(|e| Error::Media(e.to_string()))?;
        Ok(CameraWriter { octx, enc, os })
    }

    /// Encode frames until `rx` closes; `on_first` gets the first frame's session time as soon
    /// as it arrives (file time 0). Returns that time.
    pub(crate) fn run(
        mut self,
        rx: Receiver<CapturedFrame>,
        on_first: &mut dyn FnMut(Ns),
    ) -> Result<Option<Ns>> {
        let mut first: Option<Ns> = None;
        let mut last_pts = i64::MIN;
        for cf in rx {
            if first.is_none() {
                on_first(cf.t);
            }
            let start = *first.get_or_insert(cf.t);
            let pts = (cf.t - start).as_millis();
            if pts <= last_pts {
                continue; // never send non-increasing timestamps to the encoder
            }
            last_pts = pts;
            let mut f = cf.frame;
            f.set_pts(Some(pts));
            encode::encode(&mut self.enc, &self.os, Some(&f), &mut self.octx)?;
        }
        encode::encode(&mut self.enc, &self.os, None, &mut self.octx)?;
        self.octx
            .write_trailer()
            .map_err(|e| Error::Media(e.to_string()))?;
        Ok(first)
    }
}

/// Encode frames to `path` until `rx` closes; `on_first` as for [`CameraWriter::run`].
pub(crate) fn write_camera(
    rx: Receiver<CapturedFrame>,
    path: &Path,
    fmt: VideoFormat,
    on_first: &mut dyn FnMut(Ns),
) -> Result<Option<Ns>> {
    CameraWriter::open(path, fmt)?.run(rx, on_first)
}

struct Fifo {
    ch: usize,
    frame: usize,
    buf: Vec<i16>,
    pts: i64, // sample position of buf[0]
}

/// Encode audio to `path` until `rx` closes (FLAC); `on_first` as for [`write_camera`].
pub(crate) fn write_mic(
    rx: Receiver<CapturedAudio>,
    path: &Path,
    fmt: AudioFormat,
    on_first: &mut dyn FnMut(Ns),
) -> Result<Option<Ns>> {
    rs_media::init();
    let mut octx = format::output_as(path, "matroska").map_err(|e| Error::Media(e.to_string()))?;
    let layout = ff::ChannelLayout::default(fmt.channels as i32);
    let sample = format::Sample::I16(format::sample::Type::Packed);
    let (mut enc, os) = encode::audio_encoder(&mut octx, "flac", fmt.rate, layout, sample, None)?;
    octx.write_header_with(mkv_opts())
        .map_err(|e| Error::Media(e.to_string()))?;
    let frame_size = match enc.frame_size() {
        0 => 4608,
        n => n as usize,
    };
    let ch = fmt.channels as usize;
    let mut q = Fifo {
        ch,
        frame: frame_size,
        buf: Vec::new(),
        pts: 0,
    };

    let emit = |q: &mut Fifo, n: usize, enc: &mut ff::encoder::Audio, octx: &mut format::context::Output| {
        let mut f = ff::frame::Audio::new(sample, n, layout);
        f.set_rate(fmt.rate);
        let d = f.data_mut(0);
        for (k, v) in q.buf[..n * q.ch].iter().enumerate() {
            d[k * 2..k * 2 + 2].copy_from_slice(&v.to_ne_bytes());
        }
        f.set_pts(Some(q.pts));
        q.buf.drain(..n * q.ch);
        q.pts += n as i64;
        encode::encode(enc, &os, Some(&f), octx)
    };

    let mut first: Option<Ns> = None;
    for ca in rx {
        if first.is_none() {
            on_first(ca.t);
        }
        let start = *first.get_or_insert(ca.t);
        let pts = ((ca.t - start).0 as i128 * fmt.rate as i128 / 1_000_000_000) as i64;
        if q.buf.is_empty() {
            // never before what is already written (chunk times can step back when the device
            // delivers faster than real time)
            q.pts = pts.max(q.pts);
        } else {
            let gap = pts - (q.pts + (q.buf.len() / ch) as i64);
            if gap > (fmt.rate / 1000) as i64 {
                // A session pause: the gap is silence. Complete the partial frame with silence if
                // the gap allows (FLAC frames must be full-size until the last one), then restart.
                let held = q.buf.len() / ch;
                let pad = (q.frame - held % q.frame) % q.frame;
                if pad as i64 <= gap {
                    q.buf.resize(q.buf.len() + pad * ch, 0);
                    while q.buf.len() >= frame_size * ch {
                        emit(&mut q, frame_size, &mut enc, &mut octx)?;
                    }
                    q.pts = pts;
                } else {
                    q.buf.resize(q.buf.len() + gap as usize * ch, 0);
                }
            }
        }
        let n = ca.frame.samples();
        let d = ca.frame.data(0);
        q.buf
            .extend((0..n * ch).map(|k| i16::from_ne_bytes([d[2 * k], d[2 * k + 1]])));
        while q.buf.len() >= frame_size * ch {
            emit(&mut q, frame_size, &mut enc, &mut octx)?;
        }
    }
    let rest = q.buf.len() / ch;
    if rest > 0 {
        emit(&mut q, rest, &mut enc, &mut octx)?;
    }
    encode::encode(&mut enc, &os, None, &mut octx)?;
    octx.write_trailer().map_err(|e| Error::Media(e.to_string()))?;
    Ok(first)
}

pub(crate) fn joined<T>(r: std::thread::Result<Result<T>>) -> Result<T> {
    r.map_err(|_| Error::Media("capture thread panicked".into()))?
}

/// Record a scripted session into `dir` (created; must not already hold a session).
pub fn record(
    script: &Script,
    source: &MediaSource,
    dir: &Path,
    mut cam: Box<dyn VideoCapture>,
    mut mic: Box<dyn AudioCapture>,
) -> Result<SessionDir> {
    script.validate()?;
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
    let (src_name, src_sha) = match source {
        MediaSource::File(p) => (p.display().to_string(), Some(sha256_file(p)?)),
        MediaSource::Url(u) => (u.to_string(), None),
    };

    let mut entries = vec![Entry {
        t: Ns::ZERO,
        ev: Event::SessionStart,
    }];
    entries.extend(script.events.iter().copied());
    entries.push(Entry {
        t: script.end,
        ev: Event::Stop,
    });
    let mut jw = JournalWriter::create(&sd.journal())?;
    for e in &entries {
        jw.append(e)?;
    }
    drop(jw);
    let paused = paused_intervals(&entries);

    let (vfmt, afmt) = (cam.format(), mic.format());
    let (cam_path, mic_path) = (sd.camera(), sd.mic());
    let (cam_start, mic_start) = std::thread::scope(|s| -> Result<(Option<Ns>, Option<Ns>)> {
        let (vtx, vrx) = sync_channel::<CapturedFrame>(8);
        let (atx, arx) = sync_channel::<CapturedAudio>(32);
        let p = &paused;
        let vprod = s.spawn(move || -> Result<()> {
            while let Some(f) = cam.next_frame()? {
                if !is_paused(p, f.t) && vtx.send(f).is_err() {
                    break;
                }
            }
            Ok(())
        });
        let aprod = s.spawn(move || -> Result<()> {
            while let Some(c) = mic.next_chunk()? {
                if !is_paused(p, c.t) && atx.send(c).is_err() {
                    break;
                }
            }
            Ok(())
        });
        let vw = s.spawn(move || write_camera(vrx, &cam_path, vfmt, &mut |_| {}));
        let aw = s.spawn(move || write_mic(arx, &mic_path, afmt, &mut |_| {}));
        joined(vprod.join())?;
        joined(aprod.join())?;
        Ok((joined(vw.join())?, joined(aw.join())?))
    })?;

    let meta = SessionMeta {
        version: 1,
        source: src_name,
        source_sha256: src_sha,
        source_duration,
        camera_start: cam_start.ok_or_else(|| Error::Media("camera produced no frames".into()))?,
        mic_start: mic_start.ok_or_else(|| Error::Media("microphone produced no audio".into()))?,
        camera: (vfmt.width, vfmt.height, vfmt.fps.0, vfmt.fps.1),
        mic: (afmt.rate, afmt.channels),
        created_unix_s: unix_now(),
    };
    write_meta(&sd, &meta)?;
    Ok(sd)
}

/// Write `session.json` atomically.
pub(crate) fn write_meta(sd: &SessionDir, meta: &SessionMeta) -> Result<()> {
    let tmp = sd.root.join("session.json.tmp");
    std::fs::write(
        &tmp,
        serde_json::to_vec_pretty(meta).map_err(|e| Error::Media(e.to_string()))?,
    )?;
    std::fs::rename(&tmp, sd.meta_path())?;
    Ok(())
}

/// Seconds since the Unix epoch (0 if the clock is before it).
pub(crate) fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(t_ms: i64, n: usize) -> CapturedAudio {
        let mut frame = ff::frame::Audio::new(
            format::Sample::I16(format::sample::Type::Packed),
            n,
            ff::ChannelLayout::MONO,
        );
        frame.set_rate(48_000);
        frame.data_mut(0).fill(0);
        CapturedAudio {
            t: Ns::from_millis(t_ms),
            frame,
        }
    }

    /// A device that delivers faster than real time makes the mapper move chunk times backwards
    /// (lab: ALSA `null`); the mic file must still be written.
    #[test]
    fn mic_chunk_times_going_backwards_are_written() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        // whole FLAC frames, so the writer's buffer is empty when the next chunk arrives
        for t in [0, 96, 50, 60, 200] {
            tx.send(chunk(t, 4608)).unwrap();
        }
        drop(tx);
        let path = dir.path().join("mic.mkv");
        let first = write_mic(
            rx,
            &path,
            AudioFormat {
                rate: 48_000,
                channels: 1,
            },
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(first, Some(Ns(0)));
        assert!(std::fs::metadata(&path).unwrap().len() > 0);
    }
}
