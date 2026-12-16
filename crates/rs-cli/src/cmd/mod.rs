//! Command implementations.
mod bench;
mod diag;
mod live;
mod project;
mod work;

use crate::{
    AudioCmd, BenchmarkCmd, Cmd, Ctx, DevicesCmd, MediaCmd, Out, ProjectCmd, SessionCmd, SubtitlesCmd,
};
use rs_core::time::Ns;
use rs_core::{Error, Result};
use rs_project::format::Project;
use rs_project::store::load;
use rs_session::journal::read_journal;
use rs_session::record::SessionDir;
use rs_session::timeline::{CompositeTimeline, reconstruct};
use std::path::Path;
use uuid::Uuid;

pub fn run(cmd: Cmd, ctx: &Ctx) -> Result<Out> {
    match cmd {
        Cmd::Media {
            cmd: MediaCmd::Inspect { src, allow_remote },
        } => diag::inspect(&src, allow_remote),
        Cmd::Diagnostics => diag::diagnostics(),
        Cmd::Project {
            cmd: ProjectCmd::Create { dir, source, name },
        } => project::create(&dir, &source, &name),
        Cmd::Project {
            cmd: ProjectCmd::Validate { dir },
        } => project::validate(&dir),
        Cmd::Project {
            cmd: ProjectCmd::List,
        } => project::list(),
        Cmd::Session {
            cmd:
                SessionCmd::Record {
                    project,
                    simulate,
                    live,
                    duration,
                    camera,
                    mic,
                    script,
                },
        } => match (live, simulate) {
            (true, _) => live::record(
                &project,
                live::LiveArgs {
                    duration: duration.unwrap_or(0.0),
                    camera: camera.as_deref(),
                    mic: mic.as_deref(),
                    script: script.as_deref(),
                },
                ctx,
            ),
            (false, Some(spec)) => project::record(&project, &spec, ctx),
            (false, None) => Err(Error::InvalidInput("give --simulate <spec> or --live".into())),
        },
        Cmd::Devices {
            cmd: DevicesCmd::List,
        } => live::devices(),
        Cmd::Benchmark {
            cmd: BenchmarkCmd::Render { minutes },
        } => bench::render(minutes, ctx),
        Cmd::Transcribe {
            project,
            session,
            model,
            language,
            download_model,
        } => work::transcribe(
            &project,
            session.as_deref(),
            &model,
            &language,
            download_model,
            ctx,
        ),
        Cmd::Subtitles {
            cmd:
                SubtitlesCmd::Export {
                    project,
                    session,
                    format,
                    timeline,
                    output,
                },
        } => work::subtitles(&project, session.as_deref(), format, timeline, &output),
        Cmd::Audio {
            cmd:
                AudioCmd::Mix {
                    project,
                    session,
                    output,
                },
        } => work::audio_mix(&project, session.as_deref(), &output, ctx),
        Cmd::Render {
            project,
            session,
            layout,
            corner,
            size,
            preset,
            crf,
            no_subtitles,
        } => work::render(
            &project,
            session.as_deref(),
            work::RenderOpts {
                layout,
                corner,
                size,
                preset,
                crf,
                no_subtitles,
            },
            ctx,
        ),
        Cmd::Export {
            project,
            session,
            asset,
            output,
        } => work::export(&project, session.as_deref(), asset, &output),
    }
}

/// Load a project; a missing directory or file is invalid input, not an I/O failure.
pub fn open_project(dir: &Path) -> Result<Project> {
    if !dir.join("project.json").is_file() {
        return Err(Error::InvalidInput(format!(
            "{} is not a ReactionStudio project (no project.json)",
            dir.display()
        )));
    }
    load(dir)
}

/// The requested session, or the most recent one.
pub fn pick_session(p: &Project, dir: &Path, id: Option<&str>) -> Result<(Uuid, SessionDir)> {
    let id = match id {
        Some(s) => {
            Uuid::parse_str(s).map_err(|_| Error::InvalidInput(format!("'{s}' is not a session id")))?
        }
        None => *p
            .sessions
            .last()
            .ok_or_else(|| Error::InvalidInput("the project has no sessions; record one first".into()))?,
    };
    Ok((id, p.session(dir, id)?))
}

pub fn timeline(sd: &SessionDir) -> Result<CompositeTimeline> {
    reconstruct(&read_journal(&sd.journal())?, sd.meta()?.source_duration)
}

pub fn secs(t: Ns) -> f64 {
    (t.as_secs_f64() * 1000.0).round() / 1000.0
}

/// `path` made absolute with `.`/`..` removed and the longest existing prefix canonicalized
/// (symlinks resolved), so two spellings of one file compare equal.
fn resolve(path: &Path) -> Result<std::path::PathBuf> {
    use std::path::{Component, PathBuf};
    let mut lex = PathBuf::new();
    for c in std::path::absolute(path)?.components() {
        match c {
            Component::ParentDir => {
                lex.pop();
            }
            Component::CurDir => {}
            other => lex.push(other),
        }
    }
    let mut rest = Vec::new();
    let mut base = lex.as_path();
    loop {
        if let Ok(c) = base.canonicalize() {
            let mut out = c;
            out.extend(rest.iter().rev());
            return Ok(out);
        }
        match (base.file_name(), base.parent()) {
            (Some(n), Some(p)) => {
                rest.push(n.to_os_string());
                base = p;
            }
            _ => return Ok(lex),
        }
    }
}

/// Refuse an output path that is the project's original media or lies inside `sessions/`
/// (spec §14: originals and captures are never modified).
pub fn guard_output(p: &Project, dir: &Path, out: &Path) -> Result<()> {
    let target = resolve(out)?;
    let src = resolve(&p.source_path(dir)?)?;
    let sessions = resolve(&dir.join("sessions"))?;
    if target == src {
        return Err(Error::InvalidInput(format!(
            "{} is the project's original video; choose another output",
            out.display()
        )));
    }
    if target.starts_with(&sessions) {
        return Err(Error::InvalidInput(format!(
            "{} is inside the recorded sessions; choose another output",
            out.display()
        )));
    }
    Ok(())
}
