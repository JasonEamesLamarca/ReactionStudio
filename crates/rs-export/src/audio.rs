//! The three audio tracks of `combined.mp4`, rendered from the composite timeline:
//! 1 original (no commentary, no processing), 2 commentary (mic only, through the voice chain of
//! spec §9 unless switched off), 3 commentary + ducked original.
//! Everything streams in blocks of at most one second, so memory does not grow with duration.
use crate::pcm::PcmWriter;
use ffmpeg_next as ff;
use rs_audio::clip::{ClipReport, detect_clipping};
use rs_audio::duck::{DuckParams, Ducker};
use rs_audio::loudness::{Limiter, LoudnessReport, LoudnessTarget, Meter};
use rs_audio::vad::{VadFrames, VadParams};
use rs_audio::voice::{VoiceChain, VoiceReport, VoiceSettings, WARM_UP_S, echo_delay};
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
    /// Voice processing (projects saved before Plan 5 get the defaults).
    #[serde(default)]
    pub voice: VoiceSettings,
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
            voice: VoiceSettings::default(),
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
    pub voice: VoiceReport,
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

/// Writes the microphone, aligned to the output timeline, as stereo to `path`; calls `each` with
/// every block (interleaved stereo) as it is written. Returns the clipping found in the microphone
/// as recorded (read in its own layout: the stereo upmix of a mono microphone is 3 dB down, so it
/// never reaches full scale), at output-timeline sample positions.
fn aligned_mic(
    tl: &CompositeTimeline,
    session: &SessionDir,
    path: &Path,
    cancel: &CancelToken,
    mut each: impl FnMut(&[f32]),
) -> Result<ClipReport> {
    let meta = session.meta()?;
    let mut mic = AudioReader::open(
        &MediaSource::File(session.mic()),
        RATE,
        Some(ff::ChannelLayout::STEREO),
    )?
    .ok_or_else(|| Error::Media("mic.mkv has no audio".into()))?;
    let mut native = AudioReader::open(&MediaSource::File(session.mic()), RATE, None)?
        .ok_or_else(|| Error::Media("mic.mkv has no audio".into()))?;
    let ch = native.channels().max(1);
    let mut clip = ClipReport::default();
    let mut pos = 0usize;
    let mut w = PcmWriter::create(path, RATE, ff::ChannelLayout::STEREO)?;
    for seg in &tl.segments {
        let mut left = seg_len(seg);
        // mic file time at the start of this segment
        let mut file_t = seg.session_start - meta.mic_start;
        if file_t < Ns::ZERO {
            let lead = (at(Ns::ZERO - file_t) as usize).min(left);
            let z = vec![0.0; lead * 2];
            w.write(&z)?;
            each(&z);
            left -= lead;
            pos += lead;
            file_t = Ns::ZERO;
        }
        mic.seek(file_t)?;
        native.seek(file_t)?;
        while left > 0 {
            cancel.check()?;
            let b = left.min(BLOCK);
            let x = mic.read(b)?;
            let peaks: Vec<f32> = native
                .read(b)?
                .chunks(ch)
                .map(|f| f.iter().fold(0.0f32, |m, v| m.max(v.abs())))
                .collect();
            detect_clipping(&peaks, pos, &mut clip);
            each(&x);
            w.write(&x)?;
            left -= b;
            pos += b;
        }
    }
    w.finish()?;
    Ok(clip)
}

fn mono(stereo: &[f32]) -> Vec<f32> {
    stereo.chunks(2).map(|p| 0.5 * (p[0] + p[1])).collect()
}

/// Track 2 to `path` and the voice ranges that duck the original. `reference`: track 1 (the
/// original as played, any layout) for echo cancellation.
fn commentary_track(
    tl: &CompositeTimeline,
    session: &SessionDir,
    s: &MixSettings,
    path: &Path,
    reference: Option<&Path>,
    cancel: &CancelToken,
) -> Result<(Vec<Range<usize>>, VoiceReport)> {
    let mut vad = VadFrames::new(RATE, &s.vad);
    let mut report = VoiceReport::default();
    let mut total = 0usize;
    if !s.voice.enabled {
        report.clipping = aligned_mic(tl, session, path, cancel, |x| {
            vad.push(&mono(x));
            total += x.len() / 2;
        })?;
        // the level-adaptive decision: a quiet microphone still ducks the original
        return Ok((vad.finish_adaptive(total).0, report));
    }

    // pass 1: the aligned microphone, and its first seconds for the echo delay and warm-up
    let raw = path.with_extension("raw.wav");
    let head_len = (RATE * rs_audio::voice::DELAY_WINDOW_S) as usize;
    let mut head = Vec::new();
    let clipping = aligned_mic(tl, session, &raw, cancel, |x| {
        if head.len() < head_len {
            head.extend(mono(x).into_iter().take(head_len - head.len()));
        }
    })?;
    let open_mono = |p: &Path| -> Result<Option<AudioReader>> {
        AudioReader::open(
            &MediaSource::File(p.to_path_buf()),
            RATE,
            Some(ff::ChannelLayout::MONO),
        )
    };
    let mut reference = match reference.filter(|_| s.voice.echo_cancel) {
        Some(p) => open_mono(p)?,
        None => None,
    };
    let ref_head = match reference.as_mut() {
        Some(r) => {
            let h = r.read(head.len())?;
            r.seek(Ns::ZERO)?;
            h
        }
        None => Vec::new(),
    };
    let delay = (!ref_head.is_empty())
        .then(|| echo_delay(&head, &ref_head, RATE, &s.voice))
        .flatten();
    let mut chain = VoiceChain::new(RATE, &s.voice, &s.vad, delay);
    if delay.is_some() {
        let n = head.len().min((WARM_UP_S * RATE) as usize);
        chain.warm_up(&head[..n], &ref_head[..n.min(ref_head.len())]);
    }
    drop((head, ref_head));

    // pass 2: the chain, block by block, written as stereo (L = R)
    let mut mic = AudioReader::open(
        &MediaSource::File(raw.clone()),
        RATE,
        Some(ff::ChannelLayout::STEREO),
    )?
    .ok_or_else(|| Error::Media("aligned microphone has no audio".into()))?;
    let mut w = PcmWriter::create(path, RATE, ff::ChannelLayout::STEREO)?;
    let n = at(tl.duration).max(0) as usize;
    let put = |y: &[f32], w: &mut PcmWriter, vad: &mut VadFrames| -> Result<()> {
        vad.push(y);
        let st: Vec<f32> = y.iter().flat_map(|v| [*v, *v]).collect();
        w.write(&st)
    };
    let mut done = 0usize;
    while done < n {
        cancel.check()?;
        let b = (n - done).min(BLOCK);
        let x = mono(&mic.read(b)?);
        let r = match reference.as_mut() {
            Some(r) => r.read(b)?,
            None => Vec::new(),
        };
        let y = chain.process(&x, &r);
        put(&y, &mut w, &mut vad)?;
        done += b;
        total += b;
    }
    let (tail, rep) = chain.finish();
    put(&tail, &mut w, &mut vad)?;
    w.finish()?;
    let _ = std::fs::remove_file(&raw);
    // the chain sees the 3 dB-down upmix; the microphone's own clipping is what counts
    report = VoiceReport { clipping, ..rep };
    Ok((vad.finish_adaptive(total).0, report))
}

/// Render only the commentary track (stereo, 48 kHz) to `path`, for `reaction.mp4`. The source
/// recorded in the session is rendered next to `path` as the echo reference when it can be read.
pub fn render_commentary(
    tl: &CompositeTimeline,
    session: &SessionDir,
    s: &MixSettings,
    path: &Path,
    cancel: &CancelToken,
) -> Result<VoiceReport> {
    let reference = path.with_extension("reference.wav");
    let have_ref = s.voice.enabled
        && s.voice.echo_cancel
        && session.meta().is_ok_and(|m| {
            let src = MediaSource::File(PathBuf::from(&m.source));
            original_track(tl, &src, &reference, cancel).is_ok()
        });
    let r = commentary_track(
        tl,
        session,
        s,
        path,
        have_ref.then_some(reference.as_path()),
        cancel,
    );
    let _ = std::fs::remove_file(&reference);
    r.map(|(_, v)| v)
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
    let (voice, voice_report) = commentary_track(tl, session, s, &commentary, Some(&original), cancel)?;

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
        voice: voice_report,
    })
}

/// A few seconds of the three tracks, for the mixer's Listen (spec §9 live preview). Interleaved
/// stereo, 48 kHz.
#[derive(Debug, Clone)]
pub struct Excerpt {
    pub original: Vec<f32>,
    pub commentary: Vec<f32>,
    pub mixed: Vec<f32>,
    /// Peak dBFS of original, commentary, mixed.
    pub levels: [f32; 3],
    pub voice: VoiceReport,
}

/// Rendered before the excerpt and dropped, so echo cancellation, AGC and ducking have settled.
pub const EXCERPT_WARM_UP: Ns = Ns(4_000_000_000);

static EXCERPT_DIRS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The export chain over output time [`from`, `from + len`) (clamped to the timeline), with
/// [`EXCERPT_WARM_UP`] rendered first. The loudness gain is measured on what is rendered, so the
/// level is close to, not exactly, the full export's.
pub fn render_excerpt(
    tl: &CompositeTimeline,
    session: &SessionDir,
    source: &MediaSource,
    s: &MixSettings,
    from: Ns,
    len: Ns,
    cancel: &CancelToken,
) -> Result<Excerpt> {
    let start = (from - EXCERPT_WARM_UP).max(Ns::ZERO);
    let sub = tl.slice(start, from + len);
    let skip = at(from - start).max(0) as usize;
    let want = (at(sub.duration).max(0) as usize).saturating_sub(skip);
    if want == 0 {
        return Err(Error::InvalidInput("nothing to play there".into()));
    }
    let n = EXCERPT_DIRS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rs-excerpt-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let result = (|| {
        let t = render_tracks(&sub, session, source, s, &dir, cancel)?;
        let read = |p: &PathBuf| -> Result<Vec<f32>> {
            let mut r = AudioReader::open(
                &MediaSource::File(p.clone()),
                RATE,
                Some(ff::ChannelLayout::STEREO),
            )?
            .ok_or_else(|| Error::Media(format!("{} has no audio", p.display())))?;
            let x = r.read(skip + want)?;
            Ok(x[(2 * skip).min(x.len())..].to_vec())
        };
        let (original, commentary, mixed) = (read(&t.original)?, read(&t.commentary)?, read(&t.mixed)?);
        let peak = |x: &[f32]| 20.0 * x.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6).log10();
        Ok(Excerpt {
            levels: [peak(&original), peak(&commentary), peak(&mixed)],
            original,
            commentary,
            mixed,
            voice: t.voice,
        })
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}
