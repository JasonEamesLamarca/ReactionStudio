# ReactionStudio — project instructions for Claude Code

Spec: `docs/MASTER_PROMPT.md` (the source of truth).
Plan and status: `docs/plan/EXECUTION_PLAN.md`, `docs/plan/STATUS.md`. Decisions: `docs/adr/`.
Machine names, addresses and access paths of the maintainer's own lab and test machines are kept
out of the repository (`CLAUDE.local.md`, not tracked).

## Environment
- Builds and tests run in lab environments (a Debian 13 container and a Windows 11 VM), not on the
  workstation the source is edited on. Keep cargo `target/` and `node_modules/` out of shared folders.
- No macOS machine: macOS and iOS can only be built on GitHub Actions macOS runners, and are not
  tested on hardware.
- No physical camera is reachable from the lab. Camera and hardware-encoder behaviour is only
  "simulated-tested" until run on real hardware (spec §20: simulated tests are not proof).
- Licence: GPL-3.0-or-later with a GPL FFmpeg + x264 build (ADR-0001). No --enable-nonfree, no
  GPL-2.0-only dependencies.
- Hardware test machines: `linux-laptop` (Linux x86-64, NVIDIA + AMD graphics), `winarm-laptop`
  (Windows ARM64, non-admin), `test-pc` (Linux x86-64, 2012 Intel processor without AVX2, AMD
  graphics card).

## Rules
- All development, builds and CI run in lab environments. The test machines are used only for
  short hardware tests of a functional build, with no builds or toolchains on them.
- Never commit media recordings, model files, secrets, or the `.docx` source files (they are in
  `.gitignore`).
- Report every claim as verified / inferred / not checked; never mark PASS without output.
- Raw video frames never go through the Tauri JS IPC (spec §3).
- Original media files are never modified (spec §14).
