//! Output container: stream metadata/disposition and AAC encoding of the rendered PCM tracks.
use ff::format;
use ffmpeg_next as ff;
use rs_core::{Error, Result};
use rs_media::MediaSource;
use rs_media::audio::AudioReader;
use rs_media::encode::{self, OutStream};
use std::path::Path;

fn me(e: ff::Error) -> Error {
    Error::Media(e.to_string())
}

/// `layout` if the AAC encoder opens with it, else the default layout for its channel count.
fn aac_layout(layout: ff::ChannelLayout, rate: u32) -> ff::ChannelLayout {
    let ok = (|| -> Option<()> {
        let codec = ff::encoder::find_by_name("aac")?;
        let mut e = ff::codec::context::Context::new_with_codec(codec)
            .encoder()
            .audio()
            .ok()?;
        e.set_rate(rate as i32);
        e.set_channel_layout(layout);
        e.set_format(format::Sample::F32(format::sample::Type::Planar));
        e.set_time_base(ff::Rational(1, rate as i32));
        e.open_as(codec).ok().map(|_| ())
    })();
    if ok.is_some() {
        layout
    } else {
        ff::ChannelLayout::default(layout.channels())
    }
}

/// Title, language (ISO 639-2) and the default flag on an output stream (before the header is
/// written).
pub fn tag_stream(
    octx: &mut format::context::Output,
    index: usize,
    title: &str,
    default: bool,
    language: &str,
) -> Result<()> {
    let mut st = octx
        .stream_mut(index)
        .ok_or_else(|| Error::Media("missing output stream".into()))?;
    let mut md = ff::Dictionary::new();
    md.set("title", title);
    md.set("handler_name", title);
    md.set("language", language);
    st.set_metadata(md);
    // SAFETY: `st` points to a live AVStream owned by `octx`; only the disposition bit field is
    // written, before avformat_write_header reads it. ffmpeg-next exposes no setter for it.
    unsafe {
        (*st.as_mut_ptr()).disposition = if default {
            ff::ffi::AV_DISPOSITION_DEFAULT
        } else {
            0
        };
    }
    Ok(())
}

/// One AAC output track fed from a rendered PCM file.
pub struct AudioOut {
    enc: ff::encoder::Audio,
    os: OutStream,
    reader: AudioReader,
    layout: ff::ChannelLayout,
    ch: usize,
    frame_size: usize,
    written: i64,
    total: i64,
}

impl AudioOut {
    /// `total` = samples (at the track rate) the output must contain.
    pub fn new(
        octx: &mut format::context::Output,
        pcm: &Path,
        rate: u32,
        total: i64,
        title: &str,
        default: bool,
        language: &str,
    ) -> Result<AudioOut> {
        let src = MediaSource::File(pcm.to_path_buf());
        let open = |l: Option<ff::ChannelLayout>| -> Result<AudioReader> {
            AudioReader::open(&src, rate, l)?
                .ok_or_else(|| Error::Media(format!("{} has no audio", pcm.display())))
        };
        let mut reader = open(None)?;
        // keep the rendered layout when AAC accepts it, else remix to AAC's layout for the count
        let layout = aac_layout(reader.layout(), rate);
        if layout != reader.layout() {
            reader = open(Some(layout))?;
        }
        let ch = reader.channels();
        let bit_rate = 96_000 * ch.min(2) + 64_000 * ch.saturating_sub(2);
        let (enc, os) = encode::audio_encoder(
            octx,
            "aac",
            rate,
            layout,
            format::Sample::F32(format::sample::Type::Planar),
            Some(bit_rate),
        )?;
        tag_stream(octx, os.index, title, default, language)?;
        let frame_size = (enc.frame_size() as usize).max(1);
        Ok(AudioOut {
            enc,
            os,
            reader,
            layout,
            ch,
            frame_size,
            written: 0,
            total,
        })
    }

    pub fn index(&self) -> usize {
        self.os.index
    }

    /// Encode until `upto` samples (capped at the track length) have been sent.
    pub fn write_until(&mut self, upto: i64, octx: &mut format::context::Output) -> Result<()> {
        let end = upto.min(self.total);
        while self.written < end {
            let n = ((self.total - self.written) as usize).min(self.frame_size);
            let x = self.reader.read(n)?;
            let mut f =
                ff::frame::Audio::new(format::Sample::F32(format::sample::Type::Planar), n, self.layout);
            f.set_rate(self.reader_rate());
            f.set_pts(Some(self.written));
            for c in 0..self.ch {
                let plane = f.plane_mut::<f32>(c);
                for (i, v) in plane.iter_mut().enumerate().take(n) {
                    *v = x[i * self.ch + c];
                }
            }
            encode::encode(&mut self.enc, &self.os, Some(&f), octx)?;
            self.written += n as i64;
        }
        Ok(())
    }

    fn reader_rate(&self) -> u32 {
        self.enc.rate()
    }

    pub fn finish(&mut self, octx: &mut format::context::Output) -> Result<()> {
        self.write_until(self.total, octx)?;
        encode::encode(&mut self.enc, &self.os, None, octx)
    }
}

/// Open the output container (`mp4` or `matroska`) at a temporary path.
pub fn open_output(path: &Path, container: &str) -> Result<format::context::Output> {
    format::output_as(path, container).map_err(me)
}

/// Write the header with container options (faststart for MP4).
pub fn write_header(octx: &mut format::context::Output, container: &str) -> Result<()> {
    let mut opts = ff::Dictionary::new();
    if container == "mp4" {
        opts.set("movflags", "+faststart");
    }
    octx.write_header_with(opts).map_err(me)?;
    Ok(())
}
