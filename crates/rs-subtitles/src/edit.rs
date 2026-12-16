//! The cue editor: a project's subtitles for one session as an editable document
//! (`subtitles/<session>.cues.json`, session clock).
use crate::style::SubtitleStyle;
use crate::{Cue, CueRules, cues_from_transcript, wrap};
use rs_core::time::Ns;
use rs_core::{Error, Result};
use rs_transcribe::run::Transcript;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const CUE_DOC_VERSION: u32 = 1;

/// Subtitles of one session. Every successful edit sets `edited`; a failed edit leaves the
/// document unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CueDoc {
    pub version: u32,
    /// Two-letter code; tags the exported subtitle stream (overrides the transcript's).
    pub language: Option<String>,
    pub cues: Vec<Cue>,
    #[serde(default)]
    pub style: SubtitleStyle,
    #[serde(default)]
    pub edited: bool,
}

/// One edit, as sent by the app (`{"op": "SetText", "index": 0, "text": "…"}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum EditOp {
    SetText {
        index: usize,
        text: String,
    },
    SetTimes {
        index: usize,
        start: Ns,
        end: Ns,
    },
    Split {
        index: usize,
        at: Ns,
    },
    Merge {
        index: usize,
    },
    Delete {
        index: usize,
    },
    ReplaceAll {
        find: String,
        replace: String,
        case_sensitive: bool,
    },
    SetLanguage {
        language: Option<String>,
    },
    /// Regenerate the cues overlapping `[from, to)` from the transcript.
    Regenerate {
        from: Ns,
        to: Ns,
    },
    /// Regenerate every cue from the transcript (the edits are lost).
    RegenerateAll,
}

fn invalid(m: impl Into<String>) -> Error {
    Error::InvalidInput(m.into())
}

fn secs(t: Ns) -> String {
    format!("{:.3} s", t.as_secs_f64())
}

/// `None`, or a two-letter lower-case code.
pub fn check_language(l: &Option<String>) -> Result<()> {
    match l {
        Some(c) if !(c.len() == 2 && c.chars().all(|ch| ch.is_ascii_lowercase())) => {
            Err(invalid(format!("language '{c}' is not a two-letter code")))
        }
        _ => Ok(()),
    }
}

impl CueDoc {
    pub fn new(language: Option<String>, cues: Vec<Cue>) -> CueDoc {
        CueDoc {
            version: CUE_DOC_VERSION,
            language,
            cues,
            style: SubtitleStyle::default(),
            edited: false,
        }
    }

    /// Cues generated from `t`; the language is the transcript's when it is a two-letter code.
    pub fn from_transcript(t: &Transcript, r: &CueRules) -> CueDoc {
        let lang = Some(t.language.clone());
        let lang = if check_language(&lang).is_ok() { lang } else { None };
        CueDoc::new(lang, cues_from_transcript(t, r))
    }

    /// Run `f` on a copy and keep it only when `f` and `validate` succeed.
    fn edit<T>(&mut self, f: impl FnOnce(&mut CueDoc) -> Result<T>) -> Result<T> {
        let mut d = self.clone();
        let v = f(&mut d)?;
        d.validate()?;
        d.edited = true;
        *self = d;
        Ok(v)
    }

    fn check_index(&self, i: usize) -> Result<()> {
        if i < self.cues.len() {
            Ok(())
        } else {
            Err(invalid(format!("there is no cue {}", i + 1)))
        }
    }

    pub fn set_text(&mut self, i: usize, text: &str) -> Result<()> {
        self.check_index(i)?;
        let t = text.trim();
        if t.is_empty() {
            return Err(invalid("a cue cannot be empty; delete it instead"));
        }
        self.edit(|d| {
            d.cues[i].text = t.to_string();
            Ok(())
        })
    }

    /// New times for cue `i`: `start < end`, not before the previous cue's end and not after the
    /// next cue's start.
    pub fn set_times(&mut self, i: usize, start: Ns, end: Ns) -> Result<()> {
        self.check_index(i)?;
        self.edit(|d| {
            d.cues[i].start = start;
            d.cues[i].end = end;
            Ok(())
        })
    }

    /// Split cue `i` at `at` (strictly inside). The text splits at the word boundary nearest the
    /// character position proportional to `at`.
    pub fn split(&mut self, i: usize, at: Ns) -> Result<()> {
        self.check_index(i)?;
        let c = self.cues[i].clone();
        if !(at > c.start && at < c.end) {
            return Err(invalid(format!(
                "split point {} is not inside cue {} ({}–{})",
                secs(at),
                i + 1,
                secs(c.start),
                secs(c.end)
            )));
        }
        let words: Vec<&str> = c.text.split_whitespace().collect();
        if words.len() < 2 {
            return Err(invalid(format!("cue {} has a single word", i + 1)));
        }
        let total: usize = words.iter().map(|w| w.chars().count()).sum::<usize>() + words.len() - 1;
        let frac = (at - c.start).0 as f64 / (c.end - c.start).0 as f64;
        let want = frac * total as f64;
        // boundary k = after word k-1 (1..len); its position in characters
        let mut pos = 0usize;
        let mut best = (1usize, f64::MAX);
        for k in 1..words.len() {
            pos += words[k - 1].chars().count() + usize::from(k > 1);
            let d = (pos as f64 - want).abs();
            if d < best.1 {
                best = (k, d);
            }
        }
        let k = best.0;
        let first = words[..k].join(" ");
        let second = words[k..].join(" ");
        self.edit(|d| {
            d.cues[i] = Cue {
                start: c.start,
                end: at,
                text: first,
            };
            d.cues.insert(
                i + 1,
                Cue {
                    start: at,
                    end: c.end,
                    text: second,
                },
            );
            Ok(())
        })
    }

    /// Merge cue `i` with the next: the texts join with a space and are re-wrapped.
    pub fn merge(&mut self, i: usize) -> Result<()> {
        self.check_index(i)?;
        if i + 1 >= self.cues.len() {
            return Err(invalid(format!("cue {} has no next cue to merge with", i + 1)));
        }
        let r = CueRules::default();
        self.edit(|d| {
            let next = d.cues.remove(i + 1);
            let c = &mut d.cues[i];
            let joined = format!("{} {}", c.text, next.text);
            let words: Vec<&str> = joined.split_whitespace().collect();
            c.text = wrap(&words, r.max_chars_per_line.max(1)).join("\n");
            c.end = next.end;
            Ok(())
        })
    }

    pub fn delete(&mut self, i: usize) -> Result<()> {
        self.check_index(i)?;
        self.edit(|d| {
            d.cues.remove(i);
            Ok(())
        })
    }

    /// Indexes of the cues containing `needle`.
    pub fn find(&self, needle: &str, case_sensitive: bool) -> Vec<usize> {
        if needle.is_empty() {
            return Vec::new();
        }
        let n = if case_sensitive {
            needle.to_string()
        } else {
            needle.to_lowercase()
        };
        self.cues
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                if case_sensitive {
                    c.text.contains(&n)
                } else {
                    c.text.to_lowercase().contains(&n)
                }
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Replace every occurrence; returns how many were replaced. A cue the replacement would
    /// leave empty is not changed (and not counted).
    pub fn replace_all(&mut self, find: &str, repl: &str, case_sensitive: bool) -> usize {
        if find.is_empty() {
            return 0;
        }
        let mut count = 0;
        let mut next = self.clone();
        for c in &mut next.cues {
            let (t, n) = replace_in(&c.text, find, repl, case_sensitive);
            let t = t
                .split('\n')
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            if n > 0 && !t.is_empty() {
                c.text = t;
                count += n;
            }
        }
        if count > 0 {
            next.edited = true;
            *self = next;
        }
        count
    }

    pub fn set_language(&mut self, language: Option<String>) -> Result<()> {
        let language = language
            .map(|l| l.trim().to_lowercase())
            .filter(|l| !l.is_empty());
        check_language(&language)?;
        self.edit(|d| {
            d.language = language;
            Ok(())
        })
    }

    /// Replace the cues overlapping `[from, to)` with cues freshly generated from `t`, clipped
    /// to that range and to the neighbouring cues.
    pub fn regenerate(&mut self, t: &Transcript, r: &CueRules, from: Ns, to: Ns) -> Result<()> {
        if from >= to {
            return Err(invalid("the range to regenerate is empty"));
        }
        self.edit(|d| {
            let kept_before: Vec<Cue> = d.cues.iter().filter(|c| c.end <= from).cloned().collect();
            let kept_after: Vec<Cue> = d.cues.iter().filter(|c| c.start >= to).cloned().collect();
            let lo = kept_before.last().map_or(from, |c| c.end.max(from));
            let hi = kept_after.first().map_or(to, |c| c.start.min(to));
            let fresh: Vec<Cue> = cues_from_transcript(t, r)
                .into_iter()
                .filter(|c| c.start < hi && c.end > lo)
                .map(|mut c| {
                    c.start = c.start.max(lo);
                    c.end = c.end.min(hi);
                    c
                })
                .filter(|c| c.end > c.start)
                .collect();
            d.cues = kept_before.into_iter().chain(fresh).chain(kept_after).collect();
            Ok(())
        })
    }

    /// Every cue from `t` again; the style and language are kept, `edited` is cleared.
    pub fn regenerate_all(&mut self, t: &Transcript, r: &CueRules) {
        self.cues = cues_from_transcript(t, r);
        self.edited = false;
    }

    /// Cues in order, each with text and `start < end`, none overlapping the next.
    pub fn validate(&self) -> Result<()> {
        if self.version != CUE_DOC_VERSION {
            return Err(invalid(format!("unsupported cues version {}", self.version)));
        }
        check_language(&self.language)?;
        for (i, c) in self.cues.iter().enumerate() {
            if c.text.trim().is_empty() {
                return Err(invalid(format!("cue {} is empty", i + 1)));
            }
            if c.start < Ns::ZERO || c.start >= c.end {
                return Err(invalid(format!(
                    "cue {} starts at {} and ends at {}",
                    i + 1,
                    secs(c.start),
                    secs(c.end)
                )));
            }
            if let Some(n) = self.cues.get(i + 1)
                && n.start < c.end
            {
                return Err(invalid(format!(
                    "cue {} overlaps cue {} ({} > {})",
                    i + 1,
                    i + 2,
                    secs(c.end),
                    secs(n.start)
                )));
            }
        }
        Ok(())
    }

    /// Apply `op`; `t` is needed for the two regenerate operations.
    pub fn apply(&mut self, op: EditOp, t: Option<&Transcript>, r: &CueRules) -> Result<()> {
        let need_t = || t.ok_or_else(|| invalid("this session has no transcript to regenerate from"));
        match op {
            EditOp::SetText { index, text } => self.set_text(index, &text),
            EditOp::SetTimes { index, start, end } => self.set_times(index, start, end),
            EditOp::Split { index, at } => self.split(index, at),
            EditOp::Merge { index } => self.merge(index),
            EditOp::Delete { index } => self.delete(index),
            EditOp::ReplaceAll {
                find,
                replace,
                case_sensitive,
            } => {
                self.replace_all(&find, &replace, case_sensitive);
                Ok(())
            }
            EditOp::SetLanguage { language } => self.set_language(language),
            EditOp::Regenerate { from, to } => self.regenerate(need_t()?, r, from, to),
            EditOp::RegenerateAll => {
                self.regenerate_all(need_t()?, r);
                Ok(())
            }
        }
    }

    /// Write atomically as pretty JSON.
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(d)?;
        }
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| Error::Media(e.to_string()))?;
        rs_project::atomic::atomic_write(path, &bytes)
    }

    /// Read and validate a saved document.
    pub fn load(path: &Path) -> Result<CueDoc> {
        let d: CueDoc = serde_json::from_slice(&std::fs::read(path)?)
            .map_err(|e| invalid(format!("{}: {e}", path.display())))?;
        d.validate()?;
        Ok(d)
    }
}

/// The saved document at `path`, or one generated from `t` when there is none.
pub fn load_or_generate(path: &Path, t: &Transcript, r: &CueRules) -> Result<CueDoc> {
    if path.is_file() {
        CueDoc::load(path)
    } else {
        Ok(CueDoc::from_transcript(t, r))
    }
}

fn replace_in(text: &str, find: &str, repl: &str, case_sensitive: bool) -> (String, usize) {
    if case_sensitive {
        let n = text.matches(find).count();
        return (text.replace(find, repl), n);
    }
    // case-insensitive, char-boundary safe: compare lower-cased windows
    let lower_find: Vec<char> = find.chars().flat_map(char::to_lowercase).collect();
    let chars: Vec<char> = text.chars().collect();
    let (mut out, mut n, mut i) = (String::new(), 0, 0);
    while i < chars.len() {
        let mut j = i;
        let mut k = 0;
        while k < lower_find.len() && j < chars.len() {
            let lc: Vec<char> = chars[j].to_lowercase().collect();
            if lower_find[k..].starts_with(&lc) {
                k += lc.len();
                j += 1;
            } else {
                break;
            }
        }
        if k == lower_find.len() {
            out.push_str(repl);
            n += 1;
            i = j;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    (out, n)
}

/// ISO 639-2 code for the stream language tag (MP4/MKV), from a two-letter code; `und` when
/// unknown.
pub fn iso639_2(code: Option<&str>) -> &'static str {
    match code.unwrap_or("") {
        "en" => "eng",
        "es" => "spa",
        "ca" => "cat",
        "fr" => "fra",
        "de" => "deu",
        "it" => "ita",
        "pt" => "por",
        "nl" => "nld",
        "sv" => "swe",
        "da" => "dan",
        "no" | "nb" => "nor",
        "fi" => "fin",
        "pl" => "pol",
        "cs" => "ces",
        "ru" => "rus",
        "uk" => "ukr",
        "el" => "ell",
        "tr" => "tur",
        "ar" => "ara",
        "he" => "heb",
        "hi" => "hin",
        "ja" => "jpn",
        "ko" => "kor",
        "zh" => "zho",
        "eu" => "eus",
        "gl" => "glg",
        "ro" => "ron",
        "hu" => "hun",
        _ => "und",
    }
}
