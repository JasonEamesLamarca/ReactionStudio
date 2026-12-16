# ADR-0004: Capture into Matroska (H.264 camera, FLAC microphone) until export

- Status: Accepted (2026-12-15)

## Context
Spec §19: recording integrity first; use recoverable containers before finalising MP4. An MP4 whose
`moov` atom was never written (crash) is unreadable.

## Decision
- Camera: H.264 (libx264, veryfast, CRF 20) in Matroska, encoder time base 1 ms, `cluster_time_limit` 1 s.
- Microphone: FLAC (lossless, 16-bit) in Matroska, same cluster limit. This is also the preserved
  "clean microphone recording" of spec §9.
- MP4 is produced only by export.

## Consequences
A crash loses at most about one second; `recoverable_after_kill` reads a camera file cut at 70 %.
Session-pause gaps stay as timestamp gaps (FLAC frames around a gap are completed with silence).
