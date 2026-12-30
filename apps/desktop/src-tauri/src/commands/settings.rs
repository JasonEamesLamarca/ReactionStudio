//! App settings, stored atomically as `settings.json` in the app config directory.
use crate::state::{ApiError, ApiResult, AppState, lock};
use rs_project::atomic::atomic_write;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const LANGUAGES: [&str; 4] = ["en", "es", "ca", "fr"];
pub const THEMES: [&str; 3] = ["system", "light", "dark"];
/// `transcribe_model` value that lets the app choose the model for this computer.
pub const AUTO_MODEL: &str = "auto";
/// `transcribe_language` value that lets Whisper detect the language of the commentary.
pub const AUTO_LANGUAGE: &str = "auto";
/// Text sizes offered, in percent of the system's default size.
pub const UI_SCALES: [u32; 3] = [75, 85, 100];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// system, light or dark.
    pub theme: String,
    /// en, es, ca or fr.
    pub language: String,
    /// Advanced mode shows gain, frame step and track menus.
    pub advanced: bool,
    /// Whisper models folder; None = the default cache folder.
    pub models_dir: Option<PathBuf>,
    /// The user agreed to download Whisper models when one is missing.
    pub model_download: bool,
    /// Saved layouts ("custom layout presets", spec §8), applied from the PiP editor.
    pub layout_presets: Vec<LayoutPreset>,
    /// Transcribe each recording when it stops (spec §11: post-recording is the default mode).
    pub auto_transcribe: bool,
    /// Whisper model used for automatic transcription: a catalogue name, or `auto` (the best
    /// installed model for this computer, see `commands::models`).
    pub transcribe_model: String,
    /// Where new projects are created; None = `ReactionStudio` in the Videos folder.
    pub projects_dir: Option<PathBuf>,
    /// Language of the commentary, used when a recording is transcribed: `auto` (Whisper
    /// detects it) or a two-letter ISO 639-1 code.
    pub transcribe_language: String,
    /// Text size of the interface in percent of the system's default size (one of `UI_SCALES`).
    pub ui_scale: u32,
}

/// A named export layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutPreset {
    pub name: String,
    pub layout: rs_export::layout::Layout,
}

/// At most this many presets, with names of 1–64 characters.
pub const MAX_PRESETS: usize = 50;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            language: "en".into(),
            advanced: false,
            models_dir: None,
            model_download: false,
            layout_presets: Vec::new(),
            auto_transcribe: true,
            transcribe_model: "base".into(),
            projects_dir: None,
            transcribe_language: AUTO_LANGUAGE.into(),
            ui_scale: 75,
        }
    }
}

fn path(dir: &Path) -> PathBuf {
    dir.join("settings.json")
}

/// Saved settings; missing or unreadable settings give the defaults.
pub(crate) fn load(dir: &Path) -> Settings {
    std::fs::read(path(dir))
        .ok()
        .and_then(|b| serde_json::from_slice::<Settings>(&b).ok())
        .filter(|s| validate(s).is_ok())
        .unwrap_or_default()
}

/// A two-letter lower-case ISO 639-1 code (whether Whisper knows it is checked when it is used).
pub fn is_language_code(l: &str) -> bool {
    l.len() == 2 && l.bytes().all(|b| b.is_ascii_lowercase())
}

fn validate(s: &Settings) -> ApiResult<()> {
    if !THEMES.contains(&s.theme.as_str()) {
        return Err(ApiError::invalid(format!("unknown theme '{}'", s.theme)));
    }
    if !LANGUAGES.contains(&s.language.as_str()) {
        return Err(ApiError::invalid(format!(
            "unsupported language '{}'",
            s.language
        )));
    }
    if let Some(d) = &s.models_dir
        && !d.is_absolute()
    {
        return Err(ApiError::invalid("the models folder must be an absolute path"));
    }
    if let Some(d) = &s.models_dir {
        rs_core::paths::check_local(d)?;
    }
    if let Some(d) = &s.projects_dir {
        if !d.is_absolute() {
            return Err(ApiError::invalid("the projects folder must be an absolute path"));
        }
        rs_core::paths::check_local(d)?;
    }
    if s.transcribe_model != AUTO_MODEL && rs_transcribe::models::find(&s.transcribe_model).is_err() {
        return Err(ApiError::invalid(format!(
            "unknown Whisper model '{}'",
            s.transcribe_model
        )));
    }
    if s.transcribe_language != AUTO_LANGUAGE && !is_language_code(&s.transcribe_language) {
        return Err(ApiError::invalid(format!(
            "the commentary language '{}' is not 'auto' or a two-letter code",
            s.transcribe_language
        )));
    }
    if !UI_SCALES.contains(&s.ui_scale) {
        return Err(ApiError::invalid(format!("unsupported text size {}", s.ui_scale)));
    }
    if s.layout_presets.len() > MAX_PRESETS {
        return Err(ApiError::invalid(format!("at most {MAX_PRESETS} layout presets")));
    }
    let mut names = std::collections::HashSet::new();
    for p in &s.layout_presets {
        let n = p.name.trim();
        if n.is_empty() || n.chars().count() > 64 {
            return Err(ApiError::invalid("a preset name must be 1–64 characters"));
        }
        if !names.insert(n.to_lowercase()) {
            return Err(ApiError::invalid(format!(
                "there is already a preset named '{n}'"
            )));
        }
    }
    Ok(())
}

pub fn settings_get(st: &AppState) -> ApiResult<Settings> {
    Ok(lock(&st.inner.settings).clone())
}

pub fn settings_set(st: &AppState, s: Settings) -> ApiResult<Settings> {
    validate(&s)?;
    let bytes = serde_json::to_vec_pretty(&s).map_err(|e| ApiError::new("processing", e.to_string()))?;
    let mut cur = lock(&st.inner.settings);
    atomic_write(&path(&st.inner.cfg.config_dir), &bytes)?;
    *cur = s.clone();
    Ok(s)
}

/// Where the app log file is, for Settings.
pub fn app_log_path(st: &AppState) -> ApiResult<PathBuf> {
    Ok(st.log_path())
}
