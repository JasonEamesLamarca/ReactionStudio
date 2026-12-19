//! Time-addressed video decoding: the frame on screen at a media time, upright and with square
//! pixels (display transform applied). Used by export and by the player.
use crate::MediaSource;
use ff::{codec, format, frame};
use ffmpeg_next as ff;
use rs_core::{Error, Result};

fn me(e: ff::Error) -> Error {
    Error::Media(e.to_string())
}

/// Returns the frame on screen at a media time, seeking only when the request jumps.
pub struct VideoCursor {
    ictx: format::context::Input,
    stream: usize,
    tb: f64,
    /// Container start time (s), subtracted so media time 0 is the first frame.
    start: f64,
    dec: ff::decoder::Video,
    cur: Option<(f64, frame::Video)>,
    next: Option<(f64, frame::Video)>,
    eof: bool,
    drained: bool,
    /// Rotation / pixel-aspect correction, `None` when the picture is already upright and square.
    display: Option<crate::display::Transformer>,
    /// Display size (after rotation and pixel aspect; never larger than the coded picture).
    pub width: u32,
    pub height: u32,
    pub fps: Option<(u32, u32)>,
    /// Nominal frame period (s) for smoothing decoded times, see [`VideoCursor::set_cadence`].
    cadence: Option<f64>,
    /// Smoothing anchor: raw time of the first frame of the current run, frames since then.
    anchor: Option<(f64, u64)>,
}

const EPS: f64 = 0.0005;
/// A frame whose time is this close to where the cadence puts it gets the cadence's time.
const JITTER_S: f64 = 0.002;
/// Forward jumps longer than this seek instead of decoding through.
const SKIP_S: f64 = 2.0;

impl VideoCursor {
    pub fn open(src: &MediaSource) -> Result<VideoCursor> {
        let ictx = src.open()?;
        let st = ictx
            .streams()
            .best(ff::media::Type::Video)
            .ok_or_else(|| Error::Media("no video stream".into()))?;
        let stream = st.index();
        let tb = f64::from(st.time_base());
        let start = crate::start_offset(&ictx);
        let r = st.avg_frame_rate();
        let fps = (r.numerator() > 0 && r.denominator() > 0)
            .then(|| (r.numerator() as u32, r.denominator() as u32));
        let dec = codec::context::Context::from_parameters(st.parameters())
            .map_err(me)?
            .decoder()
            .video()
            .map_err(me)?;
        let tf = crate::display::DisplayTransform::from_stream(&st);
        let (width, height) = tf.display_size(dec.width(), dec.height());
        let display = (!tf.is_identity()).then(|| tf.transformer());
        Ok(VideoCursor {
            ictx,
            stream,
            tb,
            start,
            dec,
            cur: None,
            next: None,
            eof: false,
            drained: false,
            display,
            width,
            height,
            fps,
            cadence: None,
            anchor: None,
        })
    }

    /// Smooth decoded times onto the nominal frame rate `fps`. The camera file keeps whole
    /// milliseconds cut down from the capture times, 0-1 ms early by a different amount on each
    /// frame; picking frames by those times against a 30 fps output grid shows a frame twice and
    /// skips its neighbour whenever the camera's phase is within ~1 ms of the grid. A frame within
    /// 2 ms of where the cadence puts it gets the cadence's time; any other frame (a camera off its
    /// nominal rate, a gap) keeps its own time and starts a new run. `None` turns smoothing off.
    pub fn set_cadence(&mut self, fps: Option<(u32, u32)>) {
        self.cadence = fps
            .filter(|f| f.0 > 0 && f.1 > 0)
            .map(|(n, d)| d as f64 / n as f64);
        self.anchor = None;
    }

    fn smooth(&mut self, raw: f64) -> f64 {
        let Some(period) = self.cadence else { return raw };
        if let Some((a, n)) = self.anchor {
            let at = a + (n + 1) as f64 * period;
            if (raw - at).abs() <= JITTER_S {
                self.anchor = Some((a, n + 1));
                return at;
            }
        }
        self.anchor = Some((raw, 0));
        raw
    }

    /// Media time of the frame last returned by `frame_at`.
    pub fn current_time(&self) -> Option<f64> {
        self.cur.as_ref().map(|c| c.0)
    }

    fn decode_one(&mut self) -> Result<Option<(f64, frame::Video)>> {
        loop {
            let mut f = frame::Video::empty();
            if self.dec.receive_frame(&mut f).is_ok() {
                let raw = f.timestamp().or(f.pts()).unwrap_or(0) as f64 * self.tb - self.start;
                let t = self.smooth(raw);
                if let Some(d) = self.display.as_mut() {
                    f = d.run(&f, self.width, self.height)?;
                }
                return Ok(Some((t, f)));
            }
            if self.drained {
                return Ok(None);
            }
            if self.eof {
                self.dec.send_eof().map_err(me)?;
                self.drained = true;
                continue;
            }
            let mut got = false;
            for (st, pkt) in self.ictx.packets() {
                if st.index() == self.stream {
                    self.dec.send_packet(&pkt).map_err(me)?;
                    got = true;
                    break;
                }
            }
            if !got {
                self.eof = true;
            }
        }
    }

    fn seek(&mut self, t: f64) -> Result<()> {
        let us = ((t.max(0.0) + self.start) * 1e6) as i64;
        self.ictx.seek(us, ..us + 1).map_err(me)?;
        self.dec.flush();
        self.anchor = None;
        self.cur = None;
        self.next = None;
        self.eof = false;
        self.drained = false;
        Ok(())
    }

    /// The frame displayed at media time `t` (the last frame starting at or before `t`; the first
    /// frame for earlier times; the last frame after the end). None only for a stream with no frames.
    pub fn frame_at(&mut self, t: f64) -> Result<Option<&mut frame::Video>> {
        let pos = self.cur.as_ref().map(|c| c.0);
        let jump = match pos {
            Some(p) => t + EPS < p || t > p + SKIP_S,
            None => t > SKIP_S && self.next.is_none(),
        };
        if jump {
            let keep_last = self.cur.take();
            self.seek(t)?;
            // past the end a seek yields nothing: keep showing the last frame
            self.cur = None;
            self.advance(t)?;
            if self.cur.is_none() {
                self.cur = keep_last;
            }
        } else {
            self.advance(t)?;
        }
        Ok(self.cur.as_mut().map(|c| &mut c.1))
    }

    fn advance(&mut self, t: f64) -> Result<()> {
        loop {
            if self.next.is_none() {
                self.next = self.decode_one()?;
            }
            match &self.next {
                Some((nt, _)) if *nt <= t + EPS || self.cur.is_none() => self.cur = self.next.take(),
                _ => return Ok(()),
            }
        }
    }
}
