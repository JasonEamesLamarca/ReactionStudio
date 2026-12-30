//! `transcribe`, `subtitles export`, `audio mix`, `render` and `export`.
use super::{guard_output, open_project, pick_session, secs, timeline};
use crate::{Asset, CornerArg, Ctx, LayoutArg, Out, SubFormat, TimelineArg};
use rs_core::{Error, Result};
use rs_export::layout::{Corner, Layout, PipPos};
use rs_export::{Container, export_audio_tracks, export_combined_with_progress, export_reaction};
use rs_project::atomic::atomic_write;
use rs_project::format::Project;
use rs_project::store::save;
use rs_session::timeline::{CompositeTimeline, SegKind};
use rs_subtitles::edit::iso639_2;
use rs_subtitles::format::{to_ass, to_srt, to_vtt};
use rs_subtitles::style::ass_header;
use rs_subtitles::{Cue, CueDoc, CueRules, map_to_output};
use rs_transcribe::bench::{SurveyOpts, install_recommended, survey};
use rs_transcribe::models::{default_threads, ensure_model_with};
use rs_transcribe::run::{TranscribeOpts, Transcript, transcribe as run_transcribe};
use serde_json::json;
use std::path::{Path, PathBuf};
use uuid::Uuid;

fn transcript_path(p: &Project, dir: &Path, id: Uuid) -> PathBuf {
    p.transcripts_dir(dir).join(format!("{id}.json"))
}

fn read_transcript(p: &Project, dir: &Path, id: Uuid) -> Result<Option<Transcript>> {
    let path = transcript_path(p, dir, id);
    if !path.is_file() {
        return Ok(None);
    }
    let t = serde_json::from_slice(&std::fs::read(&path)?)
        .map_err(|e| Error::InvalidInput(format!("{}: {e}", path.display())))?;
    Ok(Some(t))
}

pub fn transcribe(
    dir: &Path,
    session: Option<&str>,
    model: &str,
    models_dir: Option<&Path>,
    language: &str,
    download: bool,
    ctx: &Ctx,
) -> Result<Out> {
    let p = open_project(dir)?;
    let (id, sd) = pick_session(&p, dir, session)?;
    let lang = match language {
        "auto" => None,
        l if l.len() == 2 && l.chars().all(|c| c.is_ascii_lowercase()) => Some(l.to_string()),
        l => {
            return Err(Error::InvalidInput(format!(
                "language '{l}' is not 'auto' or a two-letter code"
            )));
        }
    };
    let models = super::models::dir(models_dir)?;
    // `auto`: the best installed model for this computer; with downloads allowed, the
    // recommended one is installed first
    let model = if model == "auto" {
        let note = |m: &str| ctx.note(m);
        let r = if download {
            install_recommended(&models, None, &SurveyOpts::default(), &ctx.cancel, &note)?
        } else {
            let o = SurveyOpts {
                installed_only: true,
                ..SurveyOpts::default()
            };
            survey(&models, &o, &ctx.cancel, &note)?
        };
        if r.recommended.is_empty() {
            return Err(Error::InvalidInput(format!(
                "no Whisper model is installed in {}; run 'reactionstudio models install --recommended'",
                models.display()
            )));
        }
        ctx.note(&format!("model: {}", r.recommended));
        r.recommended
    } else {
        model.to_string()
    };
    let model_path = ensure_model_with(&model, &models, download, &ctx.cancel)?;
    let o = TranscribeOpts {
        model: model_path,
        language: lang,
        threads: default_threads(),
        word_timestamps: true,
        offset: sd.meta()?.mic_start,
    };
    let json_mode = ctx.json;
    let t = run_transcribe(&sd.mic(), &o, &ctx.cancel, &|f| {
        if !json_mode {
            eprint!("\rtranscribing {:3.0}%", f * 100.0);
        }
    })?;
    ctx.note("");
    let bytes = serde_json::to_vec_pretty(&t).map_err(|e| Error::Media(e.to_string()))?;
    std::fs::create_dir_all(p.transcripts_dir(dir))?;
    atomic_write(&transcript_path(&p, dir, id), &bytes)?;
    // edited subtitles are never replaced by a new transcript (regenerate them in the editor)
    let cues_kept = p.cues_path(dir, id).is_file();
    let text = t
        .segments
        .iter()
        .map(|s| s.text.trim())
        .collect::<Vec<_>>()
        .join(" ");
    Ok(Out::ok(
        json!({"session": id, "model": model, "language": t.language, "segments": t.segments.len(), "text": text,
               "path": transcript_path(&p, dir, id), "cues_kept": cues_kept}),
        if cues_kept {
            format!("[{}] {text}\n(the edited subtitles were kept)", t.language)
        } else {
            format!("[{}] {text}", t.language)
        },
    ))
}

/// The session's subtitles: the saved (edited) cue document, else one generated from the
/// transcript; `None` when there is neither.
fn cue_doc(p: &Project, dir: &Path, id: Uuid) -> Result<Option<CueDoc>> {
    let path = p.cues_path(dir, id);
    if path.is_file() {
        return Ok(Some(CueDoc::load(&path)?));
    }
    Ok(read_transcript(p, dir, id)?.map(|t| CueDoc::from_transcript(&t, &CueRules::default())))
}

fn need_doc(p: &Project, dir: &Path, id: Uuid) -> Result<CueDoc> {
    cue_doc(p, dir, id)?.ok_or_else(|| {
        Error::InvalidInput(format!(
            "session {id} has no transcript; run `reactionstudio transcribe` first"
        ))
    })
}

fn on_timeline(d: &CueDoc, tl: &CompositeTimeline, which: TimelineArg) -> Vec<Cue> {
    match which {
        TimelineArg::Session => d.cues.clone(),
        // both exports use the composite timeline as their output clock
        TimelineArg::Reaction | TimelineArg::Combined => map_to_output(&d.cues, tl),
    }
}

fn cue_lines(c: &[Cue]) -> String {
    c.iter()
        .enumerate()
        .map(|(i, c)| {
            format!(
                "{:>3}  {:>9.3} → {:>9.3}  {}",
                i + 1,
                c.start.as_secs_f64(),
                c.end.as_secs_f64(),
                c.text.replace('\n', " / ")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn subtitles_show(dir: &Path, session: Option<&str>) -> Result<Out> {
    let p = open_project(dir)?;
    let (id, _) = pick_session(&p, dir, session)?;
    let d = need_doc(&p, dir, id)?;
    let json = serde_json::to_value(&d).map_err(|e| Error::Media(e.to_string()))?;
    Ok(Out::ok(json, cue_lines(&d.cues)))
}

pub fn subtitles_set(dir: &Path, session: Option<&str>, file: &Path) -> Result<Out> {
    let p = open_project(dir)?;
    let (id, _) = pick_session(&p, dir, session)?;
    let mut d: CueDoc = serde_json::from_slice(&std::fs::read(file)?)
        .map_err(|e| Error::InvalidInput(format!("{}: {e}", file.display())))?;
    d.validate()?;
    d.edited = true;
    d.save(&p.cues_path(dir, id))?;
    let json = serde_json::to_value(&d).map_err(|e| Error::Media(e.to_string()))?;
    Ok(Out::ok(
        json,
        format!("saved {} cues for session {id}", d.cues.len()),
    ))
}

fn write_text(path: &Path, text: &str) -> Result<()> {
    if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d)?;
    }
    atomic_write(path, text.as_bytes())
}

pub fn subtitles(
    dir: &Path,
    session: Option<&str>,
    format: SubFormat,
    which: TimelineArg,
    out: &Path,
) -> Result<Out> {
    let p = open_project(dir)?;
    let (id, sd) = pick_session(&p, dir, session)?;
    guard_output(&p, dir, out)?;
    let d = need_doc(&p, dir, id)?;
    let c = on_timeline(&d, &timeline(&sd)?, which);
    let text = match format {
        SubFormat::Srt => to_srt(&c),
        SubFormat::Vtt => to_vtt(&c),
        SubFormat::Ass => to_ass(&c, &d.style),
    };
    write_text(out, &text)?;
    Ok(Out::ok(
        json!({"session": id, "cues": c.len(), "path": out}),
        format!("wrote {} cues to {}", c.len(), out.display()),
    ))
}

pub fn audio_mix(dir: &Path, session: Option<&str>, out: &Path, ctx: &Ctx) -> Result<Out> {
    let p = open_project(dir)?;
    let (id, sd) = pick_session(&p, dir, session)?;
    guard_output(&p, dir, out)?;
    for f in ["original.m4a", "commentary.m4a", "commentary_original.m4a"] {
        guard_output(&p, dir, &out.join(f))?;
    }
    ctx.note("rendering audio tracks…");
    let files = export_audio_tracks(
        &sd,
        &timeline(&sd)?,
        &p.source_media(dir)?,
        &p.export.mix,
        out,
        &ctx.cancel,
    )?;
    let text = files
        .iter()
        .map(|f| f.display().to_string())
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Out::ok(json!({"session": id, "files": files}), text))
}

pub struct RenderOpts {
    pub layout: Option<LayoutArg>,
    pub corner: Option<CornerArg>,
    pub size: Option<f32>,
    pub preset: Option<String>,
    pub crf: Option<u8>,
    pub no_subtitles: bool,
    pub burn_subtitles: Option<String>,
    pub encoder: Option<String>,
}

/// Apply the command-line overrides to the project's saved settings.
fn apply(p: &mut Project, o: &RenderOpts) -> Result<()> {
    let s = &mut p.export;
    if let Some(l) = o.layout {
        s.layout = match l {
            LayoutArg::Pip => match s.layout {
                Layout::Pip { .. } => s.layout,
                _ => Layout::default(),
            },
            LayoutArg::SideBySide => Layout::SideBySide,
            LayoutArg::Split => Layout::Split,
            LayoutArg::ReactionOnly => Layout::ReactionOnly,
            LayoutArg::OriginalOnly => Layout::OriginalOnly,
        };
    }
    if o.corner.is_some() || o.size.is_some() {
        if !matches!(s.layout, Layout::Pip { .. }) {
            if o.layout.is_some() {
                return Err(Error::InvalidInput(
                    "--corner and --size apply to the pip layout".into(),
                ));
            }
            s.layout = Layout::default();
        }
        if let Layout::Pip { pos, width_frac, .. } = &mut s.layout {
            if let Some(c) = o.corner {
                *pos = PipPos::Corner(match c {
                    CornerArg::Tl => Corner::TopLeft,
                    CornerArg::Tr => Corner::TopRight,
                    CornerArg::Bl => Corner::BottomLeft,
                    CornerArg::Br => Corner::BottomRight,
                });
            }
            if let Some(f) = o.size {
                if !(0.05..=1.0).contains(&f) {
                    return Err(Error::InvalidInput(format!("--size {f} is outside 0.05..=1")));
                }
                *width_frac = f;
            }
        }
    }
    if let Some(pr) = &o.preset {
        if !rs_export::PRESETS.contains(&pr.as_str()) {
            return Err(Error::InvalidInput(format!("unknown x264 preset '{pr}'")));
        }
        s.preset = pr.clone();
    }
    if let Some(e) = &o.encoder {
        s.encoder = match e.as_str() {
            "auto" => rs_export::EncoderChoice::Auto,
            "software" => rs_export::EncoderChoice::Software,
            n if rs_media::hwenc::known(n) => rs_export::EncoderChoice::Named(n.to_string()),
            n => {
                return Err(Error::InvalidInput(format!(
                    "unknown --encoder '{n}' (auto, software, or one of the hw_encoders in diagnostics)"
                )));
            }
        };
    }
    if let Some(b) = &o.burn_subtitles {
        s.burn_subtitles = match b.as_str() {
            "on" => true,
            "off" => false,
            v => {
                return Err(Error::InvalidInput(format!(
                    "--burn-subtitles {v} is not 'on' or 'off'"
                )));
            }
        };
    }
    if let Some(c) = o.crf {
        if c > 51 {
            return Err(Error::InvalidInput(format!("--crf {c} is outside 0..=51")));
        }
        s.crf = c;
    }
    Ok(())
}

pub fn render(dir: &Path, session: Option<&str>, o: RenderOpts, ctx: &Ctx) -> Result<Out> {
    let mut p = open_project(dir)?;
    let (id, sd) = pick_session(&p, dir, session)?;
    apply(&mut p, &o)?;
    save(dir, &p)?;
    let tl = timeline(&sd)?;
    let ext = match p.export.container {
        Container::Mp4 => "mp4",
        Container::Mkv => "mkv",
    };
    let exports = p.exports_dir(dir);
    std::fs::create_dir_all(&exports)?;
    let doc = if o.no_subtitles {
        None
    } else {
        cue_doc(&p, dir, id)?
    };
    let srt = match doc.filter(|d| !d.cues.is_empty()) {
        None => None,
        Some(d) => {
            let c = on_timeline(&d, &tl, TimelineArg::Combined);
            let path = p.subtitles_dir(dir).join(format!("{id}.srt"));
            write_text(&path, &to_srt(&c))?;
            p.export.subtitles = rs_export::SubtitleMeta {
                language: Some(iso639_2(d.language.as_deref()).to_string()),
                ass_header: Some(ass_header(&d.style)),
                burn: Some(d.style.burn()),
            };
            Some(path)
        }
    };
    let reaction = exports.join(format!("reaction.{ext}"));
    let combined = exports.join(format!("combined.{ext}"));
    ctx.note("rendering reaction…");
    let r1 = export_reaction(&sd, &tl, srt.as_deref(), &p.export, &reaction, &ctx.cancel)?;
    ctx.note("rendering combined…");
    let json_mode = ctx.json;
    let mut last = -1i64;
    let r2 = export_combined_with_progress(
        &sd,
        &tl,
        &p.source_media(dir)?,
        srt.as_deref(),
        &p.export,
        &combined,
        &ctx.cancel,
        &mut |f| {
            let pct = (f * 100.0) as i64;
            if !json_mode && pct != last {
                last = pct;
                eprint!("\rcombined {pct:3}%");
            }
        },
    )?;
    ctx.note("");
    let mut warnings = r1.warnings.clone();
    warnings.extend(r2.warnings.iter().cloned());
    if srt.is_none() && !o.no_subtitles {
        warnings
            .push("no transcript or no subtitle cues for this session: exported without subtitles".into());
    }
    let mut text = format!("{}\n{}", reaction.display(), combined.display());
    for w in &warnings {
        text += &format!("\nwarning: {w}");
    }
    Ok(Out::ok(
        json!({"session": id, "reaction": reaction, "combined": combined, "subtitles": srt.is_some(),
               "reencoded": r2.reencoded, "downscaled_from": r2.downscaled_from, "warnings": warnings,
               "encoder": r2.encoder, "reaction_encoder": r1.encoder}),
        text,
    ))
}

fn timeline_json(tl: &CompositeTimeline) -> serde_json::Value {
    let segs: Vec<_> = tl
        .segments
        .iter()
        .map(|s| {
            let base = json!({"out_start_s": secs(s.out_start), "out_end_s": secs(s.out_end), "session_start_s": secs(s.session_start)});
            let mut v = base;
            match s.kind {
                SegKind::Play { src_start, rate } => {
                    v["kind"] = "play".into();
                    v["src_start_s"] = secs(src_start).into();
                    v["rate"] = rate.into();
                }
                SegKind::Freeze { src_pos } => {
                    v["kind"] = "freeze".into();
                    v["src_pos_s"] = secs(src_pos).into();
                }
            }
            v
        })
        .collect();
    json!({"duration_s": secs(tl.duration), "segments": segs})
}

/// Copy `from` to `to` through a temporary file in the destination directory.
fn copy_atomic(from: &Path, to: &Path) -> Result<()> {
    let parent = to
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(
        ".{}.tmp-{}",
        to.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(),
        Uuid::new_v4()
    ));
    let r = std::fs::copy(from, &tmp).and_then(|_| std::fs::rename(&tmp, to));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(r?)
}

pub fn export(dir: &Path, session: Option<&str>, asset: Asset, out: &Path) -> Result<Out> {
    let p = open_project(dir)?;
    let (id, sd) = pick_session(&p, dir, session)?;
    guard_output(&p, dir, out)?;
    match asset {
        Asset::Mic => copy_atomic(&sd.mic(), out)?,
        Asset::Camera => copy_atomic(&sd.camera(), out)?,
        Asset::Transcript => {
            let t = transcript_path(&p, dir, id);
            if !t.is_file() {
                return Err(Error::InvalidInput(format!("session {id} has no transcript")));
            }
            copy_atomic(&t, out)?
        }
        Asset::Srt | Asset::Vtt | Asset::Ass => {
            let d = need_doc(&p, dir, id)?;
            let c = on_timeline(&d, &timeline(&sd)?, TimelineArg::Combined);
            write_text(
                out,
                &match asset {
                    Asset::Srt => to_srt(&c),
                    Asset::Vtt => to_vtt(&c),
                    _ => to_ass(&c, &d.style),
                },
            )?
        }
        Asset::Timeline => {
            let v = timeline_json(&timeline(&sd)?);
            write_text(
                out,
                &(serde_json::to_string_pretty(&v).map_err(|e| Error::Media(e.to_string()))? + "\n"),
            )?
        }
    }
    Ok(Out::ok(
        json!({"session": id, "path": out}),
        format!("wrote {}", out.display()),
    ))
}
