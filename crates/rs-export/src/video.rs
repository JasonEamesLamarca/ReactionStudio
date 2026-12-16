//! The libavfilter compositor (the video cursor now lives in `rs_media::cursor`). Frames stay in
//! `ffmpeg_next::frame::Video` buffers from decoder to encoder.
use ff::{filter, frame};
use ffmpeg_next as ff;
use rs_core::{Error, Result};

fn me(e: ff::Error) -> Error {
    Error::Media(e.to_string())
}

pub use rs_media::cursor::VideoCursor;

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
