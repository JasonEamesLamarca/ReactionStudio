//! `project create|validate|list|duplicate|archive|restore` and `session record`.
use super::{open_project, secs};
use crate::{Ctx, Out};
use ffmpeg_next as ff;
use rs_core::time::Ns;
use rs_core::{Error, Result};
use rs_media::audio::AudioReader;
use rs_media::{MediaSource, probe};
use rs_project::format::{Project, SourceRef};
use rs_project::store::{Index, save, validate as validate_dir};
use rs_session::record::{Script, record as record_session};
use rs_session::sim::{SimCamera, SimMic};
use serde::Deserialize;
use serde_json::json;
use std::path::{Path, PathBuf};

/// Register the project in the index. The index is a convenience list, so a failure is reported
/// as a warning and does not fail the command.
pub(super) fn index(p: &Project, dir: &Path) -> Option<String> {
    let r = Index::default_path()
        .and_then(|path| Index::open(&path))
        .and_then(|i| i.upsert(p, dir));
    r.err().map(|e| format!("project index not updated: {e}"))
}

pub fn create(dir: &Path, source: &str, name: &str) -> Result<Out> {
    let ms = MediaSource::parse(source, false)?;
    let MediaSource::File(src) = ms else {
        return Err(Error::Unsupported("projects need a local source file".into()));
    };
    if !src.is_file() {
        return Err(Error::InvalidInput(format!("source {} not found", src.display())));
    }
    if dir.join("project.json").exists() {
        return Err(Error::InvalidInput(format!(
            "{} already holds a project",
            dir.display()
        )));
    }
    if name.trim().is_empty() {
        return Err(Error::InvalidInput("project name is empty".into()));
    }
    let info = probe(&MediaSource::File(src.clone()))
        .map_err(|e| Error::InvalidInput(format!("source {} is not readable media: {e}", src.display())))?;
    if info.duration.is_none() {
        return Err(Error::InvalidInput(format!(
            "source {} has no known duration",
            src.display()
        )));
    }
    let p = Project::new(name.trim(), SourceRef::from_file(&src)?);
    save(dir, &p)?;
    let warning = index(&p, dir);
    let abs = std::path::absolute(dir)?;
    Ok(Out::ok(
        json!({"id": p.id, "name": p.name, "path": abs, "source": p.source, "warnings": warning.iter().collect::<Vec<_>>()}),
        format!("created project '{}' ({}) in {}", p.name, p.id, abs.display()),
    ))
}

pub fn validate(dir: &Path) -> Result<Out> {
    if !dir.join("project.json").is_file() {
        return Err(Error::InvalidInput(format!(
            "{} is not a ReactionStudio project (no project.json)",
            dir.display()
        )));
    }
    let issues = validate_dir(dir)?;
    let list: Vec<_> = issues
        .iter()
        .map(|i| json!({"kind": format!("{:?}", i.kind), "detail": i.detail}))
        .collect();
    let text = if issues.is_empty() {
        "project is valid".to_string()
    } else {
        issues
            .iter()
            .map(|i| format!("{:?}: {}", i.kind, i.detail))
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok(Out {
        json: json!({"valid": issues.is_empty(), "issues": list}),
        text,
        code: if issues.is_empty() { 0 } else { 3 },
    })
}

pub fn duplicate(src: &Path, dst: &Path, name: &str) -> Result<Out> {
    let idx = Index::open(&Index::default_path()?)?;
    let p = rs_project::ops::duplicate(src, dst, name, &idx)?;
    let abs = std::path::absolute(dst)?;
    Ok(Out::ok(
        json!({"id": p.id, "name": p.name, "path": abs}),
        format!("copied to '{}' ({}) in {}", p.name, p.id, abs.display()),
    ))
}

pub fn archive(dir: &Path, out: &Path, include_source: bool, include_exports: bool) -> Result<Out> {
    let o = rs_project::ops::ArchiveOptions {
        include_source,
        include_exports,
    };
    let r = rs_project::ops::archive(dir, out, &o)?;
    let abs = std::path::absolute(out)?;
    Ok(Out::ok(
        json!({"path": abs, "files": r.files, "bytes": r.bytes}),
        format!("wrote {} files ({} bytes) to {}", r.files, r.bytes, abs.display()),
    ))
}

pub fn restore(zip: &Path, dst: &Path) -> Result<Out> {
    let idx = Index::open(&Index::default_path()?)?;
    let p = rs_project::ops::restore(zip, dst, &idx)?;
    let abs = std::path::absolute(dst)?;
    Ok(Out::ok(
        json!({"id": p.id, "name": p.name, "path": abs}),
        format!("restored '{}' ({}) in {}", p.name, p.id, abs.display()),
    ))
}

pub fn list() -> Result<Out> {
    let idx = Index::open(&Index::default_path()?)?;
    let rows = idx.list()?;
    let text = rows
        .iter()
        .map(|r| format!("{}  {}  {}", r.id, r.name, r.path.display()))
        .collect::<Vec<_>>()
        .join("\n");
    let v: Vec<_> = rows
        .iter()
        .map(|r| json!({"id": r.id, "name": r.name, "path": r.path, "updated_unix_s": r.updated_utc}))
        .collect();
    Ok(Out::ok(json!({"projects": v}), text))
}

fn d_w() -> u32 {
    320
}
fn d_h() -> u32 {
    180
}
fn d_fps() -> u32 {
    30
}
fn d_rate() -> u32 {
    48_000
}
fn d_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CamSpec {
    #[serde(default = "d_w")]
    width: u32,
    #[serde(default = "d_h")]
    height: u32,
    #[serde(default = "d_fps")]
    fps: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MicSpec {
    #[serde(default = "d_rate")]
    rate: u32,
    /// 100 ms 1 kHz beep every second (sync marker).
    #[serde(default = "d_true")]
    beeps: bool,
    /// Audio file mixed into the mic (e.g. recorded speech), relative to the spec file.
    speech: Option<PathBuf>,
    #[serde(default)]
    speech_at_s: f64,
}

/// `--simulate` file: the scripted user actions plus simulated device settings.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SimSpec {
    script: Script,
    camera: Option<CamSpec>,
    mic: Option<MicSpec>,
}

/// Decode `path` to mono at `rate` for its whole duration.
fn load_clip(path: &Path, rate: u32) -> Result<Vec<f32>> {
    let src = MediaSource::File(path.to_path_buf());
    let dur = probe(&src)?
        .duration
        .ok_or_else(|| Error::InvalidInput(format!("{} has no duration", path.display())))?;
    let mut r = AudioReader::open(&src, rate, Some(ff::ChannelLayout::MONO))?
        .ok_or_else(|| Error::InvalidInput(format!("{} has no audio", path.display())))?;
    r.read((dur.as_secs_f64() * rate as f64).ceil() as usize)
}

pub fn record(dir: &Path, spec_path: &Path, ctx: &Ctx) -> Result<Out> {
    let mut p = open_project(dir)?;
    let text = std::fs::read_to_string(spec_path)
        .map_err(|e| Error::InvalidInput(format!("cannot read {}: {e}", spec_path.display())))?;
    let spec: SimSpec = serde_json::from_str(&text)
        .map_err(|e| Error::InvalidInput(format!("{}: {e}", spec_path.display())))?;
    spec.script.validate()?;
    let cam = spec.camera.unwrap_or(CamSpec {
        width: d_w(),
        height: d_h(),
        fps: d_fps(),
    });
    let mic = spec.mic.unwrap_or(MicSpec {
        rate: d_rate(),
        beeps: true,
        speech: None,
        speech_at_s: 0.0,
    });
    if cam.width == 0 || cam.height == 0 || cam.fps == 0 || mic.rate < 8000 || !mic.speech_at_s.is_finite() {
        return Err(Error::InvalidInput("bad simulated device settings".into()));
    }
    let end = spec.script.end;
    let camera = SimCamera::new(cam.width, cam.height, (cam.fps, 1), Ns::ZERO, end);
    let mut m = SimMic::new(mic.rate, 1, 1000.0, Ns::ZERO, end);
    if !mic.beeps {
        m = m.with_pattern(1.0, 0);
    }
    if let Some(s) = &mic.speech {
        let path = spec_path.parent().unwrap_or(Path::new(".")).join(s);
        m = m.with_clip(load_clip(&path, mic.rate)?, Ns::from_secs_f64(mic.speech_at_s));
    }
    let id = uuid::Uuid::new_v4();
    let source = p.source_media(dir)?;
    ctx.note(&format!(
        "recording simulated session {id} ({:.1} s)…",
        end.as_secs_f64()
    ));
    record_session(
        &spec.script,
        &source,
        &p.session_path(dir, id),
        Box::new(camera),
        Box::new(m),
    )?;
    p.sessions.push(id);
    save(dir, &p)?;
    let warning = index(&p, dir);
    Ok(Out::ok(
        json!({"session": id, "duration_s": secs(end), "simulated": true, "warnings": warning.iter().collect::<Vec<_>>()}),
        format!("recorded session {id}"),
    ))
}
