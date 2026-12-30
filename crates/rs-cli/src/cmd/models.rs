//! `models list | recommend | install | remove`.
use crate::{Ctx, ModelsCmd, Out};
use rs_core::{Error, Result};
use rs_transcribe::bench::{Cache, Recommendation, SurveyOpts, install_recommended, survey};
use rs_transcribe::models::{
    catalog, default_model_dir, default_threads, ensure_model_with, install_from, installed, remove,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The models folder: `--models-dir`, else the user cache folder.
pub fn dir(models_dir: Option<&Path>) -> Result<PathBuf> {
    match models_dir {
        Some(d) => Ok(d.to_path_buf()),
        None => default_model_dir(),
    }
}

pub fn run(cmd: ModelsCmd, models_dir: Option<&Path>, ctx: &Ctx) -> Result<Out> {
    let dir = dir(models_dir)?;
    match cmd {
        ModelsCmd::List => list(&dir),
        ModelsCmd::Recommend {
            min_speed,
            english,
            refresh,
        } => {
            let o = SurveyOpts {
                target_speed: target(min_speed)?,
                english,
                refresh,
                ..SurveyOpts::default()
            };
            let r = survey(&dir, &o, &ctx.cancel, &|m| ctx.note(m))?;
            Ok(report(&dir, &r, english))
        }
        ModelsCmd::Install {
            names,
            recommended: true,
            from,
            min_speed,
            english,
        } => {
            debug_assert!(names.is_empty());
            let o = SurveyOpts {
                target_speed: target(min_speed)?,
                english,
                ..SurveyOpts::default()
            };
            let r = install_recommended(&dir, from.as_deref(), &o, &ctx.cancel, &|m| ctx.note(m))?;
            Ok(report(&dir, &r, english))
        }
        ModelsCmd::Install { names, from, .. } => install(&dir, &names, from.as_deref(), ctx),
        ModelsCmd::Remove { names } => {
            // all or nothing: every name is checked before the first file is deleted
            for n in &names {
                if !installed(n, &dir)? {
                    return Err(Error::InvalidInput(format!(
                        "model '{n}' is not installed in {}",
                        dir.display()
                    )));
                }
            }
            for n in &names {
                remove(n, &dir)?;
            }
            Ok(Out::ok(
                json!({"dir": dir, "removed": names}),
                format!("removed {}", names.join(", ")),
            ))
        }
    }
}

fn target(min_speed: f64) -> Result<f64> {
    if min_speed.is_finite() && min_speed > 0.0 {
        Ok(min_speed)
    } else {
        Err(Error::InvalidInput(
            "--min-speed must be a positive number".into(),
        ))
    }
}

fn mb(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(1_000_000))
}

fn list(dir: &Path) -> Result<Out> {
    let cache = Cache::load(dir);
    let threads = default_threads();
    let mut rows = Vec::new();
    let mut text = format!("Models folder: {}\n", dir.display());
    for m in catalog() {
        let inst = installed(&m.name, dir)?;
        let speed = if inst { cache.get(&m, threads) } else { None };
        text += &format!(
            "  {:9} {:>7}  {:12}  {}{}\n",
            m.name,
            mb(m.size_bytes),
            if m.multilingual {
                "multilingual"
            } else {
                "English only"
            },
            if inst { "installed" } else { "not installed" },
            speed
                .map(|s| format!(", {:.1}× real time", s.speed))
                .unwrap_or_default(),
        );
        rows.push(json!({
            "name": m.name, "size_bytes": m.size_bytes, "multilingual": m.multilingual,
            "licence": m.licence, "ram_bytes": m.ram_bytes, "installed": inst,
            "speed": speed.map(|s| s.speed),
        }));
    }
    Ok(Out::ok(json!({"dir": dir, "models": rows}), text.trim_end()))
}

/// A recommendation as JSON (with the raw measurements) and as a table.
fn report(dir: &Path, r: &Recommendation, english: bool) -> Out {
    let cache = Cache::load(dir);
    let cat = catalog();
    let mut v = serde_json::to_value(r).unwrap_or(Value::Null);
    v["dir"] = json!(dir);
    let mut text = format!(
        "Threads: {}   Memory available: {}   Target: {:.1}× real time\n",
        r.threads,
        r.memory_available.map(mb).unwrap_or_else(|| "unknown".into()),
        r.target_speed
    );
    for (i, m) in r.models.iter().enumerate() {
        let s = cat
            .iter()
            .find(|c| c.name == m.name)
            .and_then(|c| cache.get(c, r.threads))
            .filter(|_| m.measured);
        v["models"][i]["encode_s"] = json!(s.map(|s| s.encode_s));
        v["models"][i]["decode_step_s"] = json!(s.map(|s| s.decode_step_s));
        if m.multilingual == english {
            continue;
        }
        text += &format!(
            "  {:9} {:>14}  {:9}  {}{}\n",
            m.name,
            match m.speed {
                Some(s) => format!("{s:.1}× real time"),
                None => "not measured".into(),
            },
            match (m.speed, m.measured) {
                (Some(_), true) => "measured",
                (Some(_), false) => "estimated",
                (None, _) => "",
            },
            if m.installed { "installed" } else { "not installed" },
            if m.fits_memory {
                ""
            } else {
                ", does not fit in memory"
            },
        );
    }
    text += &format!("Recommended: {}\n{}", r.recommended, r.reason);
    Out::ok(v, text)
}

fn install(dir: &Path, names: &[String], from: Option<&Path>, ctx: &Ctx) -> Result<Out> {
    // unknown names fail before anything is downloaded
    for n in names {
        rs_transcribe::models::find(n)?;
    }
    let mut rows = Vec::new();
    let mut text = Vec::new();
    for n in names {
        let already = installed(n, dir)?;
        let path = match from {
            Some(f) => install_from(n, f, dir)?,
            None => {
                if !already {
                    ctx.note(&format!("downloading {n}"));
                }
                ensure_model_with(n, dir, true, &ctx.cancel)?
            }
        };
        text.push(format!(
            "{n}: {} ({})",
            if already {
                "already installed, verified"
            } else {
                "installed"
            },
            path.display()
        ));
        rows.push(json!({"name": n, "path": path, "already_installed": already}));
    }
    Ok(Out::ok(json!({"dir": dir, "installed": rows}), text.join("\n")))
}
