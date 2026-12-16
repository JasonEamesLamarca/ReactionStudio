//! Exports and transcription as background jobs (see `jobs.rs` for their events).
use crate::state::{ApiError, ApiResult, AppState, lock};
use rs_core::{CancelToken, Error};
use rs_export::{
    Container, ExportSettings, export_audio_tracks, export_combined_with_progress, export_reaction,
};
use rs_media::MediaSource;
use rs_project::atomic::atomic_write;
use rs_project::guard::guard_output;
use rs_session::journal::read_journal;
use rs_session::record::SessionDir;
use rs_session::timeline::{CompositeTimeline, reconstruct};
use rs_subtitles::format::{to_srt, to_vtt};
use rs_subtitles::{Cue, CueRules, cues_from_transcript, map_to_output};
use rs_transcribe::models::{default_model_dir, ensure_model_with};
use rs_transcribe::run::{TranscribeOpts, Transcript, transcribe};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubFormat {
    Srt,
    Vtt,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ExportKind {
    /// `reaction.mp4`: the camera and microphone on the composite timeline.
    Reaction,
    /// `combined.mp4`: source and camera in the project layout, three audio tracks.
    Combined,
    /// `original.m4a`, `commentary.m4a`, `commentary_original.m4a`.
    AudioTracks,
    /// Subtitles on the combined timeline (needs a transcript).
    Subtitles { format: SubFormat },
}

/// What a job needs from the open project, copied so the job runs without holding locks.
struct Ctx {
    id: Uuid,
    sd: SessionDir,
    source: MediaSource,
    settings: ExportSettings,
    transcript: PathBuf,
    subtitles_dir: PathBuf,
}

fn context(st: &AppState, session: &str) -> ApiResult<Ctx> {
    let id = Uuid::parse_str(session)
        .map_err(|_| ApiError::invalid(format!("'{session}' is not a session id")))?;
    let g = lock(&st.inner.project);
    let o = g
        .as_ref()
        .ok_or_else(|| ApiError::invalid("no project is open"))?;
    Ok(Ctx {
        id,
        sd: o.p.session(&o.dir, id)?,
        source: o.p.source_media(&o.dir)?,
        settings: o.p.export.clone(),
        transcript: o.p.transcripts_dir(&o.dir).join(format!("{id}.json")),
        subtitles_dir: o.p.subtitles_dir(&o.dir),
    })
}

fn guard(st: &AppState, out: &Path) -> ApiResult<()> {
    let g = lock(&st.inner.project);
    let o = g
        .as_ref()
        .ok_or_else(|| ApiError::invalid("no project is open"))?;
    Ok(guard_output(&o.p, &o.dir, out)?)
}

fn timeline(sd: &SessionDir) -> rs_core::Result<CompositeTimeline> {
    reconstruct(&read_journal(&sd.journal())?, sd.meta()?.source_duration)
}

fn read_transcript(path: &Path) -> rs_core::Result<Option<Transcript>> {
    if !path.is_file() {
        return Ok(None);
    }
    serde_json::from_slice(&std::fs::read(path)?)
        .map(Some)
        .map_err(|e| Error::InvalidInput(format!("{}: {e}", path.display())))
}

/// Cues on the export timeline, or None without a transcript.
fn cues(c: &Ctx, tl: &CompositeTimeline) -> rs_core::Result<Option<Vec<Cue>>> {
    Ok(read_transcript(&c.transcript)?
        .map(|t| map_to_output(&cues_from_transcript(&t, &CueRules::default()), tl)))
}

/// The project's subtitles as an SRT file for burning in, if there is a transcript.
fn srt_for(c: &Ctx, tl: &CompositeTimeline) -> rs_core::Result<Option<PathBuf>> {
    let Some(cues) = cues(c, tl)? else {
        return Ok(None);
    };
    std::fs::create_dir_all(&c.subtitles_dir)?;
    let path = c.subtitles_dir.join(format!("{}.srt", c.id));
    atomic_write(&path, to_srt(&cues).as_bytes())?;
    Ok(Some(path))
}

/// Start an export of `session` of the open project into `out_dir`. Returns the job id.
/// `subtitles: Some(false)` exports without burned-in subtitles even if there is a transcript.
pub fn export_start(
    st: &AppState,
    kind: ExportKind,
    session: String,
    out_dir: PathBuf,
    subtitles: Option<bool>,
) -> ApiResult<String> {
    rs_core::paths::check_local(&out_dir)?;
    let burn = subtitles.unwrap_or(true);
    let c = context(st, &session)?;
    let ext = match c.settings.container {
        Container::Mp4 => "mp4",
        Container::Mkv => "mkv",
    };
    let outs: Vec<PathBuf> = match &kind {
        ExportKind::Reaction => vec![out_dir.join(format!("reaction.{ext}"))],
        ExportKind::Combined => vec![out_dir.join(format!("combined.{ext}"))],
        ExportKind::AudioTracks => ["original.m4a", "commentary.m4a", "commentary_original.m4a"]
            .iter()
            .map(|f| out_dir.join(f))
            .collect(),
        ExportKind::Subtitles { format } => vec![out_dir.join(format!(
            "{}.{}",
            c.id,
            match format {
                SubFormat::Srt => "srt",
                SubFormat::Vtt => "vtt",
            }
        ))],
    };
    guard(st, &out_dir)?;
    for o in &outs {
        guard(st, o)?;
    }
    if matches!(kind, ExportKind::Subtitles { .. }) && !c.transcript.is_file() {
        return Err(ApiError::invalid("this session has no transcript yet"));
    }
    Ok(st.inner.jobs.submit(Box::new(
        move |cancel: &CancelToken, progress: &mut dyn FnMut(f64, &str)| {
            std::fs::create_dir_all(&out_dir)?;
            let tl = timeline(&c.sd)?;
            match kind {
                ExportKind::Reaction => {
                    let srt = if burn { srt_for(&c, &tl)? } else { None };
                    progress(0.0, "reaction");
                    export_reaction(&c.sd, &tl, srt.as_deref(), &c.settings, &outs[0], cancel)?;
                    progress(1.0, "reaction");
                }
                ExportKind::Combined => {
                    let srt = if burn { srt_for(&c, &tl)? } else { None };
                    export_combined_with_progress(
                        &c.sd,
                        &tl,
                        &c.source,
                        srt.as_deref(),
                        &c.settings,
                        &outs[0],
                        cancel,
                        &mut |f| progress(f, "combined"),
                    )?;
                }
                ExportKind::AudioTracks => {
                    progress(0.0, "audio");
                    let files =
                        export_audio_tracks(&c.sd, &tl, &c.source, &c.settings.mix, &out_dir, cancel)?;
                    progress(1.0, "audio");
                    return Ok(files);
                }
                ExportKind::Subtitles { format } => {
                    let cues = cues(&c, &tl)?.ok_or_else(|| Error::InvalidInput("no transcript".into()))?;
                    let text = match format {
                        SubFormat::Srt => to_srt(&cues),
                        SubFormat::Vtt => to_vtt(&cues),
                    };
                    atomic_write(&outs[0], text.as_bytes())?;
                }
            }
            Ok(outs)
        },
    )))
}

/// Transcribe the session's microphone with a Whisper model. `language` is `auto` or a
/// two-letter code. A missing model is downloaded only if the settings allow it.
pub fn transcribe_start(
    st: &AppState,
    session: String,
    model: String,
    language: String,
) -> ApiResult<String> {
    let c = context(st, &session)?;
    let lang = match language.as_str() {
        "auto" => None,
        l if l.len() == 2 && l.chars().all(|ch| ch.is_ascii_lowercase()) => Some(l.to_string()),
        l => {
            return Err(ApiError::invalid(format!(
                "language '{l}' is not 'auto' or a two-letter code"
            )));
        }
    };
    let s = lock(&st.inner.settings).clone();
    let models = match s.models_dir {
        Some(d) => d,
        None => default_model_dir()?,
    };
    let offset = c.sd.meta()?.mic_start;
    Ok(st.inner.jobs.submit(Box::new(
        move |cancel: &CancelToken, progress: &mut dyn FnMut(f64, &str)| {
            progress(0.0, "model");
            let model = ensure_model_with(&model, &models, s.model_download, cancel)?;
            let o = TranscribeOpts {
                model,
                language: lang,
                threads: std::thread::available_parallelism()
                    .map(|n| n.get() as u32)
                    .unwrap_or(4)
                    .min(8),
                word_timestamps: true,
                offset,
            };
            let p = RefCell::new(progress);
            let t = transcribe(&c.sd.mic(), &o, cancel, &|f| {
                let mut g = p.borrow_mut();
                (*g)(f as f64, "transcribing");
            })?;
            let bytes = serde_json::to_vec_pretty(&t).map_err(|e| Error::Media(e.to_string()))?;
            if let Some(d) = c.transcript.parent() {
                std::fs::create_dir_all(d)?;
            }
            atomic_write(&c.transcript, &bytes)?;
            Ok(vec![c.transcript.clone()])
        },
    )))
}

pub fn job_cancel(st: &AppState, id: String) -> ApiResult<()> {
    st.inner.jobs.cancel(&id)
}

/// Video encoders and whether each encoded real frames on this machine (probed once, ADR-0008).
pub fn encoders_list(_st: &AppState) -> ApiResult<Vec<rs_media::hwenc::EncoderInfo>> {
    Ok(rs_media::hwenc::probe().to_vec())
}
