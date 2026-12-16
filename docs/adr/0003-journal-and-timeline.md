# ADR-0003: The session event journal is the source of truth for the composite timeline

- Status: Accepted (2026-12-15)

## Context
Spec §7 requires the composite to reconstruct what the user watched and when they commented, including
pauses, repeated scenes and speed changes, and forbids relying on matching recording durations.

## Decision
- Every user action is appended to `journal.jsonl` as `{t, ev}`, where `t` is the session's monotonic clock
  in nanoseconds and `ev` is one of SessionStart, Play{src}, Pause{src}, Seek{from,to}, Rate{rate},
  SessionPause, SessionResume, Stop. Each line is synced to disk before the call returns.
- Captures carry session-clock timestamps; `session.json` stores the session time of each capture's first
  sample (`camera_start`, `mic_start`), so file time + start = session time.
- `rs_session::timeline::reconstruct(journal, source_duration)` is a pure function producing Play/Freeze
  segments on an output timeline that excludes session-paused intervals. Exports read only this timeline,
  the source and the captures.
- Positions past the source end clamp to `duration − 1 ns` (the last frame). A journal without `Stop`
  (crash) ends at its last entry. A session pause also pauses playback, which resumes at the same position.

## Consequences
Re-rendering with a different layout or mix is deterministic and needs no re-recording. Tests drive the
same function with synthetic journals (crates/rs-session/tests/timeline.rs).
