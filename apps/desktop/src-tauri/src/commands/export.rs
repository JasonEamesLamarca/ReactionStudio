//! Exports and transcription as background jobs (see `jobs.rs` for their events).
use crate::state::{ApiError, ApiResult, AppState, lock};
use rs_core::{CancelToken, Error};
use rs_export::SubtitleMeta;
use rs_export::{
    Container, ExportSettings, export_audio_tracks, export_combined_with_progress, export_reaction,
};
use rs_media::MediaSource;
use rs_project::atomic::atomic_write;
use rs_project::guard::guard_output;
use rs_session::journal::read_journal;
use rs_session::record::SessionDir;
use rs_session::timeline::{CompositeTimeline, reconstruct};
use rs_subtitles::edit::iso639_2;
use rs_subtitles::format::{to_ass, to_srt, to_vtt};
use rs_subtitles::style::ass_header;
use rs_subtitles::{Cue, CueDoc, CueRules, map_to_output};
use rs_transcribe::bench::{SurveyOpts, install_recommended, survey};
use rs_transcribe::models::{default_model_dir, ensure_model_with};
use rs_transcribe::run::{TranscribeOpts, Transcript, transcribe};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubFormat {
    Srt,
    Vtt,
    Ass,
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
pub(crate) struct Ctx {
    id: Uuid,
    pub(crate) sd: SessionDir,
    pub(crate) source: MediaSource,
    pub(crate) settings: ExportSettings,
    transcript: PathBuf,
    cues_json: PathBuf,
    subtitles_dir: PathBuf,
}

pub(crate) fn context(st: &AppState, session: &str) -> ApiResult<Ctx> {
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
        cues_json: o.p.cues_path(&o.dir, id),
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

pub(crate) fn timeline(sd: &SessionDir) -> rs_core::Result<CompositeTimeline> {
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

/// The session's subtitles: the edited cue document, else one generated from the transcript;
/// None when there is neither.
fn cue_doc(c: &Ctx) -> rs_core::Result<Option<CueDoc>> {
    if c.cues_json.is_file() {
        return Ok(Some(CueDoc::load(&c.cues_json)?));
    }
    Ok(read_transcript(&c.transcript)?.map(|t| CueDoc::from_transcript(&t, &CueRules::default())))
}

/// The subtitles on the export timeline as an SRT file for the subtitle track, and the settings
/// carrying their language and style; `None` without subtitles.
fn srt_for(c: &Ctx, tl: &CompositeTimeline) -> rs_core::Result<(Option<PathBuf>, ExportSettings)> {
    let mut s = c.settings.clone();
    let Some(d) = cue_doc(c)?.filter(|d| !d.cues.is_empty()) else {
        return Ok((None, s));
    };
    let cues: Vec<Cue> = map_to_output(&d.cues, tl);
    std::fs::create_dir_all(&c.subtitles_dir)?;
    let path = c.subtitles_dir.join(format!("{}.srt", c.id));
    atomic_write(&path, to_srt(&cues).as_bytes())?;
    s.subtitles = SubtitleMeta {
        language: Some(iso639_2(d.language.as_deref()).to_string()),
        ass_header: Some(ass_header(&d.style)),
        burn: Some(d.style.burn()),
    };
    Ok((Some(path), s))
}

/// Start an export of `session` of the open project into `out_dir`. Returns the job id.
/// `subtitles: Some(false)` exports without burned-in subtitles even if there is a transcript.
/// The output files of one export job, reserved until the job ends: a second job for any of
/// them is refused (`busy`) instead of writing the same file at the same time.
struct OutputClaim {
    set: Arc<Mutex<HashSet<PathBuf>>>,
    paths: Vec<PathBuf>,
}

impl OutputClaim {
    fn take(set: &Arc<Mutex<HashSet<PathBuf>>>, outs: &[PathBuf]) -> ApiResult<OutputClaim> {
        let mut g = lock(set);
        if let Some(p) = outs.iter().find(|p| g.contains(*p)) {
            return Err(ApiError::new(
                "busy",
                format!("{} is already being exported", p.display()),
            ));
        }
        g.extend(outs.iter().cloned());
        Ok(OutputClaim {
            set: set.clone(),
            paths: outs.to_vec(),
        })
    }
}

impl Drop for OutputClaim {
    fn drop(&mut self) {
        let mut g = lock(&self.set);
        for p in &self.paths {
            g.remove(p);
        }
    }
}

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
                SubFormat::Ass => "ass",
            }
        ))],
    };
    guard(st, &out_dir)?;
    for o in &outs {
        guard(st, o)?;
    }
    if matches!(kind, ExportKind::Subtitles { .. }) && !c.transcript.is_file() && !c.cues_json.is_file() {
        return Err(ApiError::invalid("this session has no transcript yet"));
    }
    let claim = OutputClaim::take(&st.inner.exporting, &outs)?;
    Ok(st.inner.jobs.submit(Box::new(
        move |cancel: &CancelToken, progress: &mut dyn FnMut(f64, &str)| {
            let _claim = claim; // released when the job ends, however it ends
            std::fs::create_dir_all(&out_dir)?;
            let tl = timeline(&c.sd)?;
            match kind {
                ExportKind::Reaction => {
                    let (srt, s) = if burn {
                        srt_for(&c, &tl)?
                    } else {
                        (None, c.settings.clone())
                    };
                    progress(0.0, "reaction");
                    export_reaction(&c.sd, &tl, srt.as_deref(), &s, &outs[0], cancel)?;
                    progress(1.0, "reaction");
                }
                ExportKind::Combined => {
                    let (srt, s) = if burn {
                        srt_for(&c, &tl)?
                    } else {
                        (None, c.settings.clone())
                    };
                    export_combined_with_progress(
                        &c.sd,
                        &tl,
                        &c.source,
                        srt.as_deref(),
                        &s,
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
                    let d = cue_doc(&c)?.ok_or_else(|| Error::InvalidInput("no transcript".into()))?;
                    let cues = map_to_output(&d.cues, &tl);
                    let text = match format {
                        SubFormat::Srt => to_srt(&cues),
                        SubFormat::Vtt => to_vtt(&cues),
                        SubFormat::Ass => to_ass(&cues, &d.style),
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
    let auto = model == crate::commands::settings::AUTO_MODEL;
    let missing = if auto {
        rs_transcribe::models::installed_names(&models).is_empty()
    } else {
        !rs_transcribe::models::installed(&model, &models)?
    };
    if !s.model_download && missing {
        return Err(ApiError::new(
            "model_missing",
            if auto {
                format!(
                    "no Whisper model is installed in {} and downloading models is not allowed",
                    models.display()
                )
            } else {
                format!(
                    "the Whisper model '{model}' is not in {} and downloading models is not allowed",
                    models.display()
                )
            },
        ));
    }
    let offset = c.sd.meta()?.mic_start;
    Ok(st.inner.jobs.submit(Box::new(
        move |cancel: &CancelToken, progress: &mut dyn FnMut(f64, &str)| {
            progress(0.0, "model");
            // `auto`: the best installed model for this computer (measured now if it has not
            // been); with downloads allowed, the recommended model is installed first
            let model = if auto {
                let o = SurveyOpts {
                    installed_only: true,
                    ..SurveyOpts::default()
                };
                let r = if s.model_download {
                    install_recommended(&models, None, &o, cancel, &|_| {})?
                } else {
                    survey(&models, &o, cancel, &|_| {})?
                };
                if r.recommended.is_empty() {
                    return Err(Error::InvalidInput(format!(
                        "no Whisper model is installed in {}",
                        models.display()
                    )));
                }
                r.recommended
            } else {
                model
            };
            let model = ensure_model_with(&model, &models, s.model_download, cancel)?;
            let o = TranscribeOpts {
                model,
                language: lang,
                threads: rs_transcribe::models::default_threads(),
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
