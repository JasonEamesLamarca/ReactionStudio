//! Analysers that read barcodes and tone beeps back from media files.
use crate::{barcode, fferr, init};
use ff::{codec, format, frame, software};
use ffmpeg_next as ff;
use rs_core::{Error, Result};
use std::path::Path;

/// A region of the decoded picture, in output pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub fn full(w: u32, h: u32) -> Self {
        Rect { x: 0, y: 0, w, h }
    }
}

/// (pts in seconds, barcode index) for every decoded frame whose barcode in `region` is valid.
pub fn frame_indices(path: &Path, region: Rect) -> Result<Vec<(f64, u32)>> {
    init();
    let mut ictx = format::input(path).map_err(fferr)?;
    let ist = ictx
        .streams()
        .best(ff::media::Type::Video)
        .ok_or_else(|| Error::Media("no video".into()))?;
    let idx = ist.index();
    let tb = f64::from(ist.time_base());
    let mut dec = codec::context::Context::from_parameters(ist.parameters())
        .map_err(fferr)?
        .decoder()
        .video()
        .map_err(fferr)?;
    let mut out = Vec::new();
    let mut scaler: Option<software::scaling::Context> = None;
    let mut take = |dec: &mut ff::decoder::Video, out: &mut Vec<(f64, u32)>| -> Result<()> {
        let mut f = frame::Video::empty();
        while dec.receive_frame(&mut f).is_ok() {
            let pts = f.timestamp().or(f.pts()).unwrap_or(0) as f64 * tb;
            let yuv = if f.format() == format::Pixel::YUV420P {
                f.clone()
            } else {
                let sc = match scaler.as_mut() {
                    Some(s) => s,
                    None => scaler.insert(
                        software::scaling::Context::get(
                            f.format(),
                            f.width(),
                            f.height(),
                            format::Pixel::YUV420P,
                            f.width(),
                            f.height(),
                            software::scaling::Flags::POINT,
                        )
                        .map_err(fferr)?,
                    ),
                };
                let mut o = frame::Video::empty();
                sc.run(&f, &mut o).map_err(fferr)?;
                o
            };
            let stride = yuv.stride(0);
            if let Some(i) = barcode::read(
                yuv.data(0),
                stride,
                region.x as usize,
                region.y as usize,
                region.w as usize,
                region.h as usize,
            ) {
                out.push((pts, i));
            }
        }
        Ok(())
    };
    for (stream, packet) in ictx.packets() {
        if stream.index() == idx {
            dec.send_packet(&packet).map_err(fferr)?;
            take(&mut dec, &mut out)?;
        }
    }
    dec.send_eof().map_err(fferr)?;
    take(&mut dec, &mut out)?;
    Ok(out)
}

/// Decode the `audio_stream`-th audio stream (0 = first audio stream) to mono f32.
/// Returns (start time in seconds, sample rate, samples).
pub fn decode_mono(path: &Path, audio_stream: usize) -> Result<(f64, u32, Vec<f32>)> {
    init();
    let mut ictx = format::input(path).map_err(fferr)?;
    let ist = ictx
        .streams()
        .filter(|s| s.parameters().medium() == ff::media::Type::Audio)
        .nth(audio_stream)
        .ok_or_else(|| Error::Media(format!("no audio stream #{audio_stream}")))?;
    let idx = ist.index();
    let tb = f64::from(ist.time_base());
    let mut dec = codec::context::Context::from_parameters(ist.parameters())
        .map_err(fferr)?
        .decoder()
        .audio()
        .map_err(fferr)?;
    let mut rs: Option<software::resampling::Context> = None;
    let mut start: Option<f64> = None;
    let mut rate = 0u32;
    let mut samples: Vec<f32> = Vec::new();
    let mut take = |dec: &mut ff::decoder::Audio, samples: &mut Vec<f32>| -> Result<()> {
        let mut f = frame::Audio::empty();
        while dec.receive_frame(&mut f).is_ok() {
            let t = f.timestamp().or(f.pts()).unwrap_or(0) as f64 * tb;
            if start.is_none() {
                start = Some(t);
                rate = f.rate();
            }
            // timestamp gaps (e.g. a paused recording) become silence, so sample index == time
            let expected = ((t - start.unwrap_or(0.0)) * rate as f64).round() as i64;
            let have = samples.len() as i64;
            if expected > have + (rate as i64 / 1000) {
                samples.resize(expected as usize, 0.0);
            }
            // demuxers may leave the layout unspecified; swr would replace it with a default and
            // then report every frame as changed
            if f.channel_layout().bits() == 0 {
                let n = f.channels() as i32;
                f.set_channel_layout(ff::ChannelLayout::default(n));
            }
            let r = match rs.as_mut() {
                Some(r) => r,
                None => rs.insert(
                    software::resampling::Context::get(
                        f.format(),
                        f.channel_layout(),
                        f.rate(),
                        format::Sample::F32(format::sample::Type::Packed),
                        ff::ChannelLayout::MONO,
                        f.rate(),
                    )
                    .map_err(fferr)?,
                ),
            };
            let mut o = frame::Audio::empty();
            r.run(&f, &mut o).map_err(fferr)?;
            samples.extend_from_slice(&o.plane::<f32>(0)[..o.samples()]);
        }
        Ok(())
    };
    for (stream, packet) in ictx.packets() {
        if stream.index() == idx {
            dec.send_packet(&packet).map_err(fferr)?;
            take(&mut dec, &mut samples)?;
        }
    }
    dec.send_eof().map_err(fferr)?;
    take(&mut dec, &mut samples)?;
    Ok((start.unwrap_or(0.0), rate, samples))
}

/// Amplitude (linear) of the `hz` component in `x` using a Hann-windowed Goertzel filter.
pub fn tone_amplitude(x: &[f32], rate: u32, hz: f32) -> f64 {
    let n = x.len();
    if n == 0 {
        return 0.0;
    }
    let w = 2.0 * std::f64::consts::PI * hz as f64 / rate as f64;
    let coeff = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    let mut wsum = 0.0;
    for (i, &v) in x.iter().enumerate() {
        let win = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos();
        wsum += win;
        let s = v as f64 * win + coeff * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
    2.0 * power.max(0.0).sqrt() / wsum
}

fn db(a: f64) -> f64 {
    20.0 * a.max(1e-12).log10()
}

/// Onset times (seconds) of beeps at `tone_hz` in an audio stream.
/// A beep is a run of 5 ms windows above -30 dBFS; its onset is the centre of the first
/// window that reaches within 6 dB of the run's peak (0.5 ms hop).
pub fn beep_onsets(path: &Path, audio_stream: usize, tone_hz: f32) -> Result<Vec<f64>> {
    let (t0, rate, x) = decode_mono(path, audio_stream)?;
    let win = (rate as usize * 5) / 1000;
    let hop = (rate as usize / 2000).max(1);
    let mut levels = Vec::new();
    let mut i = 0;
    while i + win <= x.len() {
        levels.push(db(tone_amplitude(&x[i..i + win], rate, tone_hz)));
        i += hop;
    }
    let mut onsets = Vec::new();
    let mut k = 0;
    while k < levels.len() {
        if levels[k] > -30.0 {
            let start = k;
            while k < levels.len() && levels[k] > -30.0 {
                k += 1;
            }
            let peak = levels[start..k].iter().cloned().fold(f64::MIN, f64::max);
            let first = (start..k).find(|&j| levels[j] >= peak - 6.0).unwrap_or(start);
            onsets.push(t0 + (first * hop + win / 2) as f64 / rate as f64);
        } else {
            k += 1;
        }
    }
    Ok(onsets)
}

/// Mean level (dBFS) of the `hz` component across an audio stream (100 ms windows).
pub fn band_energy_db(path: &Path, audio_stream: usize, hz: f32) -> Result<f64> {
    let (_, rate, x) = decode_mono(path, audio_stream)?;
    Ok(band_energy_db_samples(&x, rate, hz))
}

/// Same as [`band_energy_db`] on samples already in memory.
pub fn band_energy_db_samples(x: &[f32], rate: u32, hz: f32) -> f64 {
    let win = rate as usize / 10;
    let mut p = 0.0;
    let mut n = 0;
    for c in x.chunks(win).filter(|c| c.len() == win) {
        let a = tone_amplitude(c, rate, hz);
        p += a * a;
        n += 1;
    }
    if n == 0 { -240.0 } else { db((p / n as f64).sqrt()) }
}
