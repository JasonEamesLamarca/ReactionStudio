//! Command implementations.
mod bench;
mod diag;
mod live;
mod models;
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
        Cmd::Project {
            cmd: ProjectCmd::Duplicate { src, dst, name },
        } => project::duplicate(&src, &dst, &name),
        Cmd::Project {
            cmd:
                ProjectCmd::Archive {
                    dir,
                    output,
                    include_source,
                    include_exports,
                },
        } => project::archive(&dir, &output, include_source, include_exports),
        Cmd::Project {
            cmd: ProjectCmd::Restore { zip, dst },
        } => project::restore(&zip, &dst),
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
            models_dir,
            language,
            download_model,
        } => work::transcribe(
            &project,
            session.as_deref(),
            &model,
            models_dir.as_deref(),
            &language,
            download_model,
            ctx,
        ),
        Cmd::Models { models_dir, cmd } => models::run(cmd, models_dir.as_deref(), ctx),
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
        Cmd::Subtitles {
            cmd: SubtitlesCmd::Show { project, session },
        } => work::subtitles_show(&project, session.as_deref()),
        Cmd::Subtitles {
            cmd:
                SubtitlesCmd::Set {
                    project,
                    file,
                    session,
                },
        } => work::subtitles_set(&project, session.as_deref(), &file),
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
            burn_subtitles,
            encoder,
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
                burn_subtitles,
                encoder,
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

pub use rs_project::guard::guard_output;
