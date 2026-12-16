//! The subtitle editor: a session's cue document (`subtitles/<id>.cues.json`, session clock).
//! Until the first edit the document is generated from the transcript and not stored.
use crate::state::{ApiError, ApiResult, AppState, lock};
use rs_core::Error;
use rs_subtitles::style::SubtitleStyle;
use rs_subtitles::{CueDoc, CueRules, EditOp};
use rs_transcribe::run::Transcript;
use std::path::{Path, PathBuf};
use uuid::Uuid;

struct Paths {
    cues: PathBuf,
    transcript: PathBuf,
}

fn read_transcript(path: &Path) -> rs_core::Result<Option<Transcript>> {
    if !path.is_file() {
        return Ok(None);
    }
    serde_json::from_slice(&std::fs::read(path)?)
        .map(Some)
        .map_err(|e| Error::InvalidInput(format!("{}: {e}", path.display())))
}

fn load(p: &Paths) -> ApiResult<CueDoc> {
    if p.cues.is_file() {
        return Ok(CueDoc::load(&p.cues)?);
    }
    match read_transcript(&p.transcript)? {
        Some(t) => Ok(CueDoc::from_transcript(&t, &CueRules::default())),
        None => Err(ApiError::invalid("this session has no transcript yet")),
    }
}

/// Run `f` on the session's document and save the result; the project lock is held throughout,
/// so edits from two windows cannot interleave.
fn with_doc(
    st: &AppState,
    session: &str,
    f: impl FnOnce(&mut CueDoc, &Paths) -> ApiResult<()>,
) -> ApiResult<CueDoc> {
    let id = Uuid::parse_str(session)
        .map_err(|_| ApiError::invalid(format!("'{session}' is not a session id")))?;
    let g = lock(&st.inner.project);
    let o = g
        .as_ref()
        .ok_or_else(|| ApiError::invalid("no project is open"))?;
    o.p.session(&o.dir, id)?; // the session exists
    let p = Paths {
        cues: o.p.cues_path(&o.dir, id),
        transcript: o.p.transcripts_dir(&o.dir).join(format!("{id}.json")),
    };
    let mut d = load(&p)?;
    f(&mut d, &p)?;
    Ok(d)
}

/// The session's subtitles: the edited document, or one generated from the transcript.
pub fn subtitles_get(st: &AppState, session: String) -> ApiResult<CueDoc> {
    with_doc(st, &session, |_, _| Ok(()))
}

/// Apply one edit and save. A rejected edit changes nothing.
pub fn subtitles_edit(st: &AppState, session: String, op: EditOp) -> ApiResult<CueDoc> {
    with_doc(st, &session, |d, p| {
        let t = read_transcript(&p.transcript)?;
        d.apply(op, t.as_ref(), &CueRules::default())?;
        d.save(&p.cues)?;
        Ok(())
    })
}

/// Set the subtitle style (out-of-range values are clamped) and save.
pub fn subtitles_style_set(st: &AppState, session: String, style: SubtitleStyle) -> ApiResult<CueDoc> {
    with_doc(st, &session, |d, p| {
        d.style = style.sanitized();
        d.edited = true;
        d.save(&p.cues)?;
        Ok(())
    })
}
