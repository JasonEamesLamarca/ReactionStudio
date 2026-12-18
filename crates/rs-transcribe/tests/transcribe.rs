use ffmpeg_next as ff;
use rs_core::time::Ns;
use rs_core::{CancelToken, Error};
use rs_export::pcm::PcmWriter;
use rs_media::MediaSource;
use rs_media::audio::AudioReader;
use rs_transcribe::models::{default_model_dir, ensure_model};
use rs_transcribe::run::{TranscribeOpts, transcribe};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

static DOWNLOAD: Mutex<()> = Mutex::new(());

/// The `base` model in the user cache (downloaded once, verified).
fn base_model() -> PathBuf {
    let _g = DOWNLOAD.lock().unwrap();
    ensure_model("base", &default_model_dir().unwrap(), true).unwrap()
}

/// 48 kHz mono PCM Matroska: `secs` of silence with `speech` placed at `at_s`.
fn write_mic(path: &Path, secs: f64, speech: Option<(&[f32], f64)>) {
    let n = (secs * 48_000.0) as usize;
    let mut x = vec![0.0f32; n];
    if let Some((s, at)) = speech {
        let o = (at * 48_000.0) as usize;
        for (i, v) in s.iter().enumerate() {
            if o + i < n {
                x[o + i] = *v;
            }
        }
    }
    let mut w = PcmWriter::create(path, 48_000, ff::ChannelLayout::MONO).unwrap();
    w.write(&x).unwrap();
    w.finish().unwrap();
}

/// espeak-ng speech, resampled to 48 kHz mono.
fn speech(dir: &Path, text: &str) -> Vec<f32> {
    let wav = dir.join("speech.wav");
    // 140 wpm: at espeak's default 175 wpm the base model hears "studio test" as "o-tet"
    let st = Command::new("espeak-ng")
        .args(["-s", "140", "-w"])
        .arg(&wav)
        .arg(text)
        .status()
        .expect("espeak-ng installed");
    assert!(st.success());
    let mut r = AudioReader::open(&MediaSource::File(wav), 48_000, Some(ff::ChannelLayout::MONO))
        .unwrap()
        .unwrap();
    let mut out = Vec::new();
    loop {
        let b = r.read(48_000).unwrap();
        let done = b.iter().all(|v| *v == 0.0) && !out.is_empty();
        out.extend(b);
        if done || out.len() > 48_000 * 10 {
            break;
        }
    }
    while out.last() == Some(&0.0) {
        out.pop();
    }
    out
}

fn opts(model: PathBuf) -> TranscribeOpts {
    TranscribeOpts {
        model,
        language: None,
        threads: 4,
        word_timestamps: true,
        offset: Ns::ZERO,
    }
}

#[test]
fn transcribes_speech() {
    let tmp = tempfile::tempdir().unwrap();
    let s = speech(tmp.path(), "this is a reaction studio test");
    let mic = tmp.path().join("mic.mkv");
    write_mic(&mic, 20.0, Some((&s, 5.0)));
    let t = transcribe(&mic, &opts(base_model()), &CancelToken::new(), &|_| {}).unwrap();
    let text: String = t
        .segments
        .iter()
        .map(|s| s.text.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        text.contains("reaction") && text.contains("test"),
        "transcript: {text:?}"
    );
    let first = t.segments[0].start.as_secs_f64();
    assert!((first - 5.0).abs() <= 0.5, "first segment at {first}");
    assert_eq!(t.language, "en");
    assert!(!t.segments[0].words.is_empty());
}

#[test]
fn silence_gives_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let mic = tmp.path().join("mic.mkv");
    write_mic(&mic, 30.0, None);
    let t = transcribe(&mic, &opts(base_model()), &CancelToken::new(), &|_| {}).unwrap();
    assert!(t.segments.is_empty(), "{:?}", t.segments);
}

#[test]
fn checksum_mismatch_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let f = tmp.path().join("ggml-base.bin");
    std::fs::write(&f, b"not a model").unwrap();
    let r = ensure_model("base", tmp.path(), false);
    assert!(
        matches!(&r, Err(Error::Media(m)) if m.contains("checksum")),
        "{r:?}"
    );
    assert!(!f.exists(), "corrupted model must be removed");
}

#[test]
fn offline_after_install() {
    let installed = base_model();
    // installed: found and verified without downloading
    let p = ensure_model("base", installed.parent().unwrap(), false).unwrap();
    assert_eq!(p, installed);
    // not installed and downloads disallowed: an error, not a network call
    let tmp = tempfile::tempdir().unwrap();
    let t0 = std::time::Instant::now();
    let r = ensure_model("tiny", tmp.path(), false);
    assert!(r.is_err());
    assert!(t0.elapsed().as_millis() < 100);
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    // unknown model names are rejected
    assert!(ensure_model("../../etc/passwd", tmp.path(), true).is_err());
}

/// A quiet laptop microphone (the winarm-laptop recording peaked near -25 dBFS, mean -50 dB): the
/// speech is 36 dB below espeak's level, over a faint noise floor, and is still transcribed.
#[test]
fn transcribes_quiet_speech() {
    let tmp = tempfile::tempdir().unwrap();
    let k = 10f32.powf(-36.0 / 20.0);
    let s: Vec<f32> = speech(tmp.path(), "this is a reaction studio test")
        .iter()
        .map(|v| v * k)
        .collect();
    let mic = tmp.path().join("mic.mkv");
    write_mic(&mic, 20.0, Some((&s, 5.0)));
    // a faint, deterministic noise floor (-85 dBFS RMS) instead of digital silence
    let mut x = {
        let mut r = AudioReader::open(
            &MediaSource::File(mic.clone()),
            48_000,
            Some(ff::ChannelLayout::MONO),
        )
        .unwrap()
        .unwrap();
        r.read(20 * 48_000).unwrap()
    };
    let mut seed = 99u32;
    let a = 10f32.powf(-85.0 / 20.0) * 3f32.sqrt();
    for v in x.iter_mut() {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *v += ((seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0) * a;
    }
    let mut w = PcmWriter::create(&mic, 48_000, ff::ChannelLayout::MONO).unwrap();
    w.write(&x).unwrap();
    w.finish().unwrap();
    let t = transcribe(&mic, &opts(base_model()), &CancelToken::new(), &|_| {}).unwrap();
    let text: String = t
        .segments
        .iter()
        .map(|s| s.text.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        text.contains("reaction") && text.contains("test"),
        "transcript: {text:?}"
    );
}
