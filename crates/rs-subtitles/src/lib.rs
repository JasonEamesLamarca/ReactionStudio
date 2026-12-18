//! Subtitles: cue building from a transcript, the cue editor, styles, mapping to the output
//! timeline, SRT, WebVTT and ASS.
pub mod edit;
pub mod format;
pub mod style;

pub use edit::{CueDoc, EditOp, load_or_generate};
pub use format::{to_ass, to_srt, to_vtt};
use rs_core::time::Ns;
use rs_session::timeline::CompositeTimeline;
use rs_transcribe::run::Transcript;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cue {
    pub start: Ns,
    pub end: Ns,
    /// Lines separated by `\n`.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CueRules {
    pub max_chars_per_line: usize,
    pub max_lines: usize,
    pub min_dur: Ns,
    pub max_dur: Ns,
}

impl Default for CueRules {
    fn default() -> Self {
        CueRules {
            max_chars_per_line: 42,
            max_lines: 2,
            min_dur: Ns::from_millis(1000),
            max_dur: Ns::from_millis(7000),
        }
    }
}

/// Greedy word wrap; a word longer than `max` gets a line of its own.
pub(crate) fn wrap(words: &[&str], max: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for w in words {
        match lines.last_mut() {
            Some(l) if l.chars().count() + 1 + w.chars().count() <= max => {
                l.push(' ');
                l.push_str(w);
            }
            _ => lines.push((*w).to_string()),
        }
    }
    lines
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

/// Cues on the session clock. Each segment is wrapped to `max_chars_per_line`, grouped into
/// cues of `max_lines`, timed in proportion to their characters, split further when longer than
/// `max_dur`, and extended to `min_dur` where the next cue leaves room.
pub fn cues_from_transcript(t: &Transcript, r: &CueRules) -> Vec<Cue> {
    let max_chars = r.max_chars_per_line.max(1);
    let max_lines = r.max_lines.max(1);
    let mut cues: Vec<Cue> = Vec::new();
    for seg in &t.segments {
        let words: Vec<&str> = seg.text.split_whitespace().collect();
        if words.is_empty() || seg.end <= seg.start {
            continue;
        }
        let dur = (seg.end - seg.start).0 as f64;
        // number of cues needed for duration; text chunks are re-balanced to fill them
        let by_time = ((seg.end - seg.start).0 as f64 / r.max_dur.0.max(1) as f64).ceil() as usize;
        let lines = wrap(&words, max_chars);
        let by_text = lines.len().div_ceil(max_lines);
        let n = by_time.max(by_text).max(1).min(words.len());
        // split words into n groups, each fitting max_lines when wrapped, balanced by characters
        let groups = split_words(&words, n, max_chars, max_lines);
        let total: usize = groups.iter().map(|g| chars(&g.join(" "))).sum::<usize>().max(1);
        let mut acc = 0usize;
        let mut start = seg.start;
        for (i, g) in groups.iter().enumerate() {
            acc += chars(&g.join(" "));
            let end = if i + 1 == groups.len() {
                seg.end
            } else {
                seg.start + Ns((dur * acc as f64 / total as f64).round() as i64)
            };
            cues.push(Cue {
                start,
                end,
                text: wrap(g, max_chars).join("\n"),
            });
            start = end;
        }
    }
    // enforce max_dur on any cue proportional timing left long (single long word groups)
    for c in &mut cues {
        if c.end - c.start > r.max_dur {
            c.end = c.start + r.max_dur;
        }
    }
    // min_dur, without overlapping the next cue
    for i in 0..cues.len() {
        if cues[i].end - cues[i].start < r.min_dur {
            let limit = cues.get(i + 1).map(|n| n.start).unwrap_or(Ns(i64::MAX));
            let want = cues[i].start + r.min_dur;
            cues[i].end = if want < limit {
                want
            } else {
                limit.max(cues[i].end)
            };
        }
    }
    cues
}

/// Split `words` into at least `n` consecutive groups, each wrapping to at most `max_lines` lines.
fn split_words<'a>(words: &[&'a str], n: usize, max_chars: usize, max_lines: usize) -> Vec<Vec<&'a str>> {
    let total = chars(&words.join(" "));
    let target = total.div_ceil(n);
    let mut groups: Vec<Vec<&str>> = Vec::new();
    let mut cur: Vec<&str> = Vec::new();
    for w in words {
        let mut trial = cur.clone();
        trial.push(w);
        let fits = wrap(&trial, max_chars).len() <= max_lines;
        let share_done = chars(&cur.join(" ")) >= target && groups.len() + 1 < n;
        if !cur.is_empty() && (!fits || share_done) {
            groups.push(std::mem::take(&mut cur));
        }
        cur.push(w);
    }
    if !cur.is_empty() {
        groups.push(cur);
    }
    groups
}

/// Map session-time cues to output time. Parts inside session pauses are cut: a cue crossing a
/// pause keeps the covered part(s) (from the first covered output instant to the last); a cue
/// entirely inside a pause, or covering less than 1 ms of output, is dropped.
pub fn map_to_output(cues: &[Cue], tl: &CompositeTimeline) -> Vec<Cue> {
    let mut out = Vec::new();
    for c in cues {
        let mut span: Option<(Ns, Ns)> = None;
        for s in &tl.segments {
            let len = s.out_end - s.out_start;
            let (a, b) = (s.session_start, s.session_start + len);
            let (lo, hi) = (c.start.max(a), c.end.min(b));
            if lo >= hi {
                continue;
            }
            let (os, oe) = (s.out_start + (lo - a), s.out_start + (hi - a));
            span = Some(match span {
                None => (os, oe),
                Some((x, y)) => (x.min(os), y.max(oe)),
            });
        }
        // SRT/VTT stamps are whole milliseconds: a sliver under 1 ms (a cue that only touches the
        // timeline at a session pause) would become an invalid zero-length cue
        if let Some((start, end)) = span.filter(|(a, b)| *b - *a >= Ns::from_millis(1)) {
            out.push(Cue {
                start,
                end,
                text: c.text.clone(),
            });
        }
    }
    out
}
