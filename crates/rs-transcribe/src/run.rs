//! Offline transcription of the commentary with whisper.cpp, restricted to voiced spans.
use ffmpeg_next as ff;
use rs_audio::vad::{VadFrames, VadParams};
use rs_core::time::Ns;
use rs_core::{CancelToken, Error, Result};
use rs_media::MediaSource;
use rs_media::audio::AudioReader;
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

const SR: u32 = 16_000;
/// Context added around each voiced span.
const PAD: usize = SR as usize / 2;
/// Voiced spans closer than this are transcribed together.
const JOIN: usize = SR as usize;
/// Speech given to one language detection: Whisper's 30 s window.
const DETECT_WINDOW: usize = SR as usize * 30;
/// At most this many windows, spread over the speech of the whole recording.
const DETECT_WINDOWS: usize = 3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscribeOpts {
    pub model: PathBuf,
    /// ISO 639-1 code; None = detect it on speech from the whole recording.
    pub language: Option<String>,
    pub threads: u32,
    pub word_timestamps: bool,
    /// Added to every time: the session time of the start of the mic file (`SessionMeta::mic_start`).
    pub offset: Ns,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TWord {
    pub start: Ns,
    pub end: Ns,
    pub text: String,
    pub confidence: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TSegment {
    pub start: Ns,
    pub end: Ns,
    pub text: String,
    pub confidence: f32,
    pub words: Vec<TWord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    pub language: String,
    /// Times on the session clock.
    pub segments: Vec<TSegment>,
}

pub(crate) fn werr(e: whisper_rs::WhisperError) -> Error {
    Error::Media(format!("whisper: {e}"))
}

fn samples_to_ns(n: usize) -> Ns {
    Ns((n as i128 * 1_000_000_000 / SR as i128) as i64)
}

fn cs_to_ns(cs: i64) -> Ns {
    Ns(cs * 10_000_000)
}

/// Voiced spans of the whole file, padded and joined, and the input gain (dB) that lifted a quiet
/// microphone to a normal level for detection (pass 1, streaming).
fn voiced_spans(mic: &Path) -> Result<(Vec<Range<usize>>, f32)> {
    let mut r = AudioReader::open(
        &MediaSource::File(mic.to_path_buf()),
        SR,
        Some(ff::ChannelLayout::MONO),
    )?
    .ok_or_else(|| Error::Media("microphone file has no audio".into()))?;
    let dur = rs_media::probe(&MediaSource::File(mic.to_path_buf()))?
        .duration
        .ok_or_else(|| Error::Media("microphone file has no duration".into()))?;
    let total = (dur.0 as i128 * SR as i128 / 1_000_000_000) as usize;
    let mut vad = VadFrames::new(SR, &VadParams::default());
    let mut done = 0;
    while done < total {
        let n = (total - done).min(SR as usize * 10);
        vad.push(&r.read(n)?);
        done += n;
    }
    let mut spans: Vec<Range<usize>> = Vec::new();
    let (voice, gain_db) = vad.finish_adaptive(total);
    for v in voice {
        let s = v.start.saturating_sub(PAD)..(v.end + PAD).min(total);
        match spans.last_mut() {
            Some(l) if s.start <= l.end + JOIN => l.end = s.end,
            _ => spans.push(s),
        }
    }
    Ok((spans, gain_db))
}

/// Where language detection listens: up to `DETECT_WINDOWS` windows of `DETECT_WINDOW` voiced
/// samples, as (start, length) offsets into the voiced samples of `spans` laid end to end. All
/// the speech when it fits; otherwise windows spread evenly from the start to the end.
pub(crate) fn detect_windows(voiced_total: usize) -> Vec<(usize, usize)> {
    if voiced_total == 0 {
        return Vec::new();
    }
    let n = voiced_total.div_ceil(DETECT_WINDOW).min(DETECT_WINDOWS);
    if voiced_total <= n * DETECT_WINDOW {
        return (0..n)
            .map(|i| {
                (
                    i * DETECT_WINDOW,
                    DETECT_WINDOW.min(voiced_total - i * DETECT_WINDOW),
                )
            })
            .collect();
    }
    let last = voiced_total - DETECT_WINDOW;
    (0..n).map(|i| (last * i / (n - 1), DETECT_WINDOW)).collect()
}

/// `len` voiced samples starting `start` samples into the voiced audio of `spans`.
fn read_voiced(
    reader: &mut AudioReader,
    spans: &[Range<usize>],
    start: usize,
    len: usize,
) -> Result<Vec<f32>> {
    let mut out = Vec::with_capacity(len);
    let mut skipped = 0usize;
    for s in spans {
        if out.len() >= len {
            break;
        }
        if skipped + s.len() <= start {
            skipped += s.len();
            continue;
        }
        let from = s.start + start.saturating_sub(skipped);
        skipped += s.len();
        let n = (s.end - from).min(len - out.len());
        reader.seek(samples_to_ns(from))?;
        out.extend(reader.read(n)?);
    }
    Ok(out)
}

/// The language with the highest probability over all `probs` (one list per window, indexed by
/// Whisper language id), each window weighted by its length.
pub(crate) fn best_language(probs: &[(usize, Vec<f32>)]) -> Option<usize> {
    let n = probs.iter().map(|(_, p)| p.len()).max()?;
    let mut sum = vec![0f64; n];
    for (weight, p) in probs {
        for (i, v) in p.iter().enumerate() {
            sum[i] += *v as f64 * *weight as f64;
        }
    }
    (0..n)
        .max_by(|a, b| sum[*a].total_cmp(&sum[*b]))
        .filter(|i| sum[*i] > 0.0)
}

/// The language of the commentary, detected on speech from the whole recording. The first
/// phrase alone ("one, two, three, testing") is too little: Whisper then takes Catalan for
/// Spanish, and the wrong language spoils every later span.
fn detect_language(
    state: &mut whisper_rs::WhisperState,
    reader: &mut AudioReader,
    spans: &[Range<usize>],
    gain: f32,
    threads: usize,
    cancel: &CancelToken,
) -> Result<Option<String>> {
    let voiced_total: usize = spans.iter().map(|s| s.len()).sum();
    let mut probs = Vec::new();
    for (start, len) in detect_windows(voiced_total) {
        cancel.check()?;
        let mut pcm = read_voiced(reader, spans, start, len)?;
        if pcm.is_empty() {
            continue;
        }
        if gain > 1.0 {
            pcm.iter_mut().for_each(|v| *v = (*v * gain).clamp(-1.0, 1.0));
        }
        state.pcm_to_mel(&pcm, threads).map_err(werr)?;
        let (_, p) = state.lang_detect(0, threads).map_err(werr)?;
        probs.push((pcm.len(), p));
    }
    Ok(best_language(&probs)
        .and_then(|id| whisper_rs::get_lang_str(id as i32))
        .map(str::to_owned))
}

unsafe extern "C" fn abort_cb(user_data: *mut std::ffi::c_void) -> bool {
    // SAFETY: set to a live `&AtomicBool` in `transcribe` for the duration of `full`.
    unsafe { (*(user_data as *const AtomicBool)).load(Ordering::Relaxed) }
}

pub(crate) fn install_logging() {
    static ONCE: Once = Once::new();
    // routes whisper.cpp/ggml logging into the `log` facade instead of stderr
    ONCE.call_once(whisper_rs::install_logging_hooks);
}

/// Transcribe `mic_mkv` (any FFmpeg-readable audio). Only voiced spans (VAD) go to whisper;
/// segments with no-speech probability > 0.6 or mean token log-probability < -1.0 are dropped.
pub fn transcribe(
    mic_mkv: &Path,
    o: &TranscribeOpts,
    cancel: &CancelToken,
    progress: &dyn Fn(f32),
) -> Result<Transcript> {
    rs_media::init();
    install_logging();
    let (spans, gain_db) = voiced_spans(mic_mkv)?;
    // the same gain for whisper: it hears a quiet microphone at a normal level
    let gain = 10f32.powf(gain_db / 20.0);
    let ctx = WhisperContext::new_with_params(&o.model, WhisperContextParameters::default()).map_err(werr)?;
    let mut state = ctx.create_state().map_err(werr)?;
    let mut reader = AudioReader::open(
        &MediaSource::File(mic_mkv.to_path_buf()),
        SR,
        Some(ff::ChannelLayout::MONO),
    )?
    .ok_or_else(|| Error::Media("microphone file has no audio".into()))?;
    let eot = ctx.token_eot();
    let voiced_total: usize = spans.iter().map(|s| s.len()).sum::<usize>().max(1);
    let mut voiced_done = 0usize;
    let mut segments = Vec::new();
    let mut language = o.language.clone();
    progress(0.0);
    if language.is_none() {
        language = detect_language(
            &mut state,
            &mut reader,
            &spans,
            gain,
            o.threads.max(1) as usize,
            cancel,
        )?;
    }
    for span in &spans {
        cancel.check()?;
        reader.seek(samples_to_ns(span.start))?;
        let mut pcm = reader.read(span.len())?;
        if gain_db > 0.0 {
            pcm.iter_mut().for_each(|v| *v = (*v * gain).clamp(-1.0, 1.0));
        }
        let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        p.set_n_threads(o.threads.max(1) as i32);
        p.set_language(Some(language.as_deref().unwrap_or("auto")));
        p.set_translate(false);
        p.set_no_context(true);
        p.set_print_special(false);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        p.set_token_timestamps(o.word_timestamps);
        // whisper-rs 0.16 `set_abort_callback_safe` registers a trampoline for `F` but passes a
        // `Box<Box<dyn FnMut>>`, so it is not used. The raw callback polls the token's flag.
        // SAFETY: the pointer is to the AtomicBool inside `cancel`, which outlives `state.full`
        // (synchronous); `abort_cb` only loads it.
        unsafe {
            p.set_abort_callback(Some(abort_cb));
            p.set_abort_callback_user_data(cancel.flag() as *const AtomicBool as *mut std::ffi::c_void);
        }
        let r = state.full(p, &pcm);
        cancel.check()?;
        r.map_err(werr)?;
        let base = o.offset + samples_to_ns(span.start);
        for seg in state.as_iter() {
            let text = seg.to_str_lossy().map_err(werr)?.trim().to_string();
            let mut words: Vec<TWord> = Vec::new();
            let (mut plog_sum, mut p_sum, mut n_tok) = (0.0f32, 0.0f32, 0usize);
            for i in 0..seg.n_tokens() {
                let Some(tok) = seg.get_token(i) else { continue };
                let d = tok.token_data();
                if tok.token_id() >= eot {
                    continue; // special / timestamp tokens
                }
                plog_sum += d.plog;
                p_sum += d.p;
                n_tok += 1;
                if o.word_timestamps {
                    let piece = tok.to_str_lossy().map_err(werr)?.into_owned();
                    let (t0, t1) = (base + cs_to_ns(d.t0), base + cs_to_ns(d.t1));
                    match words.last_mut() {
                        Some(w) if !piece.starts_with(' ') && !piece.is_empty() => {
                            w.text.push_str(&piece);
                            w.end = t1;
                            w.confidence = w.confidence.min(d.p);
                        }
                        _ => words.push(TWord {
                            start: t0,
                            end: t1,
                            text: piece.trim().to_string(),
                            confidence: d.p,
                        }),
                    }
                }
            }
            words.retain(|w| !w.text.is_empty());
            let n = n_tok.max(1) as f32;
            if text.is_empty() || seg.no_speech_probability() > 0.6 || plog_sum / n < -1.0 {
                continue;
            }
            segments.push(TSegment {
                start: base + cs_to_ns(seg.start_timestamp()),
                end: base + cs_to_ns(seg.end_timestamp()),
                text,
                confidence: p_sum / n,
                words,
            });
        }
        voiced_done += span.len();
        progress(voiced_done as f32 / voiced_total as f32);
    }
    progress(1.0);
    Ok(Transcript {
        language: language.unwrap_or_else(|| "und".into()),
        segments,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: usize = SR as usize;

    #[test]
    fn detection_hears_all_the_speech_when_it_is_short() {
        assert!(detect_windows(0).is_empty());
        assert_eq!(detect_windows(5 * S), vec![(0, 5 * S)]);
        assert_eq!(detect_windows(40 * S), vec![(0, 30 * S), (30 * S, 10 * S)]);
        assert_eq!(
            detect_windows(90 * S),
            vec![(0, 30 * S), (30 * S, 30 * S), (60 * S, 30 * S)]
        );
    }

    #[test]
    fn detection_spreads_over_a_long_recording() {
        // 10 minutes of speech: the start, the middle and the end
        assert_eq!(
            detect_windows(600 * S),
            vec![(0, 30 * S), (285 * S, 30 * S), (570 * S, 30 * S)]
        );
    }

    /// A short opening that sounds like language 1 does not outvote the rest of the recording.
    #[test]
    fn the_language_of_most_of_the_speech_wins() {
        let opening = (3 * S, vec![0.1, 0.8, 0.1]);
        let rest = (30 * S, vec![0.6, 0.3, 0.1]);
        assert_eq!(best_language(std::slice::from_ref(&opening)), Some(1));
        assert_eq!(best_language(&[opening, rest.clone(), rest]), Some(0));
        assert_eq!(best_language(&[]), None);
        assert_eq!(best_language(&[(S, vec![0.0, 0.0])]), None);
    }
}
