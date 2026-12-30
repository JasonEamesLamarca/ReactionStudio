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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscribeOpts {
    pub model: PathBuf,
    /// ISO 639-1 code; None = detect.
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
        if language.is_none() {
            language = whisper_rs::get_lang_str(state.full_lang_id_from_state()).map(str::to_owned);
        }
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
