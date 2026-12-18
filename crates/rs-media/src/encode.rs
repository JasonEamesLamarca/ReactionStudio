//! Encoder + muxer helpers shared by recording and export.
use crate::{fferr, received};
use ff::{Rational, codec, encoder, format, frame};
use ffmpeg_next as ff;
use rs_core::{Error, Result};

/// An output stream fed by one encoder.
#[derive(Debug, Clone, Copy)]
pub struct OutStream {
    pub index: usize,
    pub enc_tb: Rational,
    /// Packet duration (encoder ticks) set when the encoder leaves it 0. Video: one frame,
    /// otherwise the MP4 edit list ends at the last pts and drops the final frame.
    pub default_duration: i64,
}

fn find(name: &str) -> Result<ff::Codec> {
    encoder::find_by_name(name).ok_or_else(|| Error::Unsupported(format!("encoder '{name}' not available")))
}

/// Add a video stream encoded with `codec_name` (YUV420P input).
pub fn video_encoder(
    octx: &mut format::context::Output,
    codec_name: &str,
    width: u32,
    height: u32,
    time_base: Rational,
    frame_rate: Rational,
    opts: ff::Dictionary,
) -> Result<(encoder::Video, OutStream)> {
    let codec = find(codec_name)?;
    let global = octx.format().flags().contains(format::Flags::GLOBAL_HEADER);
    let mut ost = octx.add_stream(codec).map_err(fferr)?;
    let mut enc = codec::context::Context::new_with_codec(codec)
        .encoder()
        .video()
        .map_err(fferr)?;
    enc.set_width(width);
    enc.set_height(height);
    enc.set_format(format::Pixel::YUV420P);
    enc.set_time_base(time_base);
    enc.set_frame_rate(Some(frame_rate));
    if global {
        enc.set_flags(codec::Flags::GLOBAL_HEADER);
    }
    let enc = enc.open_with(opts).map_err(fferr)?;
    ost.set_parameters(&enc);
    ost.set_time_base(time_base);
    // ticks per frame in the encoder time base
    let per_frame = (f64::from(frame_rate.invert()) / f64::from(time_base))
        .round()
        .max(1.0) as i64;
    Ok((
        enc,
        OutStream {
            index: ost.index(),
            enc_tb: time_base,
            default_duration: per_frame,
        },
    ))
}

/// Add an audio stream encoded with `codec_name`; the encoder time base is 1/rate.
pub fn audio_encoder(
    octx: &mut format::context::Output,
    codec_name: &str,
    rate: u32,
    layout: ff::ChannelLayout,
    sample: format::Sample,
    bit_rate: Option<usize>,
) -> Result<(encoder::Audio, OutStream)> {
    let codec = find(codec_name)?;
    let global = octx.format().flags().contains(format::Flags::GLOBAL_HEADER);
    let mut ost = octx.add_stream(codec).map_err(fferr)?;
    let mut enc = codec::context::Context::new_with_codec(codec)
        .encoder()
        .audio()
        .map_err(fferr)?;
    let tb = Rational(1, rate as i32);
    enc.set_rate(rate as i32);
    enc.set_channel_layout(layout);
    enc.set_format(sample);
    if let Some(b) = bit_rate {
        enc.set_bit_rate(b);
    }
    enc.set_time_base(tb);
    if global {
        enc.set_flags(codec::Flags::GLOBAL_HEADER);
    }
    let enc = enc.open_with(ff::Dictionary::new()).map_err(fferr)?;
    ost.set_parameters(&enc);
    ost.set_time_base(tb);
    Ok((
        enc,
        OutStream {
            index: ost.index(),
            enc_tb: tb,
            default_duration: 0,
        },
    ))
}

/// Send `frame` (or EOF when `None`) and write every packet the encoder returns.
pub fn encode(
    enc: &mut encoder::Encoder,
    s: &OutStream,
    frame: Option<&frame::Frame>,
    octx: &mut format::context::Output,
) -> Result<()> {
    match frame {
        Some(f) => enc.send_frame(f).map_err(fferr)?,
        None => enc.send_eof().map_err(fferr)?,
    }
    let out_tb = octx
        .stream(s.index)
        .ok_or_else(|| Error::Media("missing output stream".into()))?
        .time_base();
    let mut pkt = ff::Packet::empty();
    while !received(enc.receive_packet(&mut pkt))? {
        pkt.set_stream(s.index);
        if pkt.duration() == 0 && s.default_duration > 0 {
            pkt.set_duration(s.default_duration);
        }
        pkt.rescale_ts(s.enc_tb, out_tb);
        pkt.write_interleaved(octx).map_err(fferr)?;
    }
    Ok(())
}
