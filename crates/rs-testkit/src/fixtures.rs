//! Fixture generation: H.264 video with per-frame barcodes plus AAC audio with tone beeps.
use crate::{barcode, fferr, init};
use ff::{Rational, codec, encoder, format, frame, software};
use ffmpeg_next as ff;
use rs_core::{Error, Result};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct FixtureSpec {
    pub duration_s: f64,
    pub fps: (u32, u32),
    pub width: u32,
    pub height: u32,
    pub audio: Option<AudioFixture>,
}

#[derive(Debug, Clone)]
pub struct AudioFixture {
    pub sample_rate: u32,
    pub channels: u16,
    pub tone_hz: f32,
    pub beep_every_s: f64,
    pub beep_len_ms: u32,
}

impl AudioFixture {
    /// Sample value at absolute sample index `n` (all channels identical).
    pub fn sample(&self, n: u64) -> f32 {
        let t = n as f64 / self.sample_rate as f64;
        let in_beep = (t % self.beep_every_s) < self.beep_len_ms as f64 / 1000.0;
        if in_beep {
            0.25 * (2.0 * std::f64::consts::PI * self.tone_hz as f64 * t).sin() as f32
        } else {
            0.0
        }
    }
}

/// Grey YUV420P frame of the given size with `index` drawn as a barcode over the full frame.
pub fn barcode_frame(width: u32, height: u32, index: u32) -> frame::Video {
    let mut f = frame::Video::new(format::Pixel::YUV420P, width, height);
    let stride = f.stride(0);
    f.data_mut(0).fill(100);
    f.data_mut(1).fill(128);
    f.data_mut(2).fill(128);
    barcode::draw(
        f.data_mut(0),
        stride,
        0,
        0,
        width as usize,
        height as usize,
        index,
    );
    f
}

pub(crate) struct Muxed {
    pub index: usize,
    pub enc_tb: Rational,
    /// Packet duration in encoder ticks to set when the encoder leaves it at 0 (video: 1 frame).
    pub default_duration: i64,
}

pub(crate) fn open_x264(
    octx: &mut format::context::Output,
    width: u32,
    height: u32,
    fps: (u32, u32),
) -> Result<(encoder::Video, Muxed)> {
    let codec = encoder::find_by_name("libx264").ok_or_else(|| Error::Unsupported("libx264".into()))?;
    let global = octx.format().flags().contains(format::Flags::GLOBAL_HEADER);
    let mut ost = octx.add_stream(codec).map_err(fferr)?;
    let mut enc = codec::context::Context::new_with_codec(codec)
        .encoder()
        .video()
        .map_err(fferr)?;
    let tb = Rational(fps.1 as i32, fps.0 as i32);
    enc.set_width(width);
    enc.set_height(height);
    enc.set_format(format::Pixel::YUV420P);
    enc.set_time_base(tb);
    enc.set_frame_rate(Some(Rational(fps.0 as i32, fps.1 as i32)));
    if global {
        enc.set_flags(codec::Flags::GLOBAL_HEADER);
    }
    let mut opts = ff::Dictionary::new();
    opts.set("preset", "veryfast");
    opts.set("crf", "18");
    let enc = enc.open_with(opts).map_err(fferr)?;
    ost.set_parameters(&enc);
    ost.set_time_base(tb);
    Ok((
        enc,
        Muxed {
            index: ost.index(),
            enc_tb: tb,
            default_duration: 1,
        },
    ))
}

pub(crate) fn open_aac(
    octx: &mut format::context::Output,
    rate: u32,
    channels: u16,
) -> Result<(encoder::Audio, Muxed)> {
    let codec = encoder::find_by_name("aac").ok_or_else(|| Error::Unsupported("aac".into()))?;
    let global = octx.format().flags().contains(format::Flags::GLOBAL_HEADER);
    let mut ost = octx.add_stream(codec).map_err(fferr)?;
    let mut enc = codec::context::Context::new_with_codec(codec)
        .encoder()
        .audio()
        .map_err(fferr)?;
    let tb = Rational(1, rate as i32);
    enc.set_rate(rate as i32);
    enc.set_channel_layout(ff::ChannelLayout::default(channels as i32));
    enc.set_format(format::Sample::F32(format::sample::Type::Planar));
    enc.set_bit_rate(192_000);
    enc.set_time_base(tb);
    if global {
        enc.set_flags(codec::Flags::GLOBAL_HEADER);
    }
    let enc = enc.open_with(ff::Dictionary::new()).map_err(fferr)?;
    ost.set_parameters(&enc);
    ost.set_time_base(tb);
    Ok((
        enc,
        Muxed {
            index: ost.index(),
            enc_tb: tb,
            default_duration: 0,
        },
    ))
}

/// Send `frame` (or EOF when `None`) and write every packet the encoder returns.
pub(crate) fn encode(
    enc: &mut encoder::Encoder,
    m: &Muxed,
    frame: Option<&frame::Frame>,
    octx: &mut format::context::Output,
) -> Result<()> {
    match frame {
        Some(f) => enc.send_frame(f).map_err(fferr)?,
        None => enc.send_eof().map_err(fferr)?,
    }
    let out_tb = octx.stream(m.index).expect("stream").time_base();
    let mut pkt = ff::Packet::empty();
    while enc.receive_packet(&mut pkt).is_ok() {
        pkt.set_stream(m.index);
        if pkt.duration() == 0 && m.default_duration > 0 {
            // without a duration the MP4 edit list ends at the last pts and drops the final frame
            pkt.set_duration(m.default_duration);
        }
        pkt.rescale_ts(m.enc_tb, out_tb);
        pkt.write_interleaved(octx).map_err(fferr)?;
    }
    Ok(())
}

/// Write a source fixture: barcode video and (optionally) beeping audio, MP4 or MKV by extension.
pub fn source_video(path: &Path, spec: &FixtureSpec) -> Result<()> {
    init();
    let mut octx = format::output(path).map_err(fferr)?;
    let (mut venc, vm) = open_x264(&mut octx, spec.width, spec.height, spec.fps)?;
    let mut audio = match &spec.audio {
        Some(a) => Some((open_aac(&mut octx, a.sample_rate, a.channels)?, a.clone())),
        None => None,
    };
    octx.write_header().map_err(fferr)?;

    let fps = spec.fps.0 as f64 / spec.fps.1 as f64;
    let n_frames = (spec.duration_s * fps).round() as u64;
    let mut next_sample: u64 = 0;
    for i in 0..n_frames {
        let t_video = i as f64 / fps;
        if let Some(((aenc, am), a)) = audio.as_mut() {
            let total = (spec.duration_s * a.sample_rate as f64).round() as u64;
            let fsz = aenc.frame_size().max(1) as u64;
            while next_sample < total && (next_sample as f64 / a.sample_rate as f64) <= t_video + 0.1 {
                let n = fsz.min(total - next_sample) as usize;
                let mut af = frame::Audio::new(
                    format::Sample::F32(format::sample::Type::Planar),
                    n,
                    ff::ChannelLayout::default(a.channels as i32),
                );
                af.set_rate(a.sample_rate);
                for ch in 0..a.channels as usize {
                    let plane = af.plane_mut::<f32>(ch);
                    for (k, s) in plane.iter_mut().enumerate().take(n) {
                        *s = a.sample(next_sample + k as u64);
                    }
                }
                af.set_pts(Some(next_sample as i64));
                encode(aenc, am, Some(&af), &mut octx)?;
                next_sample += n as u64;
            }
        }
        let mut vf = barcode_frame(spec.width, spec.height, i as u32);
        vf.set_pts(Some(i as i64));
        encode(&mut venc, &vm, Some(&vf), &mut octx)?;
    }
    encode(&mut venc, &vm, None, &mut octx)?;
    if let Some(((aenc, am), _)) = audio.as_mut() {
        encode(aenc, am, None, &mut octx)?;
    }
    octx.write_trailer().map_err(fferr)?;
    Ok(())
}

/// Re-encode the video stream of `src` at `width` x `height` (no audio). Test helper.
pub fn scale_video(src: &Path, dst: &Path, width: u32, height: u32) -> Result<()> {
    init();
    let mut ictx = format::input(src).map_err(fferr)?;
    let ist = ictx
        .streams()
        .best(ff::media::Type::Video)
        .ok_or_else(|| Error::Media("no video".into()))?;
    let ist_index = ist.index();
    let rate = ist.avg_frame_rate();
    let mut dec = codec::context::Context::from_parameters(ist.parameters())
        .map_err(fferr)?
        .decoder()
        .video()
        .map_err(fferr)?;
    let mut octx = format::output(dst).map_err(fferr)?;
    let fps = (rate.numerator() as u32, rate.denominator() as u32);
    let (mut venc, vm) = open_x264(&mut octx, width, height, fps)?;
    octx.write_header().map_err(fferr)?;
    let mut sc = software::scaling::Context::get(
        dec.format(),
        dec.width(),
        dec.height(),
        format::Pixel::YUV420P,
        width,
        height,
        software::scaling::Flags::BILINEAR,
    )
    .map_err(fferr)?;
    let mut n: i64 = 0;
    let mut drain = |dec: &mut ff::decoder::Video, octx: &mut format::context::Output| -> Result<()> {
        let mut f = frame::Video::empty();
        while dec.receive_frame(&mut f).is_ok() {
            let mut out = frame::Video::empty();
            sc.run(&f, &mut out).map_err(fferr)?;
            out.set_pts(Some(n));
            n += 1;
            encode(&mut venc, &vm, Some(&out), octx)?;
        }
        Ok(())
    };
    for (stream, packet) in ictx.packets() {
        if stream.index() == ist_index {
            dec.send_packet(&packet).map_err(fferr)?;
            drain(&mut dec, &mut octx)?;
        }
    }
    dec.send_eof().map_err(fferr)?;
    drain(&mut dec, &mut octx)?;
    drop(drain);
    encode(&mut venc, &vm, None, &mut octx)?;
    octx.write_trailer().map_err(fferr)?;
    Ok(())
}

fn ffmpeg_cli(args: &[String]) -> Result<()> {
    let st = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .status()?;
    if !st.success() {
        return Err(Error::Media(format!("ffmpeg {args:?} failed")));
    }
    Ok(())
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// A phone-style clip in `dir`: the coded picture is an upright 180x320 barcode video (1 s, 30 fps)
/// turned 90° counter-clockwise (320x180), with rotation metadata saying "turn it clockwise to
/// display". Checks that ffmpeg's own autorotation shows the upright barcode. Needs the ffmpeg CLI.
pub fn rotated_fixture(dir: &Path) -> Result<std::path::PathBuf> {
    let up = dir.join("upright.mp4");
    source_video(
        &up,
        &FixtureSpec {
            duration_s: 1.0,
            fps: (30, 1),
            width: 180,
            height: 320,
            audio: None,
        },
    )?;
    let (up, side, rot, check) = (
        up.to_string_lossy().into_owned(),
        dir.join("sideways.mp4").to_string_lossy().into_owned(),
        dir.join("rot90.mp4"),
        dir.join("rot90-check.mp4").to_string_lossy().into_owned(),
    );
    let rot_s = rot.to_string_lossy().into_owned();
    let lossless = ["-c:v", "libx264", "-preset", "veryfast", "-qp", "0"];
    ffmpeg_cli(
        &[
            strings(&["-i", &up, "-vf", "transpose=2"]),
            strings(&lossless),
            vec![side.clone()],
        ]
        .concat(),
    )?;
    ffmpeg_cli(&strings(&[
        "-display_rotation:v:0",
        "-90",
        "-i",
        &side,
        "-c",
        "copy",
        &rot_s,
    ]))?;
    ffmpeg_cli(&[strings(&["-i", &rot_s]), strings(&lossless), vec![check.clone()]].concat())?;
    let n = crate::analyze::frame_indices(Path::new(&check), crate::analyze::Rect::full(180, 320))?.len();
    if n != 30 {
        return Err(Error::Media(format!(
            "rotated fixture: ffmpeg autorotate read {n}/30 barcodes"
        )));
    }
    Ok(rot)
}
