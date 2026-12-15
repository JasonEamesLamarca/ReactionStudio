# ReactionStudio — project instructions for Claude Code

Spec: `docs/MASTER_PROMPT.md` (text of `ReactionStudioMasterPrompt.docx`, the source of truth).
Plan and status: `docs/plan/EXECUTION_PLAN.md`, `docs/plan/STATUS.md`. Decisions: `docs/adr/`.

## Environment facts (verified 2026-12-15)
- This workstation is the **VS04 Proxmox host** (Debian 13). It has no Rust, C compiler, FFmpeg or
  pkg-config, and no camera. **Do not install toolchains on the host.** Build and test in VS04 lab
  environments through the `gproxmox` MCP (see the `vs04-lab` skill). Lab project id: `reactionstudio`.
- The project folder is on a CIFS share (`//192.168.147.16/rpi`). Keep cargo `target/` and
  `node_modules/` inside lab environments, not on the share.
- No macOS machine: macOS and iOS are built only on GitHub Actions macOS runners. Not tested on hardware
  unless the owner provides a device.
- No physical camera is reachable from the lab. Camera and hardware-encoder behaviour is only
  "simulated-tested" until run on real hardware (spec §20: simulated tests are not proof).
- GitHub: private repo https://github.com/JasonEamesLamarca/ReactionStudio created 2026-12-15 (no pushes yet). Owner makes it public at the end.
- Licence: GPL-3.0-or-later with a GPL FFmpeg + x264 build (ADR-0001). No --enable-nonfree, no GPL-2.0-only deps.
- Hardware test machines: SSH key ~/.ssh/id_ed25519_rstest; legion5@legion5 (Linux x86-64, NVIDIA+AMD, verified working), jason@jasonyoga (Windows ARM64, non-admin, verified working). See docs/plan/REMOTE_TEST_ACCESS.md.

## Rules
- **All development, builds and CI run in VS04 lab environments.** The laptops (legion5, jasonyoga) are used only
  for hardware tests of a functional build, kept short, with no builds or toolchain use on them (owner, 2026-12-15).
- Never commit media recordings, model files, secrets, or the `.docx` source files (they are in `.gitignore`).
- Git: commit and push freely to the private repo (owner, 2026-12-15). Making the repo public needs the owner (they do it at the very end).
- Report every claim as verified / inferred / not checked; never mark PASS without output.
- Raw video frames never go through the Tauri JS IPC (spec §3).
- Original media files are never modified (spec §14).
