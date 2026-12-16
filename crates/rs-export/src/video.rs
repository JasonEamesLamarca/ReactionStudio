//! Time-addressed video decoding and the libavfilter compositor. Frames stay in
//! `ffmpeg_next::frame::Video` buffers from decoder to encoder.
use ff::{codec, filter, format, frame};
use ffmpeg_next as ff;
use rs_core::{Error, Result};
use rs_media::MediaSource;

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
    display: Option<rs_media::display::Transformer>,
    /// Display size (after rotation and pixel aspect; never larger than the coded picture).
    pub width: u32,
    pub height: u32,
    pub fps: Option<(u32, u32)>,
}

const EPS: f64 = 0.0005;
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
        let start = rs_media::start_offset(&ictx);
        let r = st.avg_frame_rate();
        let fps = (r.numerator() > 0 && r.denominator() > 0)
            .then(|| (r.numerator() as u32, r.denominator() as u32));
        let dec = codec::context::Context::from_parameters(st.parameters())
            .map_err(me)?
            .decoder()
            .video()
            .map_err(me)?;
        let tf = rs_media::display::DisplayTransform::from_stream(&st);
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
        })
    }

    fn decode_one(&mut self) -> Result<Option<(f64, frame::Video)>> {
        loop {
            let mut f = frame::Video::empty();
            if self.dec.receive_frame(&mut f).is_ok() {
                let t = f.timestamp().or(f.pts()).unwrap_or(0) as f64 * self.tb - self.start;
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

/// A libavfilter graph with `bg` and/or `cam` buffer inputs and one `out` sink.
pub struct Compositor {
    graph: filter::Graph,
    inputs: Vec<&'static str>,
}

fn buffer_args(f: &frame::Video, tb: (u32, u32)) -> String {
    let pix: ff::ffi::AVPixelFormat = f.format().into();
    format!(
        "video_size={}x{}:pix_fmt={}:time_base={}/{}:pixel_aspect=1/1",
        f.width(),
        f.height(),
        pix as i32,
        tb.0,
        tb.1
    )
}

impl Compositor {
    /// `inputs`: (label, first frame) pairs; `spec` uses those labels and `[out]`.
    pub fn new(inputs: &[(&'static str, &frame::Video)], tb: (u32, u32), spec: &str) -> Result<Compositor> {
        let mut graph = filter::Graph::new();
        let find = |n: &str| filter::find(n).ok_or_else(|| Error::Unsupported(format!("filter {n}")));
        for (label, f) in inputs {
            graph
                .add(&find("buffer")?, label, &buffer_args(f, tb))
                .map_err(me)?;
        }
        graph.add(&find("buffersink")?, "out", "").map_err(me)?;
        {
            let mut p = graph.input("out", 0).map_err(me)?;
            for (label, _) in inputs {
                p = p.output(label, 0).map_err(me)?;
            }
            p.parse(spec).map_err(me)?;
        }
        graph.validate().map_err(me)?;
        Ok(Compositor {
            graph,
            inputs: inputs.iter().map(|i| i.0).collect(),
        })
    }

    /// Push one frame per input (same order as `new`) with presentation index `pts`.
    pub fn push(&mut self, frames: &mut [&mut frame::Video], pts: i64) -> Result<()> {
        for (label, f) in self.inputs.clone().iter().zip(frames.iter_mut()) {
            f.set_pts(Some(pts));
            let mut ctx = self
                .graph
                .get(label)
                .ok_or_else(|| Error::Media(format!("filter input {label}")))?;
            ctx.source().add(f).map_err(me)?;
        }
        Ok(())
    }

    /// Next composited frame, if one is ready.
    pub fn pull(&mut self) -> Result<Option<frame::Video>> {
        let mut out = frame::Video::empty();
        let mut ctx = self
            .graph
            .get("out")
            .ok_or_else(|| Error::Media("filter output".into()))?;
        Ok(ctx.sink().frame(&mut out).is_ok().then_some(out))
    }

    pub fn finish(&mut self) -> Result<()> {
        for label in self.inputs.clone() {
            let mut ctx = self
                .graph
                .get(label)
                .ok_or_else(|| Error::Media(format!("filter input {label}")))?;
            ctx.source().flush().map_err(me)?;
        }
        Ok(())
    }
}
