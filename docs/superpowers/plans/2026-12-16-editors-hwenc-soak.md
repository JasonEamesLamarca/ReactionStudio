# ReactionStudio Plan 4 — editors, hardware encoders, project archive, 2-hour soak Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add six things to the desktop app (Linux, Windows x64/ARM64), proven in the lab and ready for the legion5 and jasonyoga hardware tests:
- styled and side-by-side picture-in-picture on export;
- a subtitle editor with styling and ASS output;
- duplicate, archive and restore for projects;
- probed hardware H.264 encoders with a software fallback;
- a measured 2-hour recording soak test on both platforms.

**Architecture:**
- **Hardware encoding:** the FFmpeg builds gain NVENC and VA-API (Linux) and NVENC, AMF and Media Foundation (Windows). `rs-media::hwenc` probes each encoder by encoding real frames at runtime (spec §15: "do not assume"). Export encodes through one `VideoEnc` that wraps software, NVENC/AMF/MF (software frames) and VA-API (hardware frame upload), and falls back to libx264.
- **PiP styling:** done in the existing export filter graph. Rust-generated alpha masks feed `alphamerge` for the shapes, plus borders and a shadow.
- **Subtitle edits:** live in a per-session `CueDoc` file that export prefers over cues regenerated from the transcript.
- **Project archive:** a zip of the project folder, with the source media optional.
- **Soak test:** a script around `reactionstudio session record --live` that samples memory and checks frames, drift and sync with `rs-sync-check`.

**Tech Stack:** Plan 3 stack. New pieces:
- nv-codec-headers (MIT) and AMF headers (MIT), headers only, loaded at runtime by FFmpeg;
- libva (MIT), Linux only;
- the `zip` crate (MIT), deflate only.

Exact versions are pinned in Task 0 and recorded in the ledger.

**Spec:** `docs/MASTER_PROMPT.md` §8 (PiP), §12 (subtitles), §14 (projects), §15 (hardware acceleration), §19 (2-hour sessions, bounded memory), §20 (simulated ≠ proven). Also `docs/plan/EXECUTION_PLAN.md` P2, ADR-0001/0004/0006/0007, and `docs/plan/plan2-decisions.md` (side-by-side deferral).

**Out of scope (Plan 4b, before the platform plan):**
- acoustic echo cancellation, noise suppression, high-pass/EQ/compressor/AGC and the interactive mixer (§9);
- burned-in subtitles (they need libass in both FFmpeg builds);
- H.265/AV1;
- live transcription;
- hardware encoding for the recording itself, which stays libx264, so recording integrity keeps a single tested path.

## Where and how work runs

- **Branch:** `plan4-editors-hwenc-soak`. Write on the host share, commit and push; the lab pulls.
- **Linux lab LXC** `env-01M9XW9BVNZ0JR1VJFC8NXNRSN` (`/work/ReactionStudio`, logs `/work/logs`):
  - run `. /etc/profile.d/rs-ffmpeg.sh` first;
  - the disk is 92 % full: run `cargo clean -p` for stale crates, or delete `/work/win-ffmpeg/*/build`, before the FFmpeg rebuild.
- **Windows lab VM** `env-01M9ZEWFT8MJ67JQPSWQNJXZSY` (`C:\work\ReactionStudio`, `CARGO_TARGET_DIR=C:\work\target`):
  - run `. .\scripts\windows\env.ps1 -Arch x86_64` first;
  - in job scripts, never set `$ErrorActionPreference='Stop'` around native tools;
  - GUI checks need the desktop helper enabled again (`gpx-desktop.ps1 -Action Enable`), and it is disabled at the end.
- **The lab has no GPU:** hardware encoders are compiled, probed and shown "not usable" there. They are proven only on legion5 (NVENC on the RTX 5060, VA-API on the AMD iGPU) and on jasonyoga (Media Foundation), in the hardware-test step after this plan, with the owner's go-ahead.
- **Getting files out of the lab:** `transfer_file store=true`, then `artifact-get` on control01 through the MCP wrapper (memory: lab-to-laptop-file-path).

## Global Constraints

- All Plan 1–3 constraints hold:
  - GPL-3.0-or-later; never `--enable-nonfree`; `CONFIG_NONFREE 0` is checked after every FFmpeg configure;
  - originals are never modified (§14); atomic writes; never upscale;
  - 3 audio tracks, track 3 default; A/V sync < 40 ms;
  - no raw frames over IPC (§3);
  - UI strings only in the en/es/ca/fr locale files;
  - Windows network paths are refused.
- `project.json` stays version 1. Every new field has `#[serde(default)]`, so a project written by Plan 3 opens unchanged. `docs/project-format.md` documents each new field.
- Hardware encoders are used only when `hwenc::probe()` encoded real frames with them on this machine. Any hardware failure ends in a valid file encoded by libx264, plus a warning naming the encoder and the error (§15 "reliable CPU fallback").
- Hardware encoders get a bit rate, not a CRF. Target `w*h*fps*0.1` bit/s (1080p30 ≈ 6.2 Mb/s), `maxrate` 1.5× the target, GOP of 2 s. libx264 keeps `crf`/`preset`.
- Media Foundation is used with hardware MFTs only (FFmpeg's `h264_mf` hardware-only option; Task 0 confirms its name with `ffmpeg -h encoder=h264_mf`).
- PiP defaults stay as they are: corner BottomRight, width 0.25, margin 24, opacity 1.0, rectangle, no border, no shadow, zoom 1.0. Default exports are therefore unchanged.
- Subtitle defaults: Arial, size 16 at PlayResY 288, white text, black outline of 1, no background box, bottom centre, vertical margin 10. These are the values of today's `ASS_HEADER`, so the soft-subtitle output does not change.
- A project archive never contains secrets or app settings; it holds only the project folder and, optionally, the source media.

## Review Focus

- **A project saved by Plan 3** (no new fields) must open, render and export exactly as before. Test: `plan3_project_json_still_loads` in Task 2.
- **A malicious or broken archive** (an entry with `..`, an absolute path, a truncated zip, a bad sha256 for the included source) must be refused, with nothing written outside the target and no half-restored project registered. Tests: `restore_refuses_zip_slip`, `restore_refuses_truncated_zip` and `restore_detects_source_mismatch` in Task 4.
- **A hardware encoder that probes as usable but fails mid-export** (driver reset, GPU busy) must still yield a valid libx264 file and a warning. Test: `hw_failure_mid_export_falls_back` in Task 1, using the `fault-inject` feature.
- **Re-running transcription after manual subtitle edits** must not silently discard the edits. Test: `retranscribe_keeps_edited_cues` in Task 3.
- **Extreme PiP geometry** (width 1.0, a 20 px border, a shadow, margin 0, a corner, zoom 4 with pan at the edge) must stay inside the frame and must not fail the filter graph. Test: `extreme_pip_geometry_renders` in Task 2.

---

### Task 0: FFmpeg builds with hardware encoders, ADR-0008

**Files:**
- Modify: `scripts/build-ffmpeg.sh`, `scripts/build-ffmpeg-windows.sh`, `scripts/ffmpeg-sources.sha256`, `scripts/lab/setup-linux.sh` (`libva-dev`), `scripts/package-linux.sh` (deb `Depends`), `scripts/package-windows.ps1` (allowed system DLLs, if needed)
- Create: `docs/adr/0008-hardware-encoders.md`
- Test: `crates/rs-cli/tests/cli.rs` (`diagnostics_lists_hw_encoders_compiled`)

**Interfaces:**
- Produces: FFmpeg libraries where `encoder::find_by_name` returns Some for `h264_nvenc` and `h264_vaapi` (Linux), and for `h264_nvenc`, `h264_amf` and `h264_mf` (Windows x64 and ARM64; skip any that FFmpeg's configure refuses for aarch64, with a ruling).

- [ ] **Step 1: Write the failing test.** `diagnostics_lists_hw_encoders_compiled`: `reactionstudio diagnostics --json` has `encoders.h264_nvenc == true` everywhere, `encoders.h264_vaapi == true` on Linux, and `encoders.h264_amf` and `encoders.h264_mf == true` on Windows. Add those keys to `diag.rs`'s `enc(...)` list.
- [ ] **Step 2: Run** `cargo test -p rs-cli --test cli diagnostics_lists_hw_encoders_compiled`. Expected: FAIL (false).
- [ ] **Step 3: Pin the sources.** Pin the nv-codec-headers tag that FFmpeg 9.1's configure accepts, and the AMF headers release, with sha256 lines in `ffmpeg-sources.sha256`. Install the headers into the FFmpeg prefix. Add the configure flags: Linux `--enable-nvenc --enable-vaapi`; Windows `--enable-nvenc --enable-amf --enable-mediafoundation`. Keep the `CONFIG_NONFREE 0` check, and add a check that `config.h` has `CONFIG_H264_NVENC_ENCODER 1` (plus the platform's others).
- [ ] **Step 4: Rebuild** FFmpeg on Linux (`/opt/rs-ffmpeg`) and cross-build it for Windows (both architectures). Then run:
  - `ldd libavutil.so*` and `ldd libavcodec.so*` (Linux);
  - `package-windows.ps1 -CheckOnly` (Windows).

  Expected:
  - Linux gains only libva and libva-drm (added to the deb `Depends`);
  - the Windows imports are system DLLs only.

  If `mfplat.dll` is imported directly, not loaded at runtime, rule on it in the ledger: N editions of Windows then fail to start.
- [ ] **Step 5: Confirm the Media Foundation option name.** Run `ffmpeg -h encoder=h264_mf` from the new build in the VM and record the option that limits encoding to hardware MFTs. Write ADR-0008:
  - the flags and licences (all MIT headers, runtime-loaded drivers, no nonfree);
  - the probe rule;
  - the bit-rate rule;
  - the fallback;
  - what the lab can and cannot prove.
- [ ] **Step 6: Run the test** on Linux and in the VM. Expected: PASS. Then run the full Linux and Windows workspaces: green.
- [ ] **Step 7: Commit:** `build: FFmpeg with NVENC/VA-API (Linux) and NVENC/AMF/MF (Windows); ADR-0008`.

### Task 1: Probe and use hardware encoders, falling back to software

**Files:**
- Create: `crates/rs-media/src/hwenc.rs`, `crates/rs-media/src/hwenc/vaapi.rs` (unsafe FFI, Linux only)
- Modify: `crates/rs-media/Cargo.toml` (feature `fault-inject`), `crates/rs-export/src/lib.rs`, `crates/rs-cli/src/cmd/diag.rs`, `crates/rs-cli/src/main.rs` (`render --encoder`), `apps/desktop/src-tauri/src/commands/export.rs` (`encoders_list`), `apps/desktop/src/lib/views/Export.svelte`, `apps/desktop/src/lib/api.ts`, locales
- Test: `crates/rs-media/tests/hwenc.rs`, `crates/rs-export/tests/export.rs`, `crates/rs-cli/tests/cli.rs`, `apps/desktop/tests/` (Playwright)

**Interfaces:**
- Produces, in `rs_media::hwenc`:
  - `pub enum EncoderKind { Software, Nvenc, Vaapi, Amf, MediaFoundation }` (Serialize).
  - `pub struct EncoderInfo { pub name: &'static str, pub kind: EncoderKind, pub usable: bool, pub detail: String }` (Serialize).
  - `pub fn probe() -> &'static [EncoderInfo]`:
    - the platform's candidate order is Linux `h264_nvenc, h264_vaapi, libx264` and Windows `h264_nvenc, h264_amf, h264_mf, libx264`;
    - each candidate encodes 10 frames of 320×240 at 30 fps and must return at least 1 packet;
    - the result is cached in a `OnceLock`;
    - `detail` holds the FFmpeg error text when the encoder is not usable.
  - `pub struct VideoEnc` with:
    - `pub fn open(octx: &mut format::context::Output, name: &str, w: u32, h: u32, tb: Rational, fr: Rational, q: &Quality) -> Result<(VideoEnc, OutStream)>`;
    - `pub fn encode(&mut self, octx: &mut format::context::Output, os: &OutStream, f: Option<&frame::Video>) -> Result<()>` (input is YUV420P; VA-API converts it to NV12 and uploads it internally).
  - `pub struct Quality { pub crf: u8, pub preset: String }`.
- Produces, in `rs_export`:
  - `pub enum EncoderChoice { Auto, Software, Named(String) }` (`#[serde(default)]` = `Auto`);
  - `ExportSettings.encoder: EncoderChoice`;
  - `ExportReport.encoder: String` (the encoder that wrote the file).

- [ ] **Step 1: Write the failing tests.**
  - `probe_lists_platform_candidates_and_software_is_usable`: the names equal the platform list in order; `libx264` is usable. In the lab, every hardware entry has `usable == false` and a non-empty `detail`.
  - `auto_without_hardware_uses_libx264`: `export_reaction` with `EncoderChoice::Auto` gives `report.encoder == "libx264"`, and the file probes as h264.
  - `named_unusable_encoder_falls_back_with_warning`: `Named("h264_nvenc")` in the lab gives `report.encoder == "libx264"`, and `warnings` contains `"h264_nvenc"`.
  - `hw_failure_mid_export_falls_back`, with `--features rs-media/fault-inject`: `VideoEnc` fails after 30 frames for an encoder named `libx264-faulty` (registered only under that feature as an alias of libx264). Expected: a valid output with the full duration, `report.encoder == "libx264"`, and one warning.
  - CLI `render_encoder_flag`: `render --encoder software` sets `ExportSettings.encoder` and `report.json.encoder == "libx264"`.
  - Playwright: the Export page lists "Automatic", "Software (x264)" and the usable hardware encoders, and saving the choice persists it in the project.
- [ ] **Step 2: Run** `cargo test -p rs-media --test hwenc`, `cargo test -p rs-export --test export` and `cargo test -p rs-cli --test cli render_encoder_flag`. Expected: FAIL (compile errors on the missing items).
- [ ] **Step 3: Implement `hwenc.rs` and `vaapi.rs`.** VA-API uses `av_hwdevice_ctx_create` on `/dev/dri/renderD128`, an NV12 `hw_frames_ctx` pool and `av_hwframe_transfer_data`. A missing render node gives `usable=false` with the reason. Hardware options follow the Global Constraints bit-rate rule.
- [ ] **Step 4: Use `VideoEnc` in export.**
  - `Auto` means the first usable hardware encoder, else libx264.
  - On an open or encode error from a hardware encoder, drop the staging output and rerun the same export once with libx264 (Staging already cleans up), adding the warning.
  - Diagnostics gain `hw_encoders: [EncoderInfo]`.
  - Add the `encoders_list` Tauri command and the Export page select.
- [ ] **Step 5: Run** the Step 2 tests, the full workspace, clippy (both feature sets) and Playwright on Linux; run the workspace in the VM. Expected: all PASS.
- [ ] **Step 6: Commit:** `feat: probed hardware H.264 encoders with libx264 fallback`.

### Task 2: Styled and side-by-side picture-in-picture

**Files:**
- Modify: `crates/rs-export/src/layout.rs`, `crates/rs-export/src/lib.rs` (move filter-spec building into `layout.rs`), `crates/rs-cli/src/main.rs` (`--layout side-by-side|split`), `apps/desktop/src/lib/components/PipEditor.svelte`, `apps/desktop/src-tauri/src/commands/settings.rs` (presets), `apps/desktop/src/lib/api.ts`, locales, `docs/project-format.md`
- Test: `crates/rs-export/tests/layout.rs` (new), `crates/rs-export/tests/export.rs`, `crates/rs-project/tests/project.rs`, Playwright

**Interfaces:**
- Produces, in `rs_export::layout`:
  - `pub enum PipShape { Rect, Rounded { radius_frac: f32 }, Circle }` (the radius is a fraction of the shorter side, clamped to 0..=0.5).
  - `pub struct Border { pub width_px: u32, pub rgb: [u8; 3] }`.
  - `pub struct Crop { pub zoom: f32, pub cx: f32, pub cy: f32 }` (zoom 1..=4, centre fractions 0..=1; default 1, 0.5, 0.5).
  - `Layout::Pip` gains `shape`, `border: Option<Border>`, `shadow: bool` and `crop: Crop`, all `#[serde(default)]`.
  - New `Layout::Split`. `SideBySide` keeps its name and serialised form. SideBySide fits both pictures at equal height and letterboxes them; Split fills each half of the width, cropped to fill.
  - `pub fn pip_mask(w: u32, h: u32, shape: PipShape) -> Vec<u8>` (one alpha byte per pixel, 255 inside, a 1-pixel anti-aliased edge).
  - `pub fn crop_rect(cam_w: u32, cam_h: u32, c: &Crop) -> (u32, u32, u32, u32)` (even-aligned, inside the camera picture).
  - `pub fn halves(out_w: u32, out_h: u32, a: (u32, u32), b: (u32, u32), fill: bool) -> ([u32; 4], [u32; 4])`.
  - `pub fn filter_spec(l: &Layout, g: &Geometry) -> (String, Vec<&'static str>)` (the graph and its input pad names: `bg`, `cam`, and `mask`/`bmask`/`smask` when the style needs them).
- Produces, in the desktop settings: `layout_presets: Vec<{ name: String, layout: Layout }>`, saved, applied and deleted from the PiP editor ("custom layout presets", §8).

- [ ] **Step 1: Write the failing tests.**
  - `pip_mask_circle`: the centre is 255, the corners are 0, the pixel count inside is within 2 % of πr².
  - `pip_mask_rounded_radius_zero_is_rect`.
  - `crop_rect_zoom2_centre`: a 1280×720 camera gives (320, 180, 640, 360).
  - `crop_rect_pan_clamped_at_edge`: `cx=1.0` at zoom 4 stays inside.
  - `halves_split_and_sbs` (exact rectangles for a 1920×1080 output with a 1920×1080 source and a 1280×720 camera).
  - On exports from solid-colour fixtures (`rs_testkit::fixtures`; add `solid(path, rgb, w, h, secs)` if absent):
    - `circle_pip_shows_source_at_pip_corner`: the pixel at the PiP's corner is the source colour ±12, its centre the camera colour ±12;
    - `border_colour_drawn`: 2 px inside the outer edge is the border rgb ±16;
    - `shadow_darkens_source`: the luma 6 px below-right of the PiP is < the source luma −10;
    - `split_layout_halves` and `side_by_side_letterboxed` (colours at the left/right centres; black bars in SideBySide).
  - `extreme_pip_geometry_renders` (width 1.0, border 20, shadow, margin 0, TopLeft, zoom 4 at cx=cy=1): export succeeds and the output has the source size.
  - `plan3_project_json_still_loads`: a `project.json` written at `b894b97` (stored as a test fixture) loads, renders with the default layout and serialises back with the new fields at their defaults.
  - Playwright: shape, border and shadow controls, zoom and pan, the side-by-side and split radios enabled, preset save/apply/delete.
- [ ] **Step 2: Run** `cargo test -p rs-export --test layout --test export` and `cargo test -p rs-project`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - Mask frames are GRAY8 inputs pushed with the same pts each tick.
  - Shape: `[p][mask]alphamerge`.
  - Border: a `color` source of `(pw+2b)×(ph+2b)` alphamerged with the outer-shape mask, overlaid before the PiP.
  - Shadow: the outer mask `boxblur=8`, black at 50 % alpha, overlaid at +6/+6 (clipped to the frame).
  - Crop: `crop=` before `scale`.
  - The existing opacity multiplies into the alpha.
  - The editor schematic draws the shape.
- [ ] **Step 4: Run** the Step 2 tests, the workspace, clippy and Playwright (Linux), and the workspace in the VM. Expected: PASS.
- [ ] **Step 5: Commit:** `feat: PiP shapes, border, shadow, crop/zoom, side-by-side and split, layout presets`.

### Task 3: Subtitle editor, styling and ASS

**Files:**
- Create: `crates/rs-subtitles/src/edit.rs`, `crates/rs-subtitles/src/style.rs`, `apps/desktop/src/lib/components/SubtitleEditor.svelte`, `apps/desktop/src-tauri/src/commands/subtitles.rs`
- Modify: `crates/rs-subtitles/src/format.rs` (`to_ass`), `crates/rs-export/src/subs.rs` (ASS header from the style), `crates/rs-project/src/format.rs` (`cues_path`), `crates/rs-cli/src/cmd/work.rs` and `main.rs` (`subtitles show|set`, `--format ass`, `export --asset ass`), `apps/desktop/src-tauri/src/commands/export.rs` (use the CueDoc), `apps/desktop/src/lib/views/Export.svelte`, locales, `docs/project-format.md`, `docs/cli.md`
- Test: `crates/rs-subtitles/tests/edit.rs` (new), `crates/rs-subtitles/tests/subtitles.rs` (ASS golden file), `crates/rs-cli/tests/cli.rs`, Playwright

**Interfaces:**
- Produces, in `rs_subtitles`:
  - `pub struct CueDoc { pub version: u32, pub language: Option<String>, pub cues: Vec<Cue>, pub style: SubtitleStyle, pub edited: bool }` (session clock), stored at `Project::cues_path(dir, session) = subtitles/<id>.cues.json` through `atomic_write`.
  - Methods, each returning `Result<()>` unless noted; `Err(InvalidInput)` leaves the doc unchanged:
    - `set_text(i, &str)` (empty text is an error);
    - `set_times(i, start: Ns, end: Ns)` (`start < end`, `>=` the previous end, `<=` the next start);
    - `split(i, at: Ns)` (`at` strictly inside; the text splits at the word boundary nearest the proportional character position);
    - `merge(i)` (with `i+1`; the texts join with a space and are re-wrapped by `CueRules`);
    - `delete(i)`;
    - `find(&str, case_sensitive) -> Vec<usize>`;
    - `replace_all(find, repl, case_sensitive) -> usize`;
    - `regenerate(&Transcript, &CueRules, from: Ns, to: Ns)` (replaces the cues overlapping `[from, to)` with freshly generated ones inside that range);
    - `validate()`.
  - Every successful edit sets `edited = true`.
  - `pub fn load_or_generate(path: &Path, t: &Transcript, r: &CueRules) -> Result<CueDoc>`.
  - `pub struct SubtitleStyle { font: String, size: u32, rgb: [u8; 3], background: Option<[u8; 3]>, opacity: f32, align: Align, outline: u32, margin_v: u32 }`, with `pub enum Align { Bottom, Middle, Top }` (ASS numpad 2/5/8).
  - `pub fn ass_header(s: &SubtitleStyle) -> String`.
  - `pub fn to_ass(cues: &[Cue], s: &SubtitleStyle) -> String`.
- Tauri commands:
  - `subtitles_get(session) -> CueDoc`;
  - `subtitles_edit(session, op: EditOp) -> CueDoc`, where `EditOp` is a serde-tagged enum mirroring the methods;
  - `subtitles_style_set(session, style) -> CueDoc`.

- [ ] **Step 1: Write the failing tests.**
  - `set_times_rejects_overlap_and_inverted` (the doc is unchanged after the error).
  - `split_at_word_boundary` ("hello big world" split at 1/3 of a 3 s cue gives "hello" + "big world" at the given time).
  - `merge_joins_and_rewraps`.
  - `delete_then_validate_ok`.
  - `replace_all_counts_case_insensitive`.
  - `regenerate_range_only_touches_overlapping`.
  - `default_style_header_equals_plan3_header` (byte-equal to the old `ASS_HEADER` constant).
  - `to_ass_golden` (golden file).
  - `export_uses_edited_cues`: edit cue 0's text, export combined, and the embedded mov_text stream contains the new text.
  - `retranscribe_keeps_edited_cues`: transcribe again; `cues.json` is unchanged and the result says the edits were kept. Regeneration happens only through `regenerate` or an explicit "regenerate all".
  - CLI:
    - `subtitles_show_set_roundtrip` (show → edit the JSON → set → show);
    - `subtitles set` with an overlapping doc exits non-zero with "overlaps";
    - `subtitles export --format ass` writes `[Script Info]`.
  - Playwright: edit text and times, split, merge, delete, search/replace, language field, style panel with a live preview box, "Regenerate selection".
- [ ] **Step 2: Run** `cargo test -p rs-subtitles` and the CLI tests by name. Expected: FAIL.
- [ ] **Step 3: Implement.** The language in the CueDoc overrides the transcript language in the subtitle stream's language tag.
- [ ] **Step 4: Run** the Step 2 tests, the workspace, clippy and Playwright (Linux), and the workspace in the VM. Expected: PASS.
- [ ] **Step 5: Commit:** `feat: subtitle editor, styling and ASS export`.

### Task 4: Duplicate, archive and restore projects

**Files:**
- Create: `crates/rs-project/src/ops.rs`
- Modify: `Cargo.toml` (workspace dependency `zip` with default features off and `deflate` on; check its licence against `deny.toml`), `crates/rs-project/src/lib.rs`, `crates/rs-cli/src/main.rs` and `cmd/project.rs` (`project duplicate|archive|restore`), `apps/desktop/src-tauri/src/commands/project.rs`, `apps/desktop/src/lib/views/Projects.svelte`, locales, `docs/project-format.md` (archive layout), `docs/cli.md`
- Test: `crates/rs-project/tests/ops.rs` (new), `crates/rs-cli/tests/cli.rs`, Playwright

**Interfaces:**
- Produces, in `rs_project::ops`:
  - `pub fn duplicate(src: &Path, dst: &Path, name: &str) -> Result<Project>`:
    - new id;
    - `sessions/`, `transcripts/` and `subtitles/` are copied; `exports/` is not;
    - the source is referenced, not copied;
    - the result is registered in the index.
  - `pub struct ArchiveOptions { pub include_source: bool, pub include_exports: bool }`.
  - `pub fn archive(dir: &Path, out: &Path, o: &ArchiveOptions) -> Result<ArchiveReport>`:
    - the zip has the project files at the root;
    - with `include_source`, the source is stored at `media/<file name>`, and the archived `project.json` has `location = "media/<file name>"` (the on-disk project is untouched);
    - the zip is written through staging plus rename;
    - `out` goes through `guard_output`.
  - `pub struct ArchiveReport { pub files: usize, pub bytes: u64 }`.
  - `pub fn restore(zip: &Path, dst: &Path) -> Result<Project>`:
    - `dst` must not exist or must be empty;
    - every entry name must pass `is_contained`;
    - everything is extracted into a staging dir beside `dst`, then renamed;
    - an included source is checked against `source.sha256`;
    - the project gets a new id if its id is already in the index;
    - the result is registered in the index.

- [ ] **Step 1: Write the failing tests.**
  - `duplicate_copies_sessions_not_exports_or_source`.
  - `archive_without_source_roundtrip` and `archive_with_source_roundtrip`, using a source named `reacción.mp4`: restore, then `validate()` reports no issues and render works.
  - `archive_never_touches_project_or_source` (hashes and mtimes before and after).
  - `restore_refuses_zip_slip` (an entry `../evil` gives an error; nothing exists outside `dst`; `dst` is absent).
  - `restore_refuses_truncated_zip`.
  - `restore_detects_source_mismatch` (a tampered `media/` file gives an error naming sha256; no index entry).
  - `restore_twice_gets_new_id`.
  - CLI round trip of the three commands.
  - Playwright: Duplicate, "Archive…" (with an include-source checkbox) and "Restore…" on the Projects page.
- [ ] **Step 2: Run** `cargo test -p rs-project --test ops` and the CLI tests. Expected: FAIL.
- [ ] **Step 3: Implement** `ops.rs`, the CLI and the UI.
- [ ] **Step 4: Run** the Step 2 tests, `cargo deny check`, the workspace, clippy and Playwright (Linux), and the workspace in the VM. Expected: PASS.
- [ ] **Step 5: Commit:** `feat: duplicate, archive and restore projects`.

### Task 5: Two-hour soak test on Linux and Windows

**Files:**
- Create: `scripts/soak-test.sh`, `scripts/soak-test-windows.ps1`, `docs/benchmarks/soak-2026-12.md`
- Test: `scripts/tests/soak-test.Tests.sh` (stub CLI: a growing RSS → FAIL)

**Interfaces:**
- Consumes:
  - `reactionstudio project create`;
  - `session record --live --camera test --mic test --duration S` (with `RS_TEST_DEVICES=1`; the barcode test camera);
  - `render`;
  - `rs-sync-check <session dir> <combined.mp4> <reaction.mp4>`;
  - `ffprobe` when present.
- Produces: `soak.md` and `samples.csv` (t, rss_mib, cpu_pct, free_disk) in `--out`; exit 1 on any FAIL.

- [ ] **Step 1: Write the failing test.** A stub CLI whose reported RSS grows by 1 MiB per sample. The soak script must report `| FAIL | memory bounded |` and exit 1. Run it: FAIL (no script).
- [ ] **Step 2: Write the scripts.** Defaults: 7200 s, one sample every 10 s. Checks:
  - **memory bounded:** max RSS minus RSS at 5 min < 64 MiB;
  - **frames:** at least 99.5 % of the expected count, 0 dropped, no warnings;
  - **sizes:** the camera and mic file durations are within 0.5 s of the duration;
  - **render:** completes;
  - **sync:** `rs-sync-check` passes;
  - the mic drift in ppm is reported;
  - the peak CPU is reported.

  The script runs detached (`nohup`/`Start-Process`), because lab jobs stop at 3600 s, and is polled.
- [ ] **Step 3: Run** the stub test (PASS). Then run a 10-minute run on Linux (all PASS), the 2-hour run on Linux, and the 2-hour run in the Windows VM. Record the numbers in `docs/benchmarks/soak-2026-12.md`. The machines are the lab LXC (4 vCPU) and the VM (6 vCPU); state that both are simulated devices (§20).
- [ ] **Step 4: Commit:** `test: two-hour soak test, results on the lab Linux and Windows machines`.

### Task 6: Packages, hardware checklists, status

**Files:**
- Modify: `docs/testing/hardware-test-legion5.md` and `hardware-test-jasonyoga.md` (encoder checks; styled PiP; subtitle editor; archive round trip; a 2-hour soak with real devices as an optional step), `scripts/hw-test-linux.sh` and `scripts/hw-test-windows.ps1` (report `hw_encoders` and one render with `--encoder auto`, checking that `report.encoder` is the first usable hardware encoder), `docs/plan/STATUS.md`, `docs/plan/EXECUTION_PLAN.md` §6, `PLATFORM_SUPPORT.md`, `README.md` (feature list)
- Test: `scripts/tests/hw-test-windows.Tests.ps1` and the Linux hw-test-script test still pass.

- [ ] **Step 1:** Rebuild the `.deb`, the AppImage, and the x64 and ARM64 setup and portable packages. Run the package checks (Linux deps now include libva). Record the sizes and sha256 values in STATUS.
- [ ] **Step 2:** Run every Linux and Windows gate from Plan 3 (fmt, clippy ×2, deny, workspace, svelte-check, vitest, Playwright, WebDriver, stage selftest, hw-test `--test-devices`, install test). Expected: all PASS; record the counts.
- [ ] **Step 3: Commit:** `docs: Plan 4 status, packages, hardware checklists`.

## Final

Fresh whole-branch review (model `fable`, the most capable), then one fix pass, PR to `main`. After the merge, and with the owner's go-ahead, run on the laptops:
- the encoder checks;
- the styled PiP export;
- an optional real-device soak.
