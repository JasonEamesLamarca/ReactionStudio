//! Deterministic reconstruction of the composite timeline from the journal.
//!
//! Output time is session time with session-paused intervals removed. Each output interval
//! either plays the source from `src_start` at `rate`, or freezes on the frame at `src_pos`
//! (original audio silent).
use crate::journal::{Entry, Event};
use rs_core::time::Ns;
use rs_core::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SegKind {
    Play { src_start: Ns, rate: f64 },
    Freeze { src_pos: Ns },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub out_start: Ns,
    pub out_end: Ns,
    /// Session-clock time at which this segment begins.
    pub session_start: Ns,
    pub kind: SegKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompositeTimeline {
    pub segments: Vec<Segment>,
    pub duration: Ns,
}

impl CompositeTimeline {
    /// Source position shown at output time `out` (None outside the timeline).
    pub fn source_position(&self, out: Ns) -> Option<Ns> {
        let s = self
            .segments
            .iter()
            .find(|s| s.out_start <= out && out < s.out_end)?;
        Some(match s.kind {
            SegKind::Play { src_start, rate } => src_start + scale(out - s.out_start, rate),
            SegKind::Freeze { src_pos } => src_pos,
        })
    }

    /// The part of the timeline in output time [`from`, `to`), rebased so it starts at 0: session
    /// and source positions are advanced by the cut (the source by the cut × rate). `to` is clamped
    /// to the duration; empty when `from` is at or past the end.
    pub fn slice(&self, from: Ns, to: Ns) -> CompositeTimeline {
        let to = to.min(self.duration);
        if from >= to {
            return CompositeTimeline {
                segments: Vec::new(),
                duration: Ns::ZERO,
            };
        }
        let segments = self
            .segments
            .iter()
            .filter(|s| s.out_end > from && s.out_start < to)
            .map(|s| {
                let cut = (from - s.out_start).max(Ns::ZERO);
                let kind = match s.kind {
                    SegKind::Play { src_start, rate } => SegKind::Play {
                        src_start: src_start + scale(cut, rate),
                        rate,
                    },
                    k => k,
                };
                Segment {
                    out_start: s.out_start.max(from) - from,
                    out_end: s.out_end.min(to) - from,
                    session_start: s.session_start + cut,
                    kind,
                }
            })
            .collect();
        CompositeTimeline {
            segments,
            duration: to - from,
        }
    }
}

fn scale(d: Ns, rate: f64) -> Ns {
    Ns((d.0 as f64 * rate).round() as i64)
}

/// Map a session-clock time to output time; `None` inside a session pause or outside the session.
pub fn session_to_output(tl: &CompositeTimeline, t: Ns) -> Option<Ns> {
    for s in &tl.segments {
        let len = s.out_end - s.out_start;
        if s.session_start <= t && t <= s.session_start + len {
            return Some(s.out_start + (t - s.session_start));
        }
    }
    None
}

/// Append a segment of `len` at output time `*out`, merging with an adjacent identical freeze.
fn push(session_start: Ns, len: Ns, kind: SegKind, segs: &mut Vec<Segment>, out: &mut Ns) {
    if len.0 <= 0 {
        return;
    }
    if let Some(last) = segs.last_mut()
        && matches!(kind, SegKind::Freeze { .. })
        && last.kind == kind
        && last.out_end == *out
        && last.session_start + (last.out_end - last.out_start) == session_start
    {
        last.out_end = *out + len;
        *out = *out + len;
        return;
    }
    segs.push(Segment {
        out_start: *out,
        out_end: *out + len,
        session_start,
        kind,
    });
    *out = *out + len;
}

struct State {
    playing: bool,
    anchor: Ns, // source position at `since`
    since: Ns,  // session time the current state began
    rate: f64,
    paused: bool,
}

/// Rebuild what the user watched, from the journal. `source_duration` clamps positions.
pub fn reconstruct(entries: &[Entry], source_duration: Ns) -> Result<CompositeTimeline> {
    let first = entries
        .first()
        .ok_or_else(|| Error::InvalidInput("empty journal".into()))?;
    if first.ev != Event::SessionStart {
        return Err(Error::InvalidInput("journal must begin with SessionStart".into()));
    }
    let last_pos = Ns((source_duration.0 - 1).max(0));
    let clamp = |p: Ns| Ns(p.0.clamp(0, last_pos.0));
    let mut st = State {
        playing: false,
        anchor: Ns::ZERO,
        since: first.t,
        rate: 1.0,
        paused: false,
    };
    let mut segs: Vec<Segment> = Vec::new();
    let mut out = Ns::ZERO;
    let mut prev_t = first.t;
    let mut stopped = false;

    // Close the interval [st.since, t) into segments.
    let close = |st: &State, t: Ns, segs: &mut Vec<Segment>, out: &mut Ns| {
        if st.paused || t <= st.since {
            return;
        }
        let len = t - st.since;
        if st.playing {
            // time until the source runs out at this rate
            let remaining = Ns(((source_duration.0 - st.anchor.0).max(0) as f64 / st.rate).round() as i64);
            if remaining < len {
                push(
                    st.since,
                    remaining,
                    SegKind::Play {
                        src_start: st.anchor,
                        rate: st.rate,
                    },
                    segs,
                    out,
                );
                push(
                    st.since + remaining,
                    len - remaining,
                    SegKind::Freeze { src_pos: last_pos },
                    segs,
                    out,
                );
            } else {
                push(
                    st.since,
                    len,
                    SegKind::Play {
                        src_start: st.anchor,
                        rate: st.rate,
                    },
                    segs,
                    out,
                );
            }
        } else {
            push(st.since, len, SegKind::Freeze { src_pos: st.anchor }, segs, out);
        }
    };
    let position = |st: &State, t: Ns| {
        if st.playing && !st.paused {
            clamp(st.anchor + scale(t - st.since, st.rate))
        } else {
            st.anchor
        }
    };

    for e in &entries[1..] {
        if e.t < prev_t {
            return Err(Error::InvalidInput("journal time went backwards".into()));
        }
        if stopped {
            return Err(Error::InvalidInput("events after Stop".into()));
        }
        prev_t = e.t;
        match e.ev {
            Event::SessionStart => return Err(Error::InvalidInput("duplicate SessionStart".into())),
            Event::Play { src } => {
                close(&st, e.t, &mut segs, &mut out);
                st.playing = true;
                st.anchor = clamp(src);
            }
            Event::Pause { src } => {
                close(&st, e.t, &mut segs, &mut out);
                st.playing = false;
                st.anchor = clamp(src);
            }
            Event::Seek { to, .. } => {
                close(&st, e.t, &mut segs, &mut out);
                st.anchor = clamp(to);
            }
            Event::Rate { rate } => {
                if !(rate.is_finite() && rate > 0.0) {
                    return Err(Error::InvalidInput(format!("invalid playback rate {rate}")));
                }
                let p = position(&st, e.t);
                close(&st, e.t, &mut segs, &mut out);
                st.anchor = p;
                st.rate = rate;
            }
            Event::SessionPause => {
                let p = position(&st, e.t);
                close(&st, e.t, &mut segs, &mut out);
                st.anchor = p;
                st.paused = true;
            }
            Event::SessionResume => {
                st.paused = false;
            }
            Event::Stop => {
                close(&st, e.t, &mut segs, &mut out);
                stopped = true;
            }
        }
        st.since = e.t;
    }
    if !stopped {
        close(&st, prev_t, &mut segs, &mut out);
    }
    Ok(CompositeTimeline {
        segments: segs,
        duration: out,
    })
}
