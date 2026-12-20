# Plan 5 — Spec §9 audio processing Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Clean up the commentary voice (echo of the original removed using the played signal, noise
reduced, rumble filtered, level evened out, optional EQ), detect clipping, advise headphones when echo
remains, and let the user hear the mix from the audio mixer before exporting.

**Architecture:** All voice processing runs **offline at export time** in pure Rust (`rs-audio`), on the
microphone signal already aligned to the output timeline; the reference for echo cancellation is
track 1 (the original exactly as it was played, pauses and speed changes included). `mic.mkv` is never
changed (the clean recording, spec §9 / §14). A short excerpt renderer gives the mixer a "Listen"
preview through the default audio output. Existing VAD, ducking, loudness and limiter stay; VAD now
runs on the processed voice so echo of the original no longer triggers ducking.

**Tech Stack:** Rust (rs-audio, rs-export, rs-session, Tauri commands), `realfft` (MIT/Apache-2.0)
for FFTs, Svelte 5 (AudioMixer, ControlBar), Playwright with the IPC mock, vitest.

**Spec:** `docs/MASTER_PROMPT.md` §9 (audio processing and mixing), §10 (three tracks: track 2
"optional speech enhancement / noise suppression / normalization"), §14 (originals never modified),
§20 (simulated tests are not proof).

## Global Constraints

- Licences: GPL-3.0-or-later project; new crates only from the `deny.toml` allow-list (`realfft`,
  `rustfft`: MIT OR Apache-2.0). No model files, no C/C++ DSP libraries.
- Ducking 12–18 dB (default 18), loudness −16 LUFS, true peak −1 dBTP stay "adjustable presets".
- Track 1 unprocessed (spec §10). Track 2 = processed voice when processing is on. Track 3 = processed
  voice + ducked original, normalised and limited.
- `mic.mkv` and the source video are never modified.
- Every processing stage can be switched off; with everything off the voice is bit-identical to today.
- All builds and tests in the lab-host lab (Linux LXC, then Windows VM); laptops only for later hardware
  tests. Echo cancellation with real speakers is **not tested on hardware** until the owner's session.
- Strings in en/es/ca/fr; keyboard and screen-reader accessible (axe test stays green).
- Old `project.json` files (no `voice` key) must load with the defaults.

## Defaults (decided here; adjustable)

| Setting | Default |
|---|---|
| `voice.enabled` | true |
| high-pass | 80 Hz, 4th order (two RBJ biquads, Q = 0.707) |
| echo cancellation | on; filter length 200 ms; delay search 0–500 ms |
| noise reduction | on; 12 dB maximum reduction |
| EQ (low shelf 150 Hz, presence peak 3 kHz Q 1, high shelf 8 kHz) | 0 / 0 / 0 dB (bypassed) |
| AGC | on; target −20 dBFS RMS on voiced frames; gain −12…+24 dB; 3 dB/s max slew |
| compressor | on; threshold −24 dBFS, ratio 3:1, attack 10 ms, release 150 ms, knee 6 dB |
| clipping | a sample with abs ≥ 0.999 in the raw microphone signal |
| headphone advice | echo detected (delay found with normalised correlation ≥ 0.3) and ERLE < 15 dB |

## Review Focus

1. A project saved before Plan 5 (no `voice` in `project.json`) opens and exports with the defaults → Task 6 test `old_project_json_gets_voice_defaults`.
2. A source with no audio stream, or the user muted the player while recording (reference silent) → no echo cancellation attempted, voice unchanged by AEC, no warning → Task 4 test `silent_reference_passes_voice_through`, Task 6 test `export_source_without_audio`.
3. A microphone that is muted/all zeros, or a recording shorter than one processing block → no NaN, output length exact, AGC does not boost silence → Task 5 test `chain_handles_silence_and_tiny_input`.
4. Pauses and speed changes during recording → processed track 2 has exactly the timeline length and the reference is silent in freezes → Task 6 test `voice_processing_keeps_timeline_length`.
5. "Listen" pressed while recording, or with no session yet → a clear refusal, nothing plays; pressed while the player plays → the player pauses first → Task 8 tests.

---

### Task 0: Branch, plan bookkeeping, ADR

**Files:**
- Modify: `docs/plan/EXECUTION_PLAN.md` (§6 table: Plan 4e merged PR #7; Plan 5 row = this file)
- Create: `docs/adr/0011-audio-processing-offline.md`

- [ ] **Step 1:** `git checkout -b plan5-audio-processing` from `main` (`cd68496` or later).
- [ ] **Step 2:** ADR-0011: processing offline at export (deterministic, testable in the lab, raw mic
  kept, reference exactly aligned); own DSP in pure Rust + `realfft` instead of webrtc-audio-processing
  (C++/meson builds for Windows ARM64, Android, iOS) or RNNoise (model weights); live AEC during
  recording not done (no live processed monitor needed: the user hears themselves acoustically);
  limits: non-linear speaker distortion and a moving laptop leave residual echo → headphone advice.
- [ ] **Step 3:** Commit `docs: Plan 5 plan, ADR-0011`.

### Task 1: Filters and clipping detection

**Files:**
- Create: `crates/rs-audio/src/filters.rs`, `crates/rs-audio/src/clip.rs`
- Modify: `crates/rs-audio/src/lib.rs`, `crates/rs-audio/src/vad.rs` (move `Biquad` to `filters.rs`, `pub`)
- Test: `crates/rs-audio/tests/voice.rs` (new; copy the `db` / `speech_like` helpers from `tests/dsp.rs`, add `sine(hz, secs, level_db)`)

**Interfaces — Produces:**
- `pub struct Biquad` with `highpass(sr, hz)`, `lowpass(sr, hz)`, `peaking(sr, hz, q, gain_db)`, `low_shelf(sr, hz, gain_db)`, `high_shelf(sr, hz, gain_db)`, `run(&mut self, x: f32) -> f32`
- `pub struct HighPass` (two cascaded highpass biquads): `new(sr: u32, hz: f32)`, `process(&mut self, x: &mut [f32])`
- `#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)] pub struct EqParams { pub low_db: f32, pub presence_db: f32, pub high_db: f32 }`
- `pub struct Eq`: `new(sr, &EqParams)`, `is_flat(&self) -> bool`, `process(&mut self, x: &mut [f32])` (no-op when flat)
- `#[derive(Serialize, Clone, Debug, PartialEq, Default)] pub struct ClipReport { pub samples: u64, pub runs: Vec<std::ops::Range<usize>> }`; `pub fn detect_clipping(x: &[f32], offset: usize, r: &mut ClipReport)` (streaming, appends; adjacent runs ≤ 10 ms apart merged); `pub const CLIP_LEVEL: f32 = 0.999;`

- [ ] **Step 1: failing tests** in `tests/voice.rs`:
  - `highpass_removes_rumble`: 30 Hz sine at −20 dBFS through `HighPass::new(48000, 80.0)` → steady-state RMS ≤ −40 dBFS; 1 kHz sine at −20 → within ±0.5 dB.
  - `eq_flat_is_bit_exact`: `Eq` with `EqParams::default()` leaves a `speech_like` buffer bit-identical.
  - `eq_presence_boost`: `presence_db = 6.0` → 3 kHz sine +6 ± 0.5 dB, 200 Hz sine within ±0.5 dB.
  - `clipping_runs_found`: zeros with samples at 1.0 for [1000,1010) and [1100,1105) and [48000,48001) → `samples == 16`, `runs == [1000..1105, 48000..48001]`; a −1 dBFS sine → `samples == 0`.
- [ ] **Step 2:** run `cargo test -p rs-audio --test voice` in the lab → FAIL (unresolved imports).
- [ ] **Step 3:** implement (RBJ cookbook formulas for peaking and shelves, slope S = 1).
- [ ] **Step 4:** `cargo test -p rs-audio` → all PASS (the existing `dsp.rs` VAD tests too).
- [ ] **Step 5:** commit.

### Task 2: Compressor and automatic gain control

**Files:** Create `crates/rs-audio/src/dynamics.rs`; Test `crates/rs-audio/tests/voice.rs`

**Interfaces — Produces:**
- `#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)] pub struct CompressorParams { pub threshold_db: f32, pub ratio: f32, pub attack_ms: f32, pub release_ms: f32, pub knee_db: f32 }` (Default = table above)
- `pub struct Compressor`: `new(sr, &CompressorParams)`, `process(&mut self, x: &mut [f32])` — feed-forward, peak-follower detector in dB with one-pole attack/release, soft knee, no make-up gain (AGC and loudness handle level).
- `#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)] pub struct AgcParams { pub target_db: f32, pub min_gain_db: f32, pub max_gain_db: f32, pub max_slew_db_per_s: f32 }` (Default = table above)
- `pub struct Agc`: `new(sr, &AgcParams, vad: &VadParams)`, `process(&mut self, x: &mut [f32])` — per 20 ms frame: if frame RMS ≥ `vad.threshold_db`, move the gain toward `target_db − smoothed voiced RMS` (smoothing 1 s), limited by the slew and gain range; unvoiced frames hold the gain; gain interpolated per sample. `pub fn gain_db(&self) -> f32`.

- [ ] **Step 1: failing tests:**
  - `compressor_ratio`: 1 kHz sine stepping from −40 to −4 dBFS (20 dB above threshold −24) at 1 s, ratio 3, knee 0 → steady output peak −24 + 20/3 = −17.3 ± 0.5 dB; below threshold (−40) unchanged ± 0.1 dB.
  - `compressor_attack`: after the step, output within 3 dB of steady state by 50 ms (attack 10 ms).
  - `agc_brings_quiet_voice_up`: `speech_like` bursts at −40 dBFS for 10 s → RMS over voiced parts of the last 4 s = −20 ± 2 dB.
  - `agc_caps_gain_and_ignores_silence`: −70 dBFS noise only (below VAD threshold) → `gain_db()` stays 0 ± 0.1; voice at −60 → gain never above `max_gain_db` (24).
- [ ] **Step 2:** run → FAIL. **Step 3:** implement. **Step 4:** run → PASS. **Step 5:** commit.

### Task 3: Noise reduction

**Files:** Create `crates/rs-audio/src/denoise.rs`; Modify `crates/rs-audio/Cargo.toml`, root `Cargo.toml` (`realfft` workspace dependency); Test `tests/voice.rs`

**Interfaces — Produces:**
- `pub struct Denoiser`: `new(sr: u32, max_reduction_db: f32)`, `process(&mut self, x: &[f32]) -> Vec<f32>` (streaming; returns what is ready), `flush(&mut self) -> Vec<f32>`, `latency(&self) -> usize`. Over a whole call sequence the output length equals the input length (the caller trims `latency()` at the start, as with `Limiter`).
- Approach: STFT 1024-point (≈21 ms) Hann, 50 % overlap (sqrt-Hann analysis/synthesis), noise PSD by minimum statistics over ~1.5 s per bin, decision-directed a-priori SNR (α = 0.98), Wiener gain floored at `10^(−max_reduction_db/20)`, gain smoothed across neighbouring bins.

- [ ] **Step 1: failing tests:**
  - `denoise_lowers_steady_noise`: white noise at −50 dBFS for 6 s plus `speech_like` −20 dBFS bursts at 2–3 s and 4–5 s → noise-only RMS in 5.5–6 s drops ≥ 9 dB; burst RMS within ±3 dB.
  - `denoise_length_exact`: 12 345 samples in blocks of 1000 + flush, minus latency → exactly 12 345.
  - `denoise_silence_no_nan`: all zeros → all outputs finite and 0.
- [ ] **Step 2:** FAIL. **Step 3:** implement. **Step 4:** PASS; `cargo deny check` PASS with `realfft`. **Step 5:** commit.

### Task 4: Echo cancellation with the played signal as reference

**Files:** Create `crates/rs-audio/src/aec.rs`; Test `tests/voice.rs` (helper `room_echo(ref, delay_ms, gain_db)`: delay plus 8 decaying taps over 40 ms)

**Interfaces — Produces:**
- `pub fn estimate_delay(mic: &[f32], reference: &[f32], sr: u32, max_ms: u32) -> Option<(usize, f32)>` — GCC-PHAT over the whole buffers (both mono, same length, decimated to 16 kHz for the search); returns (delay in samples at `sr`, normalised peak correlation); `None` when the reference is silent (RMS < −70 dBFS).
- `#[derive(Serialize, Clone, Copy, Debug, PartialEq)] pub struct EchoReport { pub detected: bool, pub delay_ms: f32, pub erle_db: f32 }` and `impl EchoReport { pub fn needs_headphones(&self) -> bool }` (detected && erle_db < 15).
- `pub struct EchoCanceller`: `new(sr, filter_ms: u32, delay: usize)`, `process(&mut self, mic: &[f32], reference: &[f32]) -> Vec<f32>` (same length out as in; mono), `report(&self) -> EchoReport` (ERLE = 10·log10(mic power / output power) measured on blocks where the reference is active and the output is not voice-dominated, i.e. a double-talk detector by Geigel: skip adaptation when |mic| > 0.6·max|ref| over the filter span).
- Approach: reference delayed by `delay − 5 ms`, then partitioned-block frequency-domain NLMS (block 256, partitions to cover `filter_ms`, step 0.5, regularised), followed by a mild residual-echo suppressor (per-bin gain from the echo estimate, floor −15 dB).
- `pub const ECHO_CORR_MIN: f32 = 0.3;` (below: no echo, the canceller is not run).

- [ ] **Step 1: failing tests:**
  - `delay_found`: reference = `speech_like` 8 s; mic = `room_echo(ref, 30 ms, −6 dB)` → delay 30 ± 1 ms, correlation ≥ 0.3.
  - `echo_removed`: same mic + a different-seed voice burst at −20 dBFS in 4–5 s → over 6–8 s (echo only) output ≥ 20 dB below mic; burst RMS (4–5 s) within ±3 dB of the voice alone; `report().detected && erle_db ≥ 20 && !needs_headphones()`.
  - `silent_reference_passes_voice_through`: reference zeros → `estimate_delay` is `None` (the chain then skips AEC, Task 5).
  - `unrelated_reference_not_detected`: independent noise as reference → correlation < 0.3.
- [ ] **Step 2:** FAIL. **Step 3:** implement. **Step 4:** PASS. **Step 5:** commit.

### Task 5: The voice chain

**Files:** Create `crates/rs-audio/src/voice.rs`; Test `tests/voice.rs`

**Interfaces — Consumes:** Tasks 1–4. **Produces:**
- `#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)] #[serde(default)] pub struct VoiceSettings { pub enabled: bool, pub highpass: bool, pub echo_cancel: bool, pub noise_reduction: bool, pub noise_reduction_db: f32, pub eq: EqParams, pub agc: bool, pub agc_params: AgcParams, pub compressor: bool, pub compressor_params: CompressorParams }` with `Default` = the defaults table (`noise_reduction_db: 12.0`).
- `#[derive(Serialize, Clone, Debug, PartialEq, Default)] pub struct VoiceReport { pub clipping: ClipReport, pub echo: Option<EchoReport> }`
- `pub fn process_voice(mic: &[f32], reference: Option<&[f32]>, sr: u32, s: &VoiceSettings, vad: &VadParams) -> (Vec<f32>, VoiceReport)` — mono in, mono out, same length. Clipping is measured on the raw `mic` first (always, even when `enabled` is false). Order: high-pass → AEC (only if `reference` is Some and `estimate_delay` returns correlation ≥ `ECHO_CORR_MIN`) → noise reduction → EQ → AGC → compressor. Whole-buffer API: the export works per session (a 2-hour mono mic at 48 kHz is 1.4 GB as f32 — **too big**), so also:
- `pub struct VoiceChain`: `new(sr, &VoiceSettings, &VadParams, delay: Option<usize>)`, `process(&mut self, mic: &[f32], reference: &[f32]) -> Vec<f32>` (streaming, output length = input length, the denoiser latency compensated internally by delaying, and trimming at `finish`), `finish(self) -> (Vec<f32>, VoiceReport)`. `process_voice` is a thin wrapper over it. The delay comes from `estimate_delay` on the first ≤ 60 s where the reference is active (the export does a first pass, Task 6).

- [ ] **Step 1: failing tests:**
  - `chain_off_is_bit_exact`: `enabled: false` → output == input bit for bit; clipping still reported.
  - `chain_defaults_improve_echoey_noisy_voice`: echo (30 ms, −6 dB) + noise −50 dBFS + voice −35 dBFS bursts → echo-only region ≥ 20 dB lower relative to voice level than in the input; voice RMS −20 ± 3 dB (AGC).
  - `chain_handles_silence_and_tiny_input`: zeros of length 0, 1, 100 and 48 000, reference zeros → finite, same lengths, all zero.
  - `chain_streaming_equals_whole`: blocks of 4800 vs one call → identical output (± 1e-6).
- [ ] **Step 2:** FAIL. **Step 3:** implement. **Step 4:** PASS + `cargo clippy -p rs-audio --all-targets -- -D warnings`. **Step 5:** commit.

### Task 6: Export uses the voice chain

**Files:**
- Modify: `crates/rs-export/src/audio.rs` (`MixSettings` gets `#[serde(default)] pub voice: VoiceSettings`; `commentary_track` takes the original track path as reference; `AudioTracks` gets `voice: VoiceReport`; `render_commentary` renders the original to a temp file first)
- Modify: `crates/rs-export/src/lib.rs` (`ExportReport.warnings` gets the clipping and echo notes)
- Modify: `apps/desktop/src-tauri/src/commands/project.rs` (`check_mix`: AGC target −40…−6 dBFS, noise reduction 0…30 dB, EQ each −12…+12 dB, compressor threshold −60…0, ratio 1…20)
- Test: `crates/rs-export/tests/audio_tracks.rs`, `apps/desktop/src-tauri/tests/commands.rs`

**Interfaces — Consumes:** `VoiceChain`, `estimate_delay`, `VoiceReport` (Task 5). **Produces:**
- Warning texts (English in the report; the UI maps them by prefix, Task 8): `"microphone clipped: {n} samples in {k} places (lower the input level)"` and `"echo of the original remained in the microphone (use headphones next time)"`.
- Commentary rendering: pass 1 writes the aligned raw mic (stereo, as today) to the temp dir **and** collects the first ≤ 60 s of mono mic and track-1 mono where the reference is active for `estimate_delay`; pass 2 streams both files block by block through `VoiceChain` (mono), writes stereo (L = R) track 2 and runs `VadFrames` on the processed voice. With `voice.enabled == false` the old single pass is kept (bit-exact track 2).

- [ ] **Step 1: failing tests** (use the existing fixtures/rs-testkit helpers of `audio_tracks.rs`):
  - `voice_processing_removes_echo_of_original`: session whose mic = echo of the source audio (delay 40 ms, −10 dB) + a voice burst → track 2 echo-only region ≥ 15 dB lower than the raw mic; report has `echo.detected`.
  - `voice_processing_keeps_timeline_length`: a journal with a pause and a 1.5× segment → all three tracks exactly `at(tl.duration)` samples.
  - `voice_off_matches_previous_output`: `voice.enabled = false` → track 2 bit-identical to the pre-Plan-5 renderer (render with the old code path kept as the off branch).
  - `export_source_without_audio`: a video-only source → export succeeds, no echo warning.
  - `clipping_reported_in_warnings`: mic fixture with clipped samples → a warning starting `"microphone clipped"`.
  - commands.rs `old_project_json_gets_voice_defaults`: a `project.json` without `voice` → `export.mix.voice == VoiceSettings::default()`; `check_mix` refuses `agc_params.target_db = 0.0`.
- [ ] **Step 2:** FAIL. **Step 3:** implement. **Step 4:** `cargo test --workspace` PASS. **Step 5:** commit.

### Task 7: Clipping warning while recording

**Files:**
- Modify: `crates/rs-session/src/live.rs` (`LiveStatus.mic_clipped: u64`, counted with `CLIP_LEVEL` where `mic_peak` is computed)
- Modify: `apps/desktop/src-tauri/src/state.rs` (status JSON `mic_clipped`; the preview status too, from `Meter::clipped()`)
- Modify: `apps/desktop/src/lib/api.ts`, `apps/desktop/src/lib/components/ControlBar.svelte`, `NewProjectWizard.svelte` (step 2), locales
- Test: `crates/rs-session` live test, `apps/desktop/tests/e2e/clipping.spec.ts`

- [ ] **Step 1: failing tests:** a live-session test feeding test-mic audio at full scale → `mic_clipped > 0`; Playwright: mock status with `mic_clipped` rising → `role="status"` text "Microphone is clipping — lower its input level" appears in the control bar, and disappears 3 s after the count stops rising; in the wizard's step 2 the same text under the meter.
- [ ] **Step 2:** FAIL. **Step 3:** implement (strings `rec.clipping` in en/es/ca/fr). **Step 4:** PASS. **Step 5:** commit.

### Task 8: Listen to the mix (live preview) and the voice controls

**Files:**
- Modify: `crates/rs-session/src/timeline.rs` (`pub fn slice(&self, from: Ns, to: Ns) -> CompositeTimeline`)
- Modify: `crates/rs-export/src/audio.rs` (`pub fn render_excerpt(tl, session, source, s: &MixSettings, from: Ns, len: Ns, cancel) -> Result<Excerpt>`; `pub struct Excerpt { pub original: Vec<f32>, pub commentary: Vec<f32>, pub mixed: Vec<f32>, pub levels: [f32; 3], pub voice: VoiceReport }`, stereo 48 kHz, `levels` = peak dBFS of each; 4 s of warm-up rendered before `from` and dropped so AEC and AGC have settled; loudness gain measured on the excerpt)
- Create: `apps/desktop/src-tauri/src/commands/mixpreview.rs` (`mix_preview(st, session: String, at_ms: u64, part: PreviewPart) -> ApiResult<MixPreviewDto>`, `mix_preview_stop(st)`; `enum PreviewPart { Mixed, Commentary, Original }`; plays on `CpalOutput::open_default()`, `NullOutput` when `RS_TEST_DEVICES` is set; refuses while recording (`ApiError` code `busy`) and when the project has no session; pauses the player first); register in `lib.rs`
- Modify: `apps/desktop/src/lib/api.ts`, `components/AudioMixer.svelte`, locales, `tests/e2e/mock.ts`
- Test: timeline unit test, `rs-export` test, `apps/desktop/src-tauri/tests/commands.rs`, `apps/desktop/tests/e2e/audio-mixer.spec.ts`

**Mixer UI (decided):** basic mode shows Original level, Voice level, Ducking, **Mix loudness** (the LUFS target, moved out of advanced), and a **Voice** group with switches "Clean up my voice" (enabled), "Remove echo of the video", "Reduce background noise", "Even out my level" (AGC + compressor); advanced adds rumble filter, noise reduction amount, EQ low/presence/high, fades and the peak ceiling. A **Listen** row: a time slider over the latest session (default 0:00, label mm:ss), buttons "Mix", "Voice only", "Original only", "Stop", and three static meters (Original / Voice / Mix peak of the excerpt). Changing a control while listening re-renders and restarts at the same point. When the excerpt's `voice.echo.needs_headphones()` is true, a note "Some echo of the video stays in your voice. Headphones fix this." The old `mix.previewNote` key is removed.

- [ ] **Step 1: failing tests:**
  - `slice_keeps_segments`: a timeline with Play/Freeze/Play(1.5×) segments sliced across a boundary → durations add up to `to − from`, `src_start` advanced by the cut × rate.
  - `excerpt_length_and_levels`: `render_excerpt` 5 s → each part 240 000 frames stereo; `levels` finite.
  - commands: `mix_preview_refused_while_recording` (code `busy`), `mix_preview_without_session` (code `invalid`).
  - Playwright: voice switches save `mix.voice.*` via `project_settings_set`; "Listen → Mix" calls `mix_preview` with `part: "Mixed"` and the slider time; changing a slider while listening calls `mix_preview` again; headphones note shown when the mock returns `needs_headphones: true`; axe clean.
- [ ] **Step 2:** FAIL. **Step 3:** implement. **Step 4:** PASS (Playwright full suite, vitest, svelte-check 0/0). **Step 5:** commit.

### Task 9: Docs, gates, review, merge

- [ ] **Step 1:** README audio section, `docs/cli.md` (`audio mix` now processes the voice), laptop checklists: a step "record once with speakers, once with headphones; listen to track 2 and the mixer's Listen" (marked for the owner's hardware session), STATUS.md row.
- [ ] **Step 2:** Linux lab: fmt, clippy ×2, deny, workspace, svelte-check, vitest, Playwright, WebDriver, stage self-test, packages, hw-test (with PulseAudio started). Listen check by measurement: export the hw-test session with voice on and off; quote the ERLE and warnings.
- [ ] **Step 3:** Windows VM: clippy, workspace, release builds, packages; desktop session: install test, stage self-test, WebDriver 3/3 (reboot the VM first if it has run builds for hours).
- [ ] **Step 4:** fresh reviewer on the whole branch; fix Critical/Important RED→GREEN.
- [ ] **Step 5:** PR, merge when both labs are green (owner rule), copy builds to the laptops.

## Verification summary

Synthetic-signal tests prove the DSP on known echoes and noise; they do **not** prove the result on a
real laptop speaker and microphone (spec §20). That stays NOT EXECUTED until the owner's hardware session.
