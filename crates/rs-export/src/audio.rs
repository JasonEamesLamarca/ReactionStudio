//! The three audio tracks of `combined.mp4`, rendered from the composite timeline:
//! 1 original (no commentary, no processing), 2 commentary (mic only), 3 commentary + ducked original.
//! Everything streams in blocks of at most one second, so memory does not grow with duration.
use crate::pcm::PcmWriter;
use ffmpeg_next as ff;
use rs_audio::duck::{DuckParams, Ducker};
use rs_audio::loudness::{Limiter, LoudnessReport, LoudnessTarget, Meter};
use rs_audio::vad::{VadFrames, VadParams};
use rs_core::time::Ns;
use rs_core::{CancelToken, Error, Result};
use rs_media::MediaSource;
use rs_media::audio::{AudioReader, Tempo};
use rs_session::record::SessionDir;
use rs_session::timeline::{CompositeTimeline, SegKind, Segment};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Output sample rate of every track.
pub const RATE: u32 = 48_000;
const BLOCK: usize = RATE as usize; // 1 s

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MixSettings {
    pub duck: DuckParams,
    pub vad: VadParams,
    pub loudness: LoudnessTarget,
    pub commentary_gain_db: f32,
    pub original_gain_db: f32,
}

impl Default for MixSettings {
    fn default() -> Self {
        MixSettings {
            duck: DuckParams::default(),
            vad: VadParams::default(),
            loudness: LoudnessTarget::default(),
            commentary_gain_db: 0.0,
            // the original sits in the background by default (owner, 2026-12-17)
            original_gain_db: -6.0,
        }
    }
}

/// Rendered tracks (pcm_f32le in WAV, 48 kHz, source layout kept) in the export temp directory.
#[derive(Debug, Clone)]
pub struct AudioTracks {
    pub original: PathBuf,
    pub original_channels: u16,
    pub commentary: PathBuf,
    pub mixed: PathBuf,
    pub loudness: LoudnessReport,
}

fn at(t: Ns) -> i64 {
    (t.0 as i128 * RATE as i128 / 1_000_000_000) as i64
}

/// Sample count of a segment, from rounded boundaries so segments add up exactly.
fn seg_len(s: &Segment) -> usize {
    (at(s.out_end) - at(s.out_start)).max(0) as usize
}

fn db_to_lin(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn original_track(
    tl: &CompositeTimeline,
    source: &MediaSource,
    path: &Path,
    cancel: &CancelToken,
) -> Result<u16> {
    let mut reader = AudioReader::open(source, RATE, None)?;
    let layout = reader
        .as_ref()
        .map(|r| r.layout())
        .unwrap_or(ff::ChannelLayout::STEREO);
    let mut w = PcmWriter::create(path, RATE, layout)?;
    let ch = w.channels();
    for seg in &tl.segments {
        let n = seg_len(seg);
        match (seg.kind, reader.as_mut()) {
            (SegKind::Freeze { .. }, _) | (_, None) => w.write_silence(n)?,
            (SegKind::Play { src_start, rate }, Some(r)) => {
                r.seek(src_start)?;
                if (rate - 1.0).abs() < 1e-9 {
                    let mut left = n;
                    while left > 0 {
                        cancel.check()?;
                        let b = left.min(BLOCK);
                        w.write(&r.read(b)?)?;
                        left -= b;
                    }
                } else {
                    let mut tempo = Tempo::new(rate, RATE, layout)?;
                    let need_in = (n as f64 * rate).ceil() as usize;
                    let (mut fed, mut produced) = (0usize, 0usize);
                    let emit = |w: &mut PcmWriter, out: Vec<f32>, produced: &mut usize| -> Result<()> {
                        let take = (out.len() / ch).min(n - *produced);
                        w.write(&out[..take * ch])?;
                        *produced += take;
                        Ok(())
                    };
                    while produced < n && fed < need_in {
                        cancel.check()?;
                        let b = (need_in - fed).min(BLOCK);
                        let out = tempo.push(&r.read(b)?)?;
                        fed += b;
                        emit(&mut w, out, &mut produced)?;
                    }
                    if produced < n {
                        let out = tempo.finish()?;
                        emit(&mut w, out, &mut produced)?;
                    }
                    w.write_silence(n - produced)?;
                }
            }
        }
    }
    w.finish()?;
    Ok(ch as u16)
}

fn commentary_track(
    tl: &CompositeTimeline,
    session: &SessionDir,
    s: &MixSettings,
    path: &Path,
    cancel: &CancelToken,
) -> Result<Vec<Range<usize>>> {
    let meta = session.meta()?;
    let mut mic = AudioReader::open(
        &MediaSource::File(session.mic()),
        RATE,
        Some(ff::ChannelLayout::STEREO),
    )?
    .ok_or_else(|| Error::Media("mic.mkv has no audio".into()))?;
    let mut w = PcmWriter::create(path, RATE, ff::ChannelLayout::STEREO)?;
    let mut vad = VadFrames::new(RATE, &s.vad);
    let mut total = 0usize;
    for seg in &tl.segments {
        let mut left = seg_len(seg);
        // mic file time at the start of this segment
        let mut file_t = seg.session_start - meta.mic_start;
        if file_t < Ns::ZERO {
            let lead = (at(Ns::ZERO - file_t) as usize).min(left);
            w.write_silence(lead)?;
            vad.push(&vec![0.0; lead]);
            left -= lead;
            total += lead;
            file_t = Ns::ZERO;
        }
        mic.seek(file_t)?;
        while left > 0 {
            cancel.check()?;
            let b = left.min(BLOCK);
            let x = mic.read(b)?;
            let mono: Vec<f32> = x.chunks(2).map(|p| 0.5 * (p[0] + p[1])).collect();
            vad.push(&mono);
            w.write(&x)?;
            left -= b;
            total += b;
        }
    }
    w.finish()?;
    // the level-adaptive decision: a quiet microphone still ducks the original
    Ok(vad.finish_adaptive(total).0)
}

/// Render only the commentary track (stereo, 48 kHz) to `path`, for `reaction.mp4`.
pub fn render_commentary(
    tl: &CompositeTimeline,
    session: &SessionDir,
    s: &MixSettings,
    path: &Path,
    cancel: &CancelToken,
) -> Result<()> {
    commentary_track(tl, session, s, path, cancel).map(|_| ())
}

/// Render the three tracks into `tmp`.
pub fn render_tracks(
    tl: &CompositeTimeline,
    session: &SessionDir,
    source: &MediaSource,
    s: &MixSettings,
    tmp: &Path,
    cancel: &CancelToken,
) -> Result<AudioTracks> {
    let original = tmp.join("track1-original.wav");
    let commentary = tmp.join("track2-commentary.wav");
    let pre = tmp.join("track3-premix.wav");
    let mixed = tmp.join("track3-mixed.wav");

    let original_channels = original_track(tl, source, &original, cancel)?;
    let voice = commentary_track(tl, session, s, &commentary, cancel)?;

    // ducked mix before loudness normalisation, metered on the way
    let stereo = Some(ff::ChannelLayout::STEREO);
    let open = |p: &PathBuf| -> Result<AudioReader> {
        AudioReader::open(&MediaSource::File(p.clone()), RATE, stereo)?
            .ok_or_else(|| Error::Media(format!("{} has no audio", p.display())))
    };
    let (mut o, mut c) = (open(&original)?, open(&commentary)?);
    let mut duck = Ducker::new(RATE, &s.duck);
    let mut meter = Meter::new(2, RATE)?;
    let mut w = PcmWriter::create(&pre, RATE, ff::ChannelLayout::STEREO)?;
    let (og, cg) = (db_to_lin(s.original_gain_db), db_to_lin(s.commentary_gain_db));
    let total = at(tl.duration).max(0) as usize;
    let mut vi = voice.iter().peekable();
    let mut n = 0usize;
    while n < total {
        cancel.check()?;
        let b = (total - n).min(BLOCK);
        let (xo, xc) = (o.read(b)?, c.read(b)?);
        let mut y = vec![0.0f32; b * 2];
        for i in 0..b {
            let k = n + i;
            while vi.peek().is_some_and(|r| r.end <= k) {
                vi.next();
            }
            let g = duck.next(vi.peek().is_some_and(|r| r.start <= k)) * og;
            y[2 * i] = xo[2 * i] * g + xc[2 * i] * cg;
            y[2 * i + 1] = xo[2 * i + 1] * g + xc[2 * i + 1] * cg;
        }
        meter.add(&y)?;
        w.write(&y)?;
        n += b;
    }
    w.finish()?;
    let input = meter.result()?;

    // loudness gain + true-peak limiter
    let gain_db = if input.integrated_lufs.is_finite() {
        s.loudness.lufs - input.integrated_lufs
    } else {
        0.0
    };
    let g = 10f64.powf(gain_db / 20.0) as f32;
    let mut r = open(&pre)?;
    let mut lim = Limiter::new(2, RATE, s.loudness.true_peak_dbtp - 0.2);
    let mut w = PcmWriter::create(&mixed, RATE, ff::ChannelLayout::STEREO)?;
    let mut n = 0usize;
    while n < total {
        cancel.check()?;
        let b = (total - n).min(BLOCK);
        let mut x = r.read(b)?;
        x.iter_mut().for_each(|v| *v *= g);
        w.write(&lim.process(&x))?;
        n += b;
    }
    w.write(&lim.flush())?;
    w.finish()?;
    let _ = std::fs::remove_file(&pre);

    Ok(AudioTracks {
        original,
        original_channels,
        commentary,
        mixed,
        loudness: LoudnessReport { input, gain_db },
    })
}
