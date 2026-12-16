//! Intermediate float PCM files written in bounded blocks: pcm_f32le in WAV (RF64 past 4 GiB),
//! whose WAVE_FORMAT_EXTENSIBLE header keeps the channel layout (Matroska keeps only the count).
use ff::format;
use ffmpeg_next as ff;
use rs_core::{Error, Result};
use rs_media::encode::{self, OutStream};
use std::path::Path;

pub struct PcmWriter {
    octx: format::context::Output,
    enc: ff::encoder::Audio,
    os: OutStream,
    layout: ff::ChannelLayout,
    rate: u32,
    ch: usize,
    pts: i64,
}

fn me(e: ff::Error) -> Error {
    Error::Media(e.to_string())
}

impl PcmWriter {
    pub fn create(path: &Path, rate: u32, layout: ff::ChannelLayout) -> Result<Self> {
        rs_media::init();
        let mut octx = format::output_as(path, "wav").map_err(me)?;
        let sample = format::Sample::F32(format::sample::Type::Packed);
        let (enc, os) = encode::audio_encoder(&mut octx, "pcm_f32le", rate, layout, sample, None)?;
        let mut opts = ff::Dictionary::new();
        opts.set("rf64", "auto");
        octx.write_header_with(opts).map_err(me)?;
        Ok(PcmWriter {
            octx,
            enc,
            os,
            layout,
            rate,
            ch: layout.channels() as usize,
            pts: 0,
        })
    }

    pub fn channels(&self) -> usize {
        self.ch
    }

    /// Append interleaved samples.
    pub fn write(&mut self, x: &[f32]) -> Result<()> {
        for chunk in x.chunks(4096 * self.ch) {
            let n = chunk.len() / self.ch;
            let mut f =
                ff::frame::Audio::new(format::Sample::F32(format::sample::Type::Packed), n, self.layout);
            f.set_rate(self.rate);
            f.set_pts(Some(self.pts));
            let d = f.data_mut(0);
            for (k, v) in chunk.iter().enumerate() {
                d[4 * k..4 * k + 4].copy_from_slice(&v.to_ne_bytes());
            }
            encode::encode(&mut self.enc, &self.os, Some(&f), &mut self.octx)?;
            self.pts += n as i64;
        }
        Ok(())
    }

    pub fn write_silence(&mut self, frames: usize) -> Result<()> {
        let mut left = frames;
        while left > 0 {
            let n = left.min(48_000);
            self.write(&vec![0.0; n * self.ch])?;
            left -= n;
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        encode::encode(&mut self.enc, &self.os, None, &mut self.octx)?;
        self.octx.write_trailer().map_err(me)
    }
}
