//! Streaming audio decoding to interleaved f32 at a fixed rate, positioned by timestamps
//! (timestamp gaps become silence), plus pitch-preserving tempo change via libavfilter `atempo`.
use crate::{MediaSource, fferr};
use ff::{codec, filter, format, frame, software};
use ffmpeg_next as ff;
use rs_core::time::Ns;
use rs_core::{Error, Result};
use std::collections::VecDeque;

/// Sequential reader of one audio stream, resampled to `rate` and `layout`.
pub struct AudioReader {
    ictx: format::context::Input,
    stream: usize,
    tb: f64,
    /// Container start time (s): media time 0 is the first timestamp of the file (MPEG-TS
    /// sources start at ~1.4 s or later).
    start: f64,
    dec: ff::decoder::Audio,
    swr: Option<software::resampling::Context>,
    rate: u32,
    layout: ff::ChannelLayout,
    ch: usize,
    buf: VecDeque<f32>,
    /// Sample index (at `rate`) of buf[0]; buf_start + buffered = the decode position.
    buf_start: i64,
    pos: i64, // sample index of the next read
    /// Expected media time (s) of the next input frame; None until the first frame after open/seek.
    next_in: Option<f64>,
    /// Silence (frames) still owed before `held`: timestamp gaps are filled lazily, so a jump of
    /// hours costs no memory.
    pending_gap: u64,
    /// Converted samples that follow the pending gap.
    held: Vec<f32>,
    eof: bool,
    drained: bool,
    flushed: bool,
}

fn layout_of(f: &frame::Audio) -> ff::ChannelLayout {
    let l = f.channel_layout();
    if l.channels() > 0 && l.bits() != 0 {
        l
    } else {
        ff::ChannelLayout::default(f.channels() as i32)
    }
}

impl AudioReader {
    /// Open the first audio stream of `src`. `layout` None keeps the source layout.
    /// Returns `Ok(None)` when the source has no audio stream.
    pub fn open(
        src: &MediaSource,
        rate: u32,
        layout: Option<ff::ChannelLayout>,
    ) -> Result<Option<AudioReader>> {
        Self::open_stream(src, None, rate, layout)
    }

    /// Like [`AudioReader::open`], for the audio stream with container index `stream`
    /// (`None` = the best audio stream). A `stream` that is not audio is `InvalidInput`.
    pub fn open_stream(
        src: &MediaSource,
        stream: Option<usize>,
        rate: u32,
        layout: Option<ff::ChannelLayout>,
    ) -> Result<Option<AudioReader>> {
        let ictx = src.open()?;
        let st = match stream {
            None => ictx.streams().best(ff::media::Type::Audio),
            Some(i) => match ictx.stream(i) {
                Some(st) if st.parameters().medium() == ff::media::Type::Audio => Some(st),
                _ => return Err(Error::InvalidInput(format!("stream {i} is not an audio stream"))),
            },
        };
        let Some(st) = st else {
            return Ok(None);
        };
        let stream = st.index();
        let tb = f64::from(st.time_base());
        let start = crate::start_offset(&ictx);
        let dec = codec::context::Context::from_parameters(st.parameters())
            .map_err(fferr)?
            .decoder()
            .audio()
            .map_err(fferr)?;
        let src_layout = {
            let l = dec.channel_layout();
            if l.channels() > 0 && l.bits() != 0 {
                l
            } else {
                ff::ChannelLayout::default(dec.channels() as i32)
            }
        };
        let layout = layout.unwrap_or(src_layout);
        Ok(Some(AudioReader {
            ictx,
            stream,
            tb,
            start,
            dec,
            swr: None,
            rate,
            layout,
            ch: layout.channels() as usize,
            buf: VecDeque::new(),
            buf_start: 0,
            pos: 0,
            next_in: None,
            pending_gap: 0,
            held: Vec::new(),
            eof: false,
            drained: false,
            flushed: false,
        }))
    }

    pub fn channels(&self) -> usize {
        self.ch
    }

    pub fn layout(&self) -> ff::ChannelLayout {
        self.layout
    }

    /// Position the next read at media time `t`.
    pub fn seek(&mut self, t: Ns) -> Result<()> {
        let target = (t.0 as i128 * self.rate as i128 / 1_000_000_000) as i64;
        if target == self.pos {
            return Ok(());
        }
        let buffered_end = self.buf_start + (self.buf.len() / self.ch) as i64;
        if target > self.pos && target <= buffered_end + self.rate as i64 && !self.drained {
            self.pos = target; // short forward skip: just read on
            return Ok(());
        }
        let us = t.0 / 1000 + (self.start * 1e6).round() as i64;
        self.ictx.seek(us, ..us + 1).map_err(fferr)?;
        self.dec.flush();
        self.swr = None;
        self.buf.clear();
        self.pending_gap = 0;
        self.held.clear();
        self.eof = false;
        self.drained = false;
        self.flushed = false;
        self.next_in = None;
        self.pos = target;
        self.buf_start = target;
        Ok(())
    }

    fn place(&mut self, f: &mut frame::Audio) -> Result<()> {
        // decoders may leave the layout unspecified; swr compares it with its configuration
        let l = layout_of(f);
        if f.channel_layout().bits() == 0 {
            f.set_channel_layout(l);
        }
        let t = f.timestamp().or(f.pts()).unwrap_or(0) as f64 * self.tb - self.start;
        if self.swr.is_none() {
            self.swr = Some(
                software::resampling::Context::get(
                    f.format(),
                    l,
                    f.rate(),
                    format::Sample::F32(format::sample::Type::Packed),
                    self.layout,
                    self.rate,
                )
                .map_err(fferr)?,
            );
        }
        // Gaps are detected on the input timeline: the resampler's own delay must not look like one.
        let in_rate = f.rate().max(1) as f64;
        match self.next_in {
            Some(exp) if t > exp + 0.002 => {
                self.pending_gap += ((t - exp) * self.rate as f64).round() as u64;
            }
            Some(_) => {}
            None => {
                // first frame after open/seek: anchor the buffer at its timestamp
                if self.buf.is_empty() {
                    self.buf_start = (t * self.rate as f64).round() as i64;
                }
            }
        }
        self.next_in = Some(t + f.samples() as f64 / in_rate);
        // ffmpeg-next sizes an unallocated output like the input, which truncates upsampling;
        // allocate for the converted length plus the resampler's buffered delay.
        let cap = (f.samples() as f64 * self.rate as f64 / in_rate).ceil() as usize + self.rate as usize / 10;
        let mut o = self.out_frame(cap);
        self.swr.as_mut().expect("swr").run(f, &mut o).map_err(fferr)?;
        self.push_out(&o);
        Ok(())
    }

    fn out_frame(&self, cap: usize) -> frame::Audio {
        let mut o = frame::Audio::new(
            format::Sample::F32(format::sample::Type::Packed),
            cap,
            self.layout,
        );
        o.set_rate(self.rate);
        o
    }

    /// Queue converted samples: into the buffer, or behind a pending gap.
    fn push_out(&mut self, o: &frame::Audio) {
        let n = o.samples();
        if n == 0 {
            return;
        }
        let data = o.data(0);
        let samples = (0..n * self.ch)
            .map(|k| f32::from_ne_bytes([data[4 * k], data[4 * k + 1], data[4 * k + 2], data[4 * k + 3]]));
        if self.pending_gap > 0 {
            self.held.extend(samples);
        } else {
            self.buf.extend(samples);
        }
    }

    fn buffered_end(&self) -> i64 {
        self.buf_start + (self.buf.len() / self.ch) as i64
    }

    /// Release up to `upto` (sample index) of pending silence; skip, without allocating, the part
    /// that lies before the read position. Returns false when nothing is pending.
    fn release_gap(&mut self, upto: i64) -> bool {
        if self.pending_gap == 0 {
            return false;
        }
        if self.buf.is_empty() && self.buf_start < self.pos {
            let skip = ((self.pos - self.buf_start) as u64).min(self.pending_gap);
            self.buf_start += skip as i64;
            self.pending_gap -= skip;
        }
        let n = ((upto - self.buffered_end()).max(1) as u64).min(self.pending_gap);
        self.buf.extend(std::iter::repeat_n(0.0, n as usize * self.ch));
        self.pending_gap -= n;
        if self.pending_gap == 0 {
            let held = std::mem::take(&mut self.held);
            self.buf.extend(held);
        }
        true
    }

    fn decode_more(&mut self) -> Result<bool> {
        let mut f = frame::Audio::empty();
        loop {
            if self.dec.receive_frame(&mut f).is_ok() {
                self.place(&mut f)?;
                return Ok(true);
            }
            if self.drained {
                // drain the resampler's delay line once
                if !self.flushed {
                    self.flushed = true;
                    if let Some(mut swr) = self.swr.take() {
                        let mut o = self.out_frame(self.rate as usize / 10);
                        swr.flush(&mut o).map_err(fferr)?;
                        self.push_out(&o);
                        self.swr = Some(swr);
                        if o.samples() > 0 {
                            return Ok(true);
                        }
                    }
                }
                return Ok(false);
            }
            if self.eof {
                self.dec.send_eof().map_err(fferr)?;
                self.drained = true;
                continue;
            }
            let mut got = false;
            for (st, pkt) in self.ictx.packets() {
                if st.index() == self.stream {
                    self.dec.send_packet(&pkt).map_err(fferr)?;
                    got = true;
                    break;
                }
            }
            if !got {
                self.eof = true;
            }
        }
    }

    /// Read exactly `frames` frames (interleaved), silence where the stream has no data.
    pub fn read(&mut self, frames: usize) -> Result<Vec<f32>> {
        let want_end = self.pos + frames as i64;
        while self.buffered_end() < want_end {
            if self.release_gap(want_end) {
                continue;
            }
            if self.pending_gap == 0 && !self.held.is_empty() {
                let held = std::mem::take(&mut self.held);
                self.buf.extend(held);
                continue;
            }
            if !self.decode_more()? {
                break;
            }
        }
        let mut out = Vec::with_capacity(frames * self.ch);
        // drop data before pos
        if self.buf_start < self.pos {
            let drop = ((self.pos - self.buf_start) as usize * self.ch).min(self.buf.len());
            self.buf.drain(..drop);
            // the buffer start stays the decode position: data still to come before `pos` is
            // dropped on a later read instead of being shifted to `pos`
            self.buf_start += (drop / self.ch) as i64;
        }
        // silence before buffered data
        let lead = ((self.buf_start - self.pos).max(0) as usize).min(frames);
        out.extend(std::iter::repeat_n(0.0, lead * self.ch));
        let take = (frames - lead).min(self.buf.len() / self.ch);
        out.extend(self.buf.drain(..take * self.ch));
        if take > 0 {
            self.buf_start += take as i64;
        }
        out.resize(frames * self.ch, 0.0);
        self.pos = want_end;
        Ok(out)
    }
}

/// Pitch-preserving tempo change of interleaved f32 audio (`atempo`, chained for rates < 0.5).
pub struct Tempo {
    graph: filter::Graph,
    rate: u32,
    layout: ff::ChannelLayout,
    ch: usize,
    pts: i64,
}

impl Tempo {
    pub fn new(speed: f64, rate: u32, layout: ff::ChannelLayout) -> Result<Tempo> {
        crate::init();
        if !(speed.is_finite() && speed > 0.0) {
            return Err(Error::InvalidInput(format!("invalid tempo {speed}")));
        }
        let mut chain = Vec::new();
        let mut s = speed;
        while s < 0.5 {
            chain.push("atempo=0.5".to_string());
            s /= 0.5;
        }
        while s > 100.0 {
            chain.push("atempo=100".to_string());
            s /= 100.0;
        }
        chain.push(format!("atempo={s:.6}"));
        let mut graph = filter::Graph::new();
        let lay = if layout.bits() != 0 {
            format!("channel_layout=0x{:x}", layout.bits())
        } else {
            format!("channels={}", layout.channels())
        };
        let args = format!("time_base=1/{rate}:sample_rate={rate}:sample_fmt=flt:{lay}");
        let find = |n: &str| filter::find(n).ok_or_else(|| Error::Unsupported(format!("filter {n}")));
        graph.add(&find("abuffer")?, "in", &args).map_err(fferr)?;
        graph.add(&find("abuffersink")?, "out", "").map_err(fferr)?;
        graph
            .output("in", 0)
            .map_err(fferr)?
            .input("out", 0)
            .map_err(fferr)?
            .parse(&chain.join(","))
            .map_err(fferr)?;
        graph.validate().map_err(fferr)?;
        Ok(Tempo {
            graph,
            rate,
            layout,
            ch: layout.channels() as usize,
            pts: 0,
        })
    }

    fn pull(&mut self, out: &mut Vec<f32>) -> Result<()> {
        let mut f = frame::Audio::empty();
        let mut sink = self
            .graph
            .get("out")
            .ok_or_else(|| Error::Media("tempo sink".into()))?;
        while sink.sink().frame(&mut f).is_ok() {
            let n = f.samples() * self.ch;
            let d = f.data(0);
            out.extend(
                (0..n).map(|k| f32::from_ne_bytes([d[4 * k], d[4 * k + 1], d[4 * k + 2], d[4 * k + 3]])),
            );
        }
        Ok(())
    }

    /// Feed interleaved samples; returns whatever output is ready.
    pub fn push(&mut self, x: &[f32]) -> Result<Vec<f32>> {
        let n = x.len() / self.ch;
        let mut f = frame::Audio::new(format::Sample::F32(format::sample::Type::Packed), n, self.layout);
        f.set_rate(self.rate);
        f.set_pts(Some(self.pts));
        self.pts += n as i64;
        let d = f.data_mut(0);
        for (k, v) in x.iter().enumerate() {
            d[4 * k..4 * k + 4].copy_from_slice(&v.to_ne_bytes());
        }
        let mut src = self
            .graph
            .get("in")
            .ok_or_else(|| Error::Media("tempo source".into()))?;
        src.source().add(&f).map_err(fferr)?;
        let mut out = Vec::new();
        self.pull(&mut out)?;
        Ok(out)
    }

    /// Signal end of input and return the remaining output.
    pub fn finish(&mut self) -> Result<Vec<f32>> {
        let mut src = self
            .graph
            .get("in")
            .ok_or_else(|| Error::Media("tempo source".into()))?;
        src.source().flush().map_err(fferr)?;
        let mut out = Vec::new();
        self.pull(&mut out)?;
        Ok(out)
    }
}
