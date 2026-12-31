# ADR-0009: The mixed audio track comes first; default mix levels

- Status: Accepted (2026-12-17, Plan 4b; owner decision after the first hardware sessions)

## Context
Spec §10 lists the three audio tracks as 1 Original, 2 Commentary, 3 Commentary + Original, with
track 3 marked default ("Mark audio track 3 as the default playback track"). On linux-laptop and
winarm-laptop the owner found exports hard to use: many players start with the first audio track and
ignore the default flag, so the viewer heard the original without the commentary. The owner also
asked for the original to sit clearly behind the voice by default ("a reaction video easy by
default, with full control of every parameter").

## Decision
- Track order in combined exports: **1 "Commentary + Original" (default), 2 "Original Audio",
  3 "Commentary"**. Exactly one default track, as before; the titles are unchanged.
- The commentary and the mix carry the commentary's language (ISO 639-2, from the transcript or
  edited subtitles) when it is known; the original stays `und` (its language is not detected).
- Default mix for new projects: the original 6 dB down (`original_gain_db = -6`) and 18 dB of
  ducking while the commentary speaks (`attenuation_db = 18`, the top of the spec's 12–18 dB).
  Saved projects keep their values; every value stays adjustable.
- The separate audio files (`original.m4a`, `commentary.m4a`, `commentary_original.m4a`) are
  unchanged.

## Consequences
- This deviates from spec §10's numbering on the owner's instruction; the spec's other audio
  requirements (three tracks, titles, one default, the mixed track selected by default) still hold.
- `hw-test-linux.sh` and `hw-test-windows.ps1` now expect `[True, False, False]` default flags.
- Exports made before this change keep the old order.
