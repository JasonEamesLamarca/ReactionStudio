# Plan 4b: fixes from the first hardware sessions (linux-laptop, winarm-laptop)

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use `- [ ]`.

**Goal:** Fix what the owner found on 2026-12-17 on both laptops, so a reaction video is right by
default and every value stays adjustable.

**Architecture:** Changes stay inside the existing crates and the desktop app. Level-adaptive
speech detection lives in `rs-audio` and is used by transcription and the mix. The preview reuses
the export's PiP geometry and masks from `rs_export::layout`, so the two cannot drift. A small
file logger lives in the app crate.

**Tech stack:** Rust 1.100.1, FFmpeg 9.1 (ffmpeg-next), whisper-rs, Tauri 2, Svelte 5, Vitest,
Playwright.

**Spec:** `docs/MASTER_PROMPT.md`; evidence for each item: ledger lines "Hardware feedback 2026-12-17".

## Global constraints

- Original media are never modified (spec §14); raw frames never cross the IPC (spec §3).
- Recording reliability beats transcription and preview quality (spec line 475).
- Ducking attenuation stays in the spec's range: "approximately 12–18 dB" (spec line 205).
- No new dependency without a licence check against `deny.toml`.
- Every fix has a test that fails first. Gates as in Plan 4 Task 6.

## Review focus

1. A recording that is pure room noise must not become "speech" after the level gain (no ducking,
   no hallucinated subtitles).
2. A normal-level microphone must behave as before (gain 0 dB).
3. Projects folder change must not move or lose existing projects; the index keeps old paths.
4. Two clicks on Start export must not produce two jobs writing the same file.
5. The preview's circle/rounded mask and border must match the export pixel for pixel in geometry.

---

### Task 1: Level-adaptive speech detection

**Files:** `crates/rs-audio/src/vad.rs` (new `LevelStats`, `input_gain_db`), `crates/rs-transcribe/src/run.rs`,
`crates/rs-export/src/audio.rs` (ducking sidechain); tests `crates/rs-audio/tests/dsp.rs`,
`crates/rs-transcribe/tests/transcribe.rs`.

**Interfaces — produces:**
- `pub struct LevelStats` — streaming: `new(sr)`, `push(&[f32])`, `gain_db(&self) -> f32`.
  Frames of 20 ms; frames below −100 dBFS (digital silence) are ignored. Speech level = 95th
  percentile frame RMS; floor = 25th percentile. Gain = clamp(−25 − speech, 0, 30) dB, then
  reduced so the gained floor stays ≥ 12 dB below the VAD threshold (−45 dBFS).
- `pub fn detect_voice_adaptive(samples, sr, &VadParams) -> (Vec<Range<usize>>, f32)` — applies the gain
  and returns it.

- [ ] Tests (RED): `quiet_speech_is_found` (speech_like at −50 dB RMS over −80 dB noise → ≥1 range
  covering 2–4 s); `room_noise_is_not_speech` (noise only at −60 dB → no range);
  `normal_level_unchanged` (speech_like at −20 dB → gain 0 dB, same ranges as `detect_voice`);
  `digital_silence_ignored` (30 % zeros + quiet speech → found). Transcribe test
  `transcribes_quiet_speech` (espeak speech scaled by −30 dB → text contains the words).
- [ ] Implement; transcription applies the gain to the PCM given to whisper too.
- [ ] GREEN, commit `audio: speech detection follows the microphone level`.

### Task 2: Mix defaults — original in the background

**Files:** `crates/rs-export/src/audio.rs` (`MixSettings::default`), `crates/rs-audio/src/duck.rs`.

- [ ] Test (RED) `default_mix_puts_original_behind_voice`: defaults are `original_gain_db = -6.0`,
  `attenuation_db = 18.0`; a mixed render of speech_like + tone shows the tone ≥ 20 dB lower during
  speech than in the original track.
- [ ] Implement; existing projects keep their saved values (serde default only for new projects).
- [ ] Commit `audio: original audio sits behind the commentary by default`.

### Task 3: Track order and tags (owner decision, ADR-0009)

**Files:** `crates/rs-export/src/lib.rs` (`track_list`), `crates/rs-export/src/mux.rs` (language),
tests in `crates/rs-export/tests/export.rs`, `crates/rs-cli/tests/cli.rs`, `scripts/hw-test-*.{sh,ps1}`
and their stub tests, `docs/adr/0009-audio-track-order.md`, docs naming "track 3".

- [ ] Tests (RED): track 1 "Commentary + Original" default, track 2 "Original Audio", track 3
  "Commentary"; only track 1 default; commentary and mix tagged with the transcript language when
  one exists, else `und`.
- [ ] Implement; ADR records the change to spec §10's order (owner, 2026-12-17).
- [ ] Commit `export: mixed track first and default; language tags`.

### Task 4: Transcribe after recording by default

**Files:** `apps/desktop/src-tauri/src/commands/settings.rs` (`auto_transcribe: bool`, default true;
`transcribe_model: String`, default "base"), `apps/desktop/src/lib/components/RecordPanel.svelte`,
`Settings.svelte`, i18n files.

- [ ] Tests (RED): Rust `settings_default_auto_transcribe`; Playwright `stop_starts_transcription`
  (mock: stop → `transcribe_start` called with the session id); with the setting off → not called;
  model missing and downloads not allowed → a banner explaining how to allow the download.
- [ ] Implement, commit `app: transcribe each recording when it stops (spec §11 default mode)`.

### Task 5: Projects folder and blocked folders

**Files:** `settings.rs` (`projects_dir: Option<PathBuf>`), `commands/project.rs` (`new_folder`),
`state.rs` (error mapping), `Settings.svelte`, `ErrorBanner.svelte`, i18n,
`docs/testing/hardware-test-windows.md`, `PLATFORM_SUPPORT.md`.

- [ ] Tests (RED): `project_create_uses_projects_dir_setting`; `access_denied_maps_to_folder_blocked`
  (an `io::Error` with raw OS error 5 on Windows / `PermissionDenied` elsewhere, while creating a
  project folder → kind `folder_blocked` with the folder path); Playwright: the banner for
  `folder_blocked` shows the Controlled folder access instructions on Windows and a "Choose
  projects folder" button.
- [ ] Implement, commit `app: projects folder setting; explain blocked folders (Controlled folder access)`.

### Task 6: One export per output

**Files:** `apps/desktop/src-tauri/src/jobs.rs` / `commands/export.rs`, `Export.svelte`.

- [ ] Tests (RED): Rust `second_export_to_same_output_is_refused` (kind `busy`); Playwright: Start
  is disabled while an export runs.
- [ ] Implement, commit `app: one export job per output file`.

### Task 7: Fullscreen exit

**Files:** `apps/desktop/src/lib/shortcuts.ts`, `controller.ts`, `App.svelte` (hint).

- [ ] Tests (RED): vitest `escape_leaves_fullscreen` (Escape maps to `exitFullscreen` only when
  fullscreen); Playwright: hint "Press Esc to leave full screen" shown on entering fullscreen.
- [ ] Implement, commit `app: Esc leaves full screen, with a hint`.

### Task 8: Quiet microphone warning

**Files:** `RecordPanel.svelte`, i18n.

- [ ] Tests (RED): vitest/Playwright: mic peak below −40 dB for 5 s while recording (or previewing)
  → warning with instructions (raise input level in the system sound settings, move closer);
  disappears when the level recovers.
- [ ] Implement, commit `app: warn when the microphone is very quiet`.

### Task 9: App log file

**Files:** `apps/desktop/src-tauri/src/applog.rs` (new), `lib.rs`, `state.rs` (log every `ApiError`),
`jobs.rs` (job failures), Settings "Open log folder".

**Interfaces — produces:** `applog::init(dir: &Path)`, `applog::write(level: &str, msg: &str)`;
file `<data_dir>/logs/reactionstudio.log`, rotated to `.1` above 5 MiB.

- [ ] Tests (RED): `log_appends_with_timestamp`, `log_rotates_at_limit`, `api_error_is_logged`.
- [ ] Implement, commit `app: write a log file`.

### Task 10: Preview draws the styled PiP

**Files:** `apps/desktop/src-tauri/src/stage/mod.rs`; test `apps/desktop/src-tauri/tests/commands.rs`.

**Interfaces — consumes:** `rs_export::layout::{pip_plan, pip_mask, border_alpha, shadow_alpha, Geometry}`.

- [ ] Tests (RED): `stage_circle_masks_corners` (circle PiP: the PiP rect's corner pixel is the
  source, its centre is the camera); `stage_draws_border` (border colour on the ring);
  `stage_draws_shadow` (pixels below-right of the PiP darker than the source).
- [ ] Implement with the export's masks (alpha blend in BGRA), commit `stage: preview the PiP shape, border and shadow`.

### Task 11: Verify and ship to the laptops

- [ ] Lab: all Plan 4 Task 6 gates on Linux and Windows; the winarm-laptop recording (lab copy, not
  committed) transcribes to ≥ 1 segment with the new code.
- [ ] Packages: `.deb` (linux-laptop), ARM64 setup + ZIP (winarm-laptop); copy, check hashes.
- [ ] Ledger, STATUS, then the Plan 4 PR (Plan 4 + 4b together).

Out of scope here (owner, 2026-12-17): the single-window menu interface, designed with the owner first.
