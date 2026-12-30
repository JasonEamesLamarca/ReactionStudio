//! How fast this computer runs each Whisper model, and which model to use.
//!
//! The speed is measured on the engine itself, with no audio file: the encoder is timed on one
//! 30 s window and the decoder on a fixed number of steps. Neither cost depends on what is said.
//! [`ENCODES_PER_WINDOW`] and [`TOKENS_PER_WINDOW`] turn the two into the time for 30 s of
//! commentary; they were calibrated against real transcription in the lab and checked on other
//! hardware (docs/plan/STATUS.md, "Model selection"). The result is an estimate of real
//! transcription speed, good enough to choose between models that differ by a factor of two or more.
use crate::models::{self, ModelEntry};
use crate::run::{install_logging, werr};
use rs_core::{CancelToken, Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;
use whisper_rs::{WhisperContext, WhisperContextParameters};

/// Encoder passes that 30 s of commentary cost. More than one: Whisper moves on from the last
/// complete phrase, not in whole windows, and every separate stretch of speech costs a full pass.
pub const ENCODES_PER_WINDOW: f64 = 2.0;
/// Bare decoder steps that 30 s of speech cost (calibrated, see the module text). It is several
/// times the number of tokens: real decoding also samples, timestamps and sometimes retries.
pub const TOKENS_PER_WINDOW: f64 = 450.0;
/// The default target: transcription at least twice as fast as the recording plays.
pub const DEFAULT_TARGET_SPEED: f64 = 2.0;
/// Memory left for the rest of the system when a model is judged to fit.
const HEADROOM: u64 = 1 << 30;
const WINDOW_S: f64 = 30.0;
const DECODE_STEPS: usize = 48;

/// One measurement of a model on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Speed {
    /// Loading the model file.
    pub load_s: f64,
    /// The encoder on one 30 s window.
    pub encode_s: f64,
    /// One decoder step (the median of the timed steps).
    pub decode_step_s: f64,
    /// Seconds of speech transcribed per second of work.
    pub speed: f64,
}

/// Seconds of speech per second of work, from the two measured costs.
pub fn speed_factor(encode_s: f64, decode_step_s: f64) -> f64 {
    WINDOW_S / (ENCODES_PER_WINDOW * encode_s + TOKENS_PER_WINDOW * decode_step_s)
}

/// Time the model at `model` with `threads` threads. Takes about as long as transcribing 30 s.
pub fn measure(model: &Path, threads: u32, cancel: &CancelToken) -> Result<Speed> {
    install_logging();
    let threads = threads.max(1) as usize;
    cancel.check()?;
    let t = Instant::now();
    let ctx = WhisperContext::new_with_params(model, WhisperContextParameters::default()).map_err(werr)?;
    let mut state = ctx.create_state().map_err(werr)?;
    let load_s = t.elapsed().as_secs_f64();
    cancel.check()?;
    let pcm = vec![0f32; (WINDOW_S as usize) * 16_000];
    state.pcm_to_mel(&pcm, threads).map_err(werr)?;
    let t = Instant::now();
    state.encode(0, threads).map_err(werr)?;
    let encode_s = t.elapsed().as_secs_f64();
    cancel.check()?;
    // the decoder's cost per step does not depend on the token; the first call is the prompt
    let sot = ctx.token_sot();
    state.decode(&[sot], 0, threads).map_err(werr)?;
    // the median: a step that waited for a busy processor does not count for more than one
    let mut steps = Vec::with_capacity(DECODE_STEPS);
    for i in 0..DECODE_STEPS {
        let t = Instant::now();
        state.decode(&[sot], 1 + i, threads).map_err(werr)?;
        steps.push(t.elapsed().as_secs_f64());
    }
    steps.sort_by(f64::total_cmp);
    let decode_step_s = steps[DECODE_STEPS / 2];
    cancel.check()?;
    Ok(Speed {
        load_s,
        encode_s,
        decode_step_s,
        speed: speed_factor(encode_s, decode_step_s),
    })
}

/// One catalogue model as this computer runs it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelSpeed {
    pub name: String,
    /// Accuracy order (higher is more accurate).
    pub rank: u8,
    pub installed: bool,
    pub multilingual: bool,
    pub size_bytes: u64,
    /// Seconds of speech per second of work; `None` when nothing has been measured yet.
    pub speed: Option<f64>,
    /// `false`: `speed` is an estimate from another model's measurement.
    pub measured: bool,
    pub fits_memory: bool,
    pub meets_target: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recommendation {
    /// The model to use; empty when there is no candidate (nothing installed and installed-only).
    pub recommended: String,
    pub reason: String,
    pub target_speed: f64,
    pub threads: u32,
    pub memory_available: Option<u64>,
    pub models: Vec<ModelSpeed>,
}

/// What [`recommend`] decides from.
#[derive(Debug, Clone)]
pub struct Inputs {
    pub catalog: Vec<ModelEntry>,
    pub installed: Vec<String>,
    /// Measured speed by model name.
    pub measured: BTreeMap<String, f64>,
    pub memory_available: Option<u64>,
    pub target_speed: f64,
    pub threads: u32,
    /// Choose among the English-only (`.en`) models instead of the multilingual ones.
    pub english: bool,
    /// Choose among installed models only.
    pub installed_only: bool,
}

/// The most accurate model that meets the target speed and fits in memory; `tiny` when none does.
pub fn recommend(i: &Inputs) -> Recommendation {
    let estimate = |m: &ModelEntry| -> Option<(f64, bool)> {
        if let Some(s) = i.measured.get(&m.name) {
            return Some((*s, true));
        }
        // the measured model nearest in size; of two equally near, the larger one
        let r = i
            .catalog
            .iter()
            .filter(|c| i.measured.contains_key(&c.name))
            .min_by_key(|c| ((c.rank as i32 - m.rank as i32).abs(), std::cmp::Reverse(c.rank)))?;
        Some((i.measured[&r.name] * r.relative_cost / m.relative_cost, false))
    };
    let models: Vec<ModelSpeed> = i
        .catalog
        .iter()
        .map(|m| {
            let est = estimate(m);
            let speed = est.map(|e| e.0);
            ModelSpeed {
                name: m.name.clone(),
                rank: m.rank,
                installed: i.installed.contains(&m.name),
                multilingual: m.multilingual,
                size_bytes: m.size_bytes,
                speed,
                measured: est.is_some_and(|e| e.1),
                fits_memory: i
                    .memory_available
                    .is_none_or(|a| m.ram_bytes <= a.saturating_sub(HEADROOM)),
                meets_target: speed.is_some_and(|s| s >= i.target_speed),
            }
        })
        .collect();
    let candidates: Vec<&ModelSpeed> = models
        .iter()
        .filter(|m| m.multilingual != i.english && (!i.installed_only || m.installed))
        .collect();
    let best = candidates
        .iter()
        .filter(|m| m.meets_target && m.fits_memory)
        .max_by_key(|m| m.rank);
    let smallest = candidates.iter().min_by_key(|m| m.rank);
    let (recommended, reason) = match (best, smallest) {
        (Some(m), _) => (
            m.name.clone(),
            format!(
                "'{}' is the most accurate model that runs at least {:.1}× faster than real time here ({:.1}×{}) and fits in memory",
                m.name,
                i.target_speed,
                m.speed.unwrap_or(0.0),
                if m.measured { "" } else { ", estimated" }
            ),
        ),
        (None, Some(m)) if m.speed.is_some() => (
            m.name.clone(),
            format!(
                "no model reaches {:.1}× real time and fits in memory; '{}' is the fastest but is slower than the target ({:.1}×{})",
                i.target_speed,
                m.name,
                m.speed.unwrap_or(0.0),
                if m.measured { "" } else { ", estimated" }
            ),
        ),
        (None, Some(m)) => (
            m.name.clone(),
            format!(
                "nothing has been measured on this computer yet; '{}' is the smallest model",
                m.name
            ),
        ),
        (None, None) => (String::new(), "no Whisper model is installed".into()),
    };
    Recommendation {
        recommended,
        reason,
        target_speed: i.target_speed,
        threads: i.threads,
        memory_available: i.memory_available,
        models,
    }
}

impl Recommendation {
    /// The models of one language kind in order of preference: those that meet the target and fit
    /// in memory, most accurate first, then the others, smallest first.
    pub fn ranked(&self, english: bool) -> Vec<&ModelSpeed> {
        let mut good: Vec<&ModelSpeed> = Vec::new();
        let mut rest: Vec<&ModelSpeed> = Vec::new();
        for m in self.models.iter().filter(|m| m.multilingual != english) {
            if m.meets_target && m.fits_memory {
                good.push(m);
            } else {
                rest.push(m);
            }
        }
        good.sort_by_key(|m| std::cmp::Reverse(m.rank));
        rest.sort_by_key(|m| m.rank);
        good.extend(rest);
        good
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct CacheEntry {
    name: String,
    sha256: String,
    threads: u32,
    version: String,
    speed: Speed,
}

/// Measurements kept in `<models dir>/speed.json`. An entry counts only for the same model file,
/// thread count and app version.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Cache {
    entries: Vec<CacheEntry>,
}

const VERSION: &str = env!("CARGO_PKG_VERSION");

impl Cache {
    fn path(dir: &Path) -> PathBuf {
        dir.join("speed.json")
    }

    /// The saved measurements; a missing or unreadable file is an empty cache.
    pub fn load(dir: &Path) -> Cache {
        std::fs::read(Self::path(dir))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn matches(e: &CacheEntry, m: &ModelEntry, threads: u32) -> bool {
        e.name == m.name && e.sha256 == m.sha256 && e.threads == threads && e.version == VERSION
    }

    pub fn get(&self, m: &ModelEntry, threads: u32) -> Option<Speed> {
        self.entries
            .iter()
            .find(|e| Self::matches(e, m, threads))
            .map(|e| e.speed)
    }

    pub fn put(&mut self, m: &ModelEntry, threads: u32, speed: Speed) {
        self.entries.retain(|e| e.name != m.name);
        self.entries.push(CacheEntry {
            name: m.name.clone(),
            sha256: m.sha256.clone(),
            threads,
            version: VERSION.into(),
            speed,
        });
    }

    /// Write the file through a temporary file and a rename.
    pub fn save(&self, dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| Error::Media(e.to_string()))?;
        let tmp = dir.join(format!(".speed.json.part-{}", uuid::Uuid::new_v4()));
        let r = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, Self::path(dir)));
        if r.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        Ok(r?)
    }
}

/// Options of [`survey`].
#[derive(Debug, Clone, Copy)]
pub struct SurveyOpts {
    pub target_speed: f64,
    pub english: bool,
    pub installed_only: bool,
    /// Measure every installed model again, ignoring saved measurements.
    pub refresh: bool,
    /// Measure installed models that have no saved measurement (`false`: only read the cache).
    pub measure_missing: bool,
}

impl Default for SurveyOpts {
    fn default() -> Self {
        SurveyOpts {
            target_speed: DEFAULT_TARGET_SPEED,
            english: false,
            installed_only: false,
            refresh: false,
            measure_missing: true,
        }
    }
}

/// The recommendation for this computer and the models in `dir`. Installed models are verified
/// (size and SHA-256) before they are measured; `note` is told what is happening ("measuring base").
pub fn survey(
    dir: &Path,
    o: &SurveyOpts,
    cancel: &CancelToken,
    note: &dyn Fn(&str),
) -> Result<Recommendation> {
    let catalog = models::catalog();
    let installed = models::installed_names(dir);
    let threads = models::default_threads();
    let mut cache = Cache::load(dir);
    let mut measured = BTreeMap::new();
    let mut changed = false;
    for m in catalog.iter().filter(|m| installed.contains(&m.name)) {
        let saved = if o.refresh { None } else { cache.get(m, threads) };
        let speed = match saved {
            Some(s) => Some(s),
            None if o.refresh || o.measure_missing => {
                note(&format!("measuring {}", m.name));
                let path = models::ensure_entry_with(m, dir, false, cancel)?;
                let s = measure(&path, threads, cancel)?;
                cache.put(m, threads, s);
                changed = true;
                Some(s)
            }
            None => None,
        };
        if let Some(s) = speed {
            measured.insert(m.name.clone(), s.speed);
        }
    }
    if changed {
        cache.save(dir)?;
    }
    Ok(recommend(&Inputs {
        catalog,
        installed,
        measured,
        memory_available: rs_core::sys::memory().map(|m| m.available),
        target_speed: o.target_speed,
        threads,
        english: o.english,
        installed_only: o.installed_only,
    }))
}

/// Install the model this computer should use and return the final recommendation, whose
/// `recommended` model is installed and measured.
///
/// A model can only be measured once it is installed, so this goes step by step: with nothing
/// installed the smallest model comes first; then the pick (from measurements and estimates) is
/// installed and measured, until the pick is an installed model. With `from` (a folder of model
/// files) only models present there or already installed are considered, and nothing is downloaded.
pub fn install_recommended(
    dir: &Path,
    from: Option<&Path>,
    o: &SurveyOpts,
    cancel: &CancelToken,
    note: &dyn Fn(&str),
) -> Result<Recommendation> {
    let o = SurveyOpts {
        installed_only: false,
        measure_missing: true,
        ..*o
    };
    let mut refresh = o.refresh;
    loop {
        cancel.check()?;
        let mut r = survey(dir, &SurveyOpts { refresh, ..o }, cancel, note)?;
        refresh = false;
        let mut pick = None;
        for m in r.ranked(o.english) {
            if m.installed || from.is_none_or(|f| models::available_in(&m.name, f).unwrap_or(false)) {
                pick = Some(m.clone());
                break;
            }
        }
        let Some(pick) = pick else {
            return Err(Error::InvalidInput(format!(
                "no Whisper model is installed and {} holds none (expected files named ggml-<name>.bin)",
                from.map(|f| f.display().to_string()).unwrap_or_default()
            )));
        };
        if pick.installed {
            if pick.name != r.recommended {
                r.reason = format!(
                    "'{}' is the best model available here ('{}' is not in the given folder)",
                    pick.name, r.recommended
                );
                r.recommended = pick.name;
            }
            return Ok(r);
        }
        note(&format!("installing {}", pick.name));
        match from {
            Some(f) => models::install_from(&pick.name, f, dir)?,
            None => models::ensure_model_with(&pick.name, dir, true, cancel)?,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(measured: &[(&str, f64)], installed: &[&str]) -> Inputs {
        Inputs {
            catalog: models::catalog(),
            installed: installed.iter().map(|s| s.to_string()).collect(),
            measured: measured.iter().map(|(n, s)| (n.to_string(), *s)).collect(),
            memory_available: Some(16 << 30),
            target_speed: 2.0,
            threads: 8,
            english: false,
            installed_only: false,
        }
    }

    fn model<'a>(r: &'a Recommendation, name: &str) -> &'a ModelSpeed {
        r.models.iter().find(|m| m.name == name).unwrap()
    }

    #[test]
    fn speed_factor_formula() {
        let s = speed_factor(10.0, 0.05);
        assert!((s - 30.0 / (ENCODES_PER_WINDOW * 10.0 + TOKENS_PER_WINDOW * 0.05)).abs() < 1e-12);
    }

    #[test]
    fn picks_most_accurate_meeting_target() {
        let r = recommend(&inputs(
            &[("tiny", 9.0), ("base", 4.1), ("small", 1.3)],
            &["tiny", "base", "small"],
        ));
        assert_eq!(r.recommended, "base");
        assert!(model(&r, "base").meets_target && !model(&r, "small").meets_target);
        assert!(r.reason.contains("4.1"), "{}", r.reason);
    }

    #[test]
    fn falls_back_to_tiny() {
        let r = recommend(&inputs(
            &[("tiny", 1.5), ("base", 0.9), ("small", 0.2)],
            &["tiny", "base", "small"],
        ));
        assert_eq!(r.recommended, "tiny");
        assert!(r.reason.contains("slower"), "{}", r.reason);
    }

    #[test]
    fn memory_excludes() {
        let mut i = inputs(
            &[("tiny", 30.0), ("base", 20.0), ("small", 9.0)],
            &["tiny", "base", "small"],
        );
        i.memory_available = Some((1 << 30) + (200 << 20)); // 1.2 GiB: nothing above ~200 MB fits
        let r = recommend(&i);
        assert!(!model(&r, "small").fits_memory);
        assert_ne!(r.recommended, "small");
    }

    #[test]
    fn unknown_memory_fits() {
        let mut i = inputs(&[("small", 9.0)], &["small"]);
        i.memory_available = None;
        let r = recommend(&i);
        assert!(model(&r, "small").fits_memory);
        assert_eq!(r.recommended, "small");
    }

    #[test]
    fn estimates_marked() {
        let i = inputs(&[("tiny", 12.0)], &["tiny"]);
        let r = recommend(&i);
        let cost = |n: &str| i.catalog.iter().find(|m| m.name == n).unwrap().relative_cost;
        for n in ["base", "small"] {
            let m = model(&r, n);
            assert!(!m.measured, "{n}");
            assert!(
                (m.speed.unwrap() - 12.0 * cost("tiny") / cost(n)).abs() < 1e-9,
                "{n}"
            );
        }
        assert!(model(&r, "tiny").measured);
        if r.recommended != "tiny" {
            assert!(r.reason.contains("estimated"), "{}", r.reason);
        }
    }

    #[test]
    fn nothing_measured_gives_smallest_without_speed() {
        let r = recommend(&inputs(&[], &[]));
        assert_eq!(r.recommended, "tiny");
        assert!(
            r.models
                .iter()
                .all(|m| m.speed.is_none() && !m.measured && !m.meets_target)
        );
        assert!(r.reason.contains("measured"), "{}", r.reason);
    }

    #[test]
    fn ranked_prefers_accurate_then_small() {
        let r = recommend(&inputs(&[("tiny", 9.0), ("base", 4.1), ("small", 1.3)], &[]));
        let order: Vec<&str> = r.ranked(false).iter().map(|m| m.name.as_str()).collect();
        assert_eq!(order, ["base", "tiny", "small"]);
        let order: Vec<&str> = r.ranked(true).iter().map(|m| m.name.as_str()).collect();
        assert_eq!(order, ["base.en", "tiny.en", "small.en"]);
        let r = recommend(&inputs(&[], &[]));
        assert_eq!(r.ranked(false)[0].name, "tiny");
    }

    #[test]
    fn english_picks_en() {
        let mut i = inputs(&[("tiny", 9.0), ("base", 4.1), ("small", 1.3)], &[]);
        i.english = true;
        assert_eq!(recommend(&i).recommended, "base.en");
    }

    #[test]
    fn installed_only_restricts_and_none_is_empty() {
        let mut i = inputs(&[("tiny", 9.0)], &["tiny"]);
        i.installed_only = true;
        assert_eq!(recommend(&i).recommended, "tiny");
        let mut i = inputs(&[], &[]);
        i.installed_only = true;
        let r = recommend(&i);
        assert_eq!(r.recommended, "");
        assert!(r.reason.contains("no Whisper model is installed"));
    }

    fn speed(x: f64) -> Speed {
        Speed {
            load_s: 0.1,
            encode_s: 1.0,
            decode_step_s: 0.01,
            speed: x,
        }
    }

    #[test]
    fn cache_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let m = models::find("tiny").unwrap();
        let mut c = Cache::load(tmp.path());
        assert_eq!(c.get(&m, 8), None);
        c.put(&m, 8, speed(7.0));
        c.put(&m, 8, speed(8.0));
        c.save(tmp.path()).unwrap();
        assert_eq!(Cache::load(tmp.path()).get(&m, 8), Some(speed(8.0)));
        let names: Vec<_> = std::fs::read_dir(tmp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, ["speed.json"]);
    }

    #[test]
    fn cache_ignores_other_version_or_threads() {
        let tmp = tempfile::tempdir().unwrap();
        let m = models::find("tiny").unwrap();
        let mut c = Cache::default();
        c.put(&m, 8, speed(7.0));
        assert_eq!(c.get(&m, 4), None, "other thread count");
        let mut other = m.clone();
        other.sha256 = "00".repeat(32);
        assert_eq!(c.get(&other, 8), None, "other model file");
        c.entries[0].version = "0.0.0-other".into();
        c.save(tmp.path()).unwrap();
        assert_eq!(Cache::load(tmp.path()).get(&m, 8), None, "other app version");
    }

    #[test]
    fn corrupt_cache_is_empty() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("speed.json"), b"{\"entries\": [{\"na").unwrap();
        let mut c = Cache::load(tmp.path());
        assert_eq!(c, Cache::default());
        c.put(&models::find("base").unwrap(), 2, speed(3.0));
        c.save(tmp.path()).unwrap();
        assert_eq!(Cache::load(tmp.path()), c);
    }
}
