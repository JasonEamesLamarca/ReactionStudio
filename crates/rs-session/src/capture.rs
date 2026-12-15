//! Device-independent capture interfaces. Frames carry their capture time on the session clock.
use ffmpeg_next as ff;
use rs_core::Result;
use rs_core::time::Ns;

pub struct CapturedFrame {
    pub t: Ns,
    /// YUV420P picture.
    pub frame: ff::frame::Video,
}

pub struct CapturedAudio {
    pub t: Ns,
    /// Interleaved signed 16-bit samples.
    pub frame: ff::frame::Audio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoFormat {
    pub width: u32,
    pub height: u32,
    pub fps: (u32, u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioFormat {
    pub rate: u32,
    pub channels: u16,
}

pub trait VideoCapture: Send {
    fn format(&self) -> VideoFormat;
    /// Next frame, `None` at end of capture. Real devices block until a frame is ready.
    fn next_frame(&mut self) -> Result<Option<CapturedFrame>>;
}

pub trait AudioCapture: Send {
    fn format(&self) -> AudioFormat;
    fn next_chunk(&mut self) -> Result<Option<CapturedAudio>>;
}
