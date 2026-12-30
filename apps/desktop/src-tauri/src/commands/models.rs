//! Whisper models for Settings: which one suits this computer, measuring and installing.
use crate::state::{ApiError, ApiResult, AppState, lock};
use rs_core::CancelToken;
use rs_transcribe::bench::{Recommendation, SurveyOpts, survey};
use rs_transcribe::models::{default_model_dir, ensure_model_with, find};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize)]
pub struct ModelsStatus {
    /// The models folder in use.
    pub dir: PathBuf,
    pub recommendation: Recommendation,
    /// At least one model has been measured on this computer.
    pub measured_any: bool,
}

/// The models folder from Settings, or the default cache folder.
pub(crate) fn models_dir(st: &AppState) -> ApiResult<PathBuf> {
    match lock(&st.inner.settings).models_dir.clone() {
        Some(d) => Ok(d),
        None => Ok(default_model_dir()?),
    }
}

/// What is installed and the recommendation from saved measurements. Never measures, so it is
/// quick and safe to call at any time (also while recording).
pub fn models_status(st: &AppState) -> ApiResult<ModelsStatus> {
    let dir = models_dir(st)?;
    let o = SurveyOpts {
        measure_missing: false,
        ..SurveyOpts::default()
    };
    let recommendation = survey(&dir, &o, &CancelToken::new(), &|_| {})?;
    Ok(ModelsStatus {
        measured_any: recommendation.models.iter().any(|m| m.measured),
        recommendation,
        dir,
    })
}

/// Measure every installed model (a job; a few seconds per model). Refused while a session is
/// recording: capture comes first (spec §11).
pub fn models_measure(st: &AppState) -> ApiResult<String> {
    if lock(&st.inner.live).is_some() {
        return Err(ApiError::busy("models are not measured while recording"));
    }
    let dir = models_dir(st)?;
    Ok(st.inner.jobs.submit(Box::new(
        move |cancel: &CancelToken, progress: &mut dyn FnMut(f64, &str)| {
            progress(0.0, "measuring");
            let o = SurveyOpts {
                refresh: true,
                ..SurveyOpts::default()
            };
            survey(&dir, &o, cancel, &|_| {})?;
            Ok(vec![dir.join("speed.json")])
        },
    )))
}

/// Download and verify one model (a job). Asking for it is the consent for this download.
pub fn model_install(st: &AppState, name: String) -> ApiResult<String> {
    find(&name)?;
    let dir = models_dir(st)?;
    Ok(st.inner.jobs.submit(Box::new(
        move |cancel: &CancelToken, progress: &mut dyn FnMut(f64, &str)| {
            progress(0.0, "model");
            Ok(vec![ensure_model_with(&name, &dir, true, cancel)?])
        },
    )))
}
