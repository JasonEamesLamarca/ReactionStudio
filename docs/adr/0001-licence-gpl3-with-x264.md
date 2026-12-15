# ADR-0001: Licence the project GPL-3.0-or-later and use a GPL FFmpeg build with x264

- Status: Accepted (owner decision, 2026-12-15)
- Supersedes: the Apache-2.0 preference in the master prompt §21

## Context
H.264 + AAC-LC is the default output (spec §13). An LGPL-only FFmpeg build cannot include libx264 (GPL-2.0+).
Options considered: OpenH264 + hardware encoders (keeps Apache-2.0), GPL build with x264, hardware/OS encoders only.

## Decision
Use an FFmpeg build configured with `--enable-gpl` and libx264 (libx265 optional). Licence all original
ReactionStudio code under **GPL-3.0-or-later**. Never enable `--enable-nonfree` (so no fdk-aac; use
FFmpeg's native AAC encoder) and never distribute non-free binaries.

## Consequences
- Every dependency must be GPL-3.0-compatible. Apache-2.0, MIT, BSD, ISC, MPL-2.0, LGPL are fine;
  GPL-2.0-only code (no "or later") is **not** compatible and must be avoided. To be checked by `cargo deny`.
- **iOS:** GPL-3.0 code is widely considered incompatible with App Store / TestFlight distribution terms
  (VLC was pulled from the App Store in 2011 for this reason). iOS will be limited to building from source
  and installing on the developer's own device, unless the owner later chooses a different licence path.
- Google Play allows GPL apps; APK/AAB distribution is unaffected beyond source-availability obligations.
- Releases must ship complete corresponding source (including the FFmpeg/x264 build scripts and configure flags).
- The GPL does not grant H.264/H.265 patent licences. Patent pool obligations (Via LA) for distributing
  encoders remain and are documented in THIRD_PARTY_NOTICES, not resolved by this licence choice.
