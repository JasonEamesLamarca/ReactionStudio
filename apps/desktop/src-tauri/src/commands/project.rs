//! Projects and media inspection.
use crate::state::{ApiError, ApiResult, AppState, OpenProject, lock};
use rs_core::time::Ns;
use rs_export::ExportSettings;
use rs_media::{MediaSource, StreamKind, probe};
use rs_project::atomic::atomic_write;
use rs_project::format::{Project, SourceRef};
use rs_project::store::{Index, load, save};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectDto {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    /// Where the source video is, as stored in the project.
    pub source: String,
    pub sessions: Vec<String>,
    pub export: ExportSettings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectEntry {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub updated_utc: i64,
    /// The project folder is still there.
    pub exists: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamDto {
    pub index: usize,
    /// video, audio, subtitle, data or other.
    pub kind: String,
    pub codec: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u16>,
    pub language: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaInfoDto {
    pub container: String,
    pub duration_ms: Option<f64>,
    pub streams: Vec<StreamDto>,
}

pub(crate) fn ms(t: Ns) -> f64 {
    t.as_secs_f64() * 1000.0
}

pub(crate) fn dto(dir: &Path, p: &Project) -> ProjectDto {
    ProjectDto {
        id: p.id.to_string(),
        name: p.name.clone(),
        path: dir.to_path_buf(),
        source: p.source.location.clone(),
        sessions: p.sessions.iter().map(|s| s.to_string()).collect(),
        export: p.export.clone(),
    }
}

fn index(st: &AppState) -> rs_core::Result<Index> {
    Index::open(&st.inner.cfg.data_dir.join("index.sqlite"))
}

/// Record the project in the index. The index is a convenience list: a failure is not fatal.
pub(crate) fn touch_index(st: &AppState, p: &Project, dir: &Path) {
    let _ = std::fs::create_dir_all(&st.inner.cfg.data_dir);
    let _ = index(st).and_then(|i| i.upsert(p, dir));
}

/// The file in the config folder that names the project open when the app last ran.
const LAST: &str = "last-project.json";

#[derive(Serialize, Deserialize)]
struct LastProject {
    path: PathBuf,
}

/// Remember `dir` as the project to reopen at the next launch. A convenience: a failure is not
/// fatal (the app then starts without a project).
fn remember(st: &AppState, dir: &Path) {
    let cfg = &st.inner.cfg.config_dir;
    let _ = std::fs::create_dir_all(cfg);
    if let Ok(b) = serde_json::to_vec(&LastProject {
        path: dir.to_path_buf(),
    }) {
        let _ = atomic_write(&cfg.join(LAST), &b);
    }
}

/// The project to reopen at launch: the last one opened or created and not closed since, if its
/// folder still holds a project.
pub fn project_last(st: &AppState) -> ApiResult<Option<PathBuf>> {
    let Ok(b) = std::fs::read(st.inner.cfg.config_dir.join(LAST)) else {
        return Ok(None);
    };
    Ok(serde_json::from_slice::<LastProject>(&b)
        .ok()
        .map(|l| l.path)
        .filter(|p| p.join("project.json").is_file()))
}

/// File › Close: the app starts without a project next time.
pub fn project_close(st: &AppState) -> ApiResult<()> {
    match std::fs::remove_file(st.inner.cfg.config_dir.join(LAST)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// A folder name from a project name: letters, digits, spaces, `-`, `_` and `.` kept, the rest
/// replaced by `_`, no leading dot, at most 64 characters.
fn folder_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    let s = s.trim().trim_start_matches('.').trim().to_string();
    if s.is_empty() { "Project".into() } else { s }
}

pub fn project_list(st: &AppState) -> ApiResult<Vec<ProjectEntry>> {
    if !st.inner.cfg.data_dir.join("index.sqlite").exists() {
        return Ok(Vec::new());
    }
    Ok(index(st)?
        .list()?
        .into_iter()
        .map(|e| ProjectEntry {
            id: e.id.to_string(),
            name: e.name,
            exists: e.path.join("project.json").is_file(),
            path: e.path,
            updated_utc: e.updated_utc,
        })
        .collect())
}

/// A new project for `source_path` in a new folder under the projects folder; it becomes the
/// open project.
pub fn project_create(st: &AppState, source_path: PathBuf, name: String) -> ApiResult<ProjectDto> {
    // before any file access: a network path can stall it
    rs_core::paths::check_local(&source_path)?;
    if !source_path.is_file() {
        return Err(ApiError::invalid(format!(
            "source {} not found",
            source_path.display()
        )));
    }
    let name = name.trim();
    if name.is_empty() {
        return Err(ApiError::invalid("the project name is empty"));
    }
    let info = probe(&MediaSource::File(source_path.clone())).map_err(|e| {
        ApiError::invalid(format!(
            "{} is not a video ReactionStudio can read: {e}",
            source_path.display()
        ))
    })?;
    if info.duration.is_none() {
        return Err(ApiError::invalid(format!(
            "{} has no known duration",
            source_path.display()
        )));
    }
    let dir = new_folder(st, name)?;
    let p = Project::new(name, SourceRef::from_file(&source_path)?);
    std::fs::create_dir_all(&dir).map_err(|e| folder_error(&dir, e))?;
    save(&dir, &p)?;
    touch_index(st, &p, &dir);
    remember(st, &dir);
    let d = dto(&dir, &p);
    *lock(&st.inner.project) = Some(OpenProject { dir, p });
    Ok(d)
}

/// An I/O error while writing in `dir`. "Access denied" becomes `folder_blocked` (on Windows
/// usually Controlled folder access, which guards Videos and Documents), so the UI can say why
/// and offer another folder; anything else stays `io`.
pub fn folder_error(dir: &Path, e: std::io::Error) -> ApiError {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        ApiError::new("folder_blocked", format!("{}: {e}", dir.display()))
    } else {
        e.into()
    }
}

/// The projects folder: the one chosen in Settings, else the default.
fn projects_root(st: &AppState) -> PathBuf {
    lock(&st.inner.settings)
        .projects_dir
        .clone()
        .unwrap_or_else(|| st.inner.cfg.projects_dir.clone())
}

/// A folder under the projects folder named after `name` that does not exist yet (the projects
/// folder itself is created).
fn new_folder(st: &AppState, name: &str) -> ApiResult<PathBuf> {
    let root = projects_root(st);
    std::fs::create_dir_all(&root).map_err(|e| folder_error(&root, e))?;
    let root = std::path::absolute(&root)?;
    let base = folder_name(name);
    Ok((1..)
        .map(|n| {
            if n == 1 {
                root.join(&base)
            } else {
                root.join(format!("{base} {n}"))
            }
        })
        .find(|d| !d.exists())
        .unwrap_or_else(|| root.join(uuid::Uuid::new_v4().to_string())))
}

/// Copy the project in `path` to a new folder under the projects folder (see
/// `rs_project::ops::duplicate`). Returns the updated project list.
pub fn project_duplicate(st: &AppState, path: PathBuf, name: String) -> ApiResult<Vec<ProjectEntry>> {
    rs_core::paths::check_local(&path)?;
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::invalid("the project name is empty"));
    }
    let dst = new_folder(st, &name)?;
    std::fs::create_dir_all(&st.inner.cfg.data_dir)?;
    rs_project::ops::duplicate(&path, &dst, &name, &index(st)?)?;
    project_list(st)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveDto {
    pub files: usize,
    pub bytes: u64,
}

/// Write the project in `path` to the zip file `out`, with the original video if
/// `include_source` (see `rs_project::ops::archive`).
pub fn project_archive(
    _st: &AppState,
    path: PathBuf,
    out: PathBuf,
    include_source: bool,
) -> ApiResult<ArchiveDto> {
    rs_core::paths::check_local(&path)?;
    let o = rs_project::ops::ArchiveOptions {
        include_source,
        include_exports: false,
    };
    let r = rs_project::ops::archive(&path, &out, &o)?;
    Ok(ArchiveDto {
        files: r.files,
        bytes: r.bytes,
    })
}

/// Unpack the project archive `zip` into a new folder under the projects folder (see
/// `rs_project::ops::restore`). Returns the updated project list.
pub fn project_restore(st: &AppState, zip: PathBuf) -> ApiResult<Vec<ProjectEntry>> {
    rs_core::paths::check_local(&zip)?;
    let stem = zip
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Restored".into());
    let dst = new_folder(st, &stem)?;
    std::fs::create_dir_all(&st.inner.cfg.data_dir)?;
    rs_project::ops::restore(&zip, &dst, &index(st)?)?;
    project_list(st)
}

/// Open the project in `path`; it becomes the open project.
pub fn project_open(st: &AppState, path: PathBuf) -> ApiResult<ProjectDto> {
    rs_core::paths::check_local(&path)?;
    if !path.join("project.json").is_file() {
        return Err(ApiError::invalid(format!(
            "{} is not a ReactionStudio project",
            path.display()
        )));
    }
    let dir = std::path::absolute(&path)?;
    let mut p = load(&dir)?;
    if recover_sessions(st, &dir, &mut p) {
        save(&dir, &p)?;
    }
    touch_index(st, &p, &dir);
    remember(st, &dir);
    let d = dto(&dir, &p);
    *lock(&st.inner.project) = Some(OpenProject { dir, p });
    Ok(d)
}

/// Sessions a crash or power loss left behind (a journal, no entry in the project) are finished
/// and added to the project (spec: recoverable sessions). The session being recorded now is left
/// alone, and so is a folder that cannot be recovered. Returns whether anything was added.
fn recover_sessions(st: &AppState, dir: &Path, p: &mut Project) -> bool {
    let live = lock(&st.inner.rec).as_ref().map(|r| r.id);
    let Ok(entries) = std::fs::read_dir(dir.join("sessions")) else {
        return false;
    };
    let mut found: Vec<(uuid::Uuid, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let id = uuid::Uuid::parse_str(e.file_name().to_str()?).ok()?;
            let path = e.path();
            (path.join("journal.jsonl").is_file() && !p.sessions.contains(&id) && Some(id) != live)
                .then_some((id, path))
        })
        .collect();
    // oldest first, as they were recorded
    found.sort_by_key(|(_, path)| path.metadata().and_then(|m| m.modified()).ok());
    let mut added = false;
    for (id, path) in found {
        match rs_session::recover::recover(&path) {
            Ok(_) => {
                p.sessions.push(id);
                added = true;
            }
            Err(e) => eprintln!("reactionstudio: session {id} not recovered: {e}"),
        }
    }
    added
}

/// Save the open project's export settings (layout, mix, quality).
/// Refuse mix values the renderer should never see (the audio mixer sends these, spec §9).
fn check_mix(m: &rs_export::audio::MixSettings) -> ApiResult<()> {
    let checks: [(&str, f64, f64, f64, &str); 14] = [
        ("original level", m.original_gain_db as f64, -60.0, 12.0, "dB"),
        ("voice level", m.commentary_gain_db as f64, -60.0, 12.0, "dB"),
        ("ducking", m.duck.attenuation_db as f64, 0.0, 40.0, "dB"),
        ("fade down", m.duck.attack_ms as f64, 1.0, 2000.0, "ms"),
        ("fade up", m.duck.release_ms as f64, 10.0, 5000.0, "ms"),
        ("loudness target", m.loudness.lufs, -40.0, -5.0, "LUFS"),
        ("peak ceiling", m.loudness.true_peak_dbtp, -9.0, 0.0, "dBTP"),
        (
            "voice level target",
            m.voice.agc_params.target_db as f64,
            -40.0,
            -6.0,
            "dBFS",
        ),
        (
            "noise reduction",
            m.voice.noise_reduction_db as f64,
            0.0,
            30.0,
            "dB",
        ),
        ("bass", m.voice.eq.low_db as f64, -12.0, 12.0, "dB"),
        ("presence", m.voice.eq.presence_db as f64, -12.0, 12.0, "dB"),
        ("treble", m.voice.eq.high_db as f64, -12.0, 12.0, "dB"),
        (
            "compressor threshold",
            m.voice.compressor_params.threshold_db as f64,
            -60.0,
            0.0,
            "dBFS",
        ),
        (
            "compressor ratio",
            m.voice.compressor_params.ratio as f64,
            1.0,
            20.0,
            ":1",
        ),
    ];
    for (what, v, lo, hi, unit) in checks {
        if !(v.is_finite() && (lo..=hi).contains(&v)) {
            return Err(ApiError::invalid(format!(
                "{what} {v} {unit} is outside {lo}…{hi} {unit}"
            )));
        }
    }
    Ok(())
}

pub fn project_settings_set(st: &AppState, export: ExportSettings) -> ApiResult<ProjectDto> {
    if export.crf > 51 {
        return Err(ApiError::invalid(format!(
            "quality (crf) {} is outside 0–51",
            export.crf
        )));
    }
    if !rs_export::PRESETS.contains(&export.preset.as_str()) {
        return Err(ApiError::invalid(format!(
            "unknown x264 preset '{}'",
            export.preset
        )));
    }
    if let Some(h) = export.max_height
        && !(144..=4320).contains(&h)
    {
        return Err(ApiError::invalid(format!(
            "maximum height {h} is outside 144–4320"
        )));
    }
    if let rs_export::layout::Layout::Pip {
        width_frac, opacity, ..
    } = export.layout
        && !((0.05..=1.0).contains(&width_frac) && (0.0..=1.0).contains(&opacity))
    {
        return Err(ApiError::invalid("pip size must be 5–100 % and opacity 0–100 %"));
    }
    check_mix(&export.mix)?;
    let mut g = lock(&st.inner.project);
    let o = g
        .as_mut()
        .ok_or_else(|| ApiError::invalid("no project is open"))?;
    let mut p = o.p.clone();
    p.export = export;
    save(&o.dir, &p)?;
    o.p = p;
    Ok(dto(&o.dir, &o.p))
}

pub fn media_inspect(_st: &AppState, path: PathBuf) -> ApiResult<MediaInfoDto> {
    rs_core::paths::check_local(&path)?;
    if !path.is_file() {
        return Err(ApiError::invalid(format!("{} not found", path.display())));
    }
    let i = probe(&MediaSource::File(path))?;
    Ok(MediaInfoDto {
        container: i.container,
        duration_ms: i.duration.map(ms),
        streams: i
            .streams
            .into_iter()
            .map(|s| StreamDto {
                index: s.index,
                kind: match s.kind {
                    StreamKind::Video => "video",
                    StreamKind::Audio => "audio",
                    StreamKind::Subtitle => "subtitle",
                    StreamKind::Data => "data",
                    StreamKind::Other => "other",
                }
                .into(),
                codec: s.codec,
                width: s.width,
                height: s.height,
                fps: s.fps.map(|(n, d)| n as f64 / d.max(1) as f64),
                sample_rate: s.sample_rate,
                channels: s.channels,
                language: s.language,
                title: s.title,
            })
            .collect(),
    })
}
