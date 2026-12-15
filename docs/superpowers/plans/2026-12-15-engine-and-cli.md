# ReactionStudio Plan 1 — Media engine and CLI (Phase 0 + headless Phase 1) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A headless Rust engine and `reactionstudio` CLI that records a deterministic (simulated-device) reaction session against a source video and exports `reaction.mp4` and `combined.mp4`. `combined.mp4` has a PiP overlay, exactly three audio tracks with the third as default, and local Whisper subtitles. Everything is verified by automated tests in a lab-host Linux lab environment.

**Architecture:** A Cargo workspace of small crates. The session **event journal** (JSONL, monotonic session clock) is the single source of truth. A pure function turns it into a **composite timeline** (play / freeze segments). Exports read the original files and the timeline; they never depend on matching durations. FFmpeg is used in-process through `ffmpeg-next` (no shell commands). Devices sit behind traits. Plan 1 implements simulated devices on a virtual clock; real cameras, microphones and the Tauri UI are Plan 2.

**Tech Stack:** Rust stable (pinned in Task 1), FFmpeg 9.1 built `--enable-gpl --enable-libx264` (no `--enable-nonfree`), ffmpeg-next 9.1, whisper-rs 0.16 (whisper.cpp), rusqlite 0.44 (bundled), clap 4.6, serde/serde_json, ebur128 0.1, thiserror 2, sha2 0.11, uuid 1, tempfile 3. Versions are the latest on crates.io on 2026-12-15; Task 1 pins them in `Cargo.lock`.

**Spec:** `docs/MASTER_PROMPT.md` (sections cited as §N), decisions in `docs/plan/EXECUTION_PLAN.md` §5 and `docs/adr/`.

## Where and how work runs

- All work happens in one lab environment: profile `linux`, project `reactionstudio`, created through the `lab` MCP. The git working copy lives at `/work/ReactionStudio` inside it. No builds run on the lab-host host or on the laptops.
- **Sync:** after each task, `git bundle create /tmp/rs.bundle main` in the environment, `transfer_file` download, then `git pull /path/rs.bundle main` into `<host-share>/ReactionStudio`. Push to the private GitHub repo freely (owner OK, 2026-12-15); the lab env is the working copy and pushes to GitHub, the share copy pulls.
- Use the lab caches: apt `http://<lab-cache>:3142`, cargo `:8082`, npm `:4873`.
- Every "Run" line below runs inside the environment through `execute_command`, with cwd `/work/ReactionStudio`.

## Global Constraints

- Licence GPL-3.0-or-later; dependencies must be GPL-3.0-compatible; no GPL-2.0-only crates; never `--enable-nonfree` (ADR-0001).
- No raw video frames through JSON/IPC (§3). No shell command built from user or media strings (§18).
- Never modify or overwrite original media files (§14).
- Never upscale. Output resolution = source resolution unless the user sets a lower cap (§5, §13).
- Defaults: MP4, H.264 (libx264) + AAC-LC (FFmpeg native `aac`); MKV as alternative (§13).
- Audio tracks in `combined.mp4`, in this order: 1 `Original Audio`, 2 `Commentary`, 3 `Commentary + Original`. Only track 3 has `default` disposition. Language `und` unless known (§10).
- Ducking default 15 dB (configurable 12–18 dB). Loudness default −16 LUFS integrated, true-peak ceiling −1 dBTP. All are presets, not constants (§9).
- A/V sync error < 40 ms (§19). Memory bounded independently of source duration (§19).
- Atomic writes (temp file + rename in the same directory) for project metadata and deliverables (§19).
- Capture files use recoverable containers (Matroska) until export (§19).
- Transcribe the microphone only. No subtitles during silence (§11, §12).
- Output file names: `reaction.mp4`, `combined.mp4` (§13).

## Review Focus

1. **Source without an audio stream:** `combined.mp4` still has 3 tracks; track 1 is digital silence for the full length. Test in Task 8.
2. **Mismatched rates:** a 29.97 fps source with 44.1 kHz audio, plus 48 kHz mic, stays in sync (< 40 ms) and every output audio track is 48 kHz. Test in Task 8.
3. **Mono and 5.1 source audio:** track 1 keeps the source channel layout; tracks 2 and 3 are stereo; 5.1 is downmixed only for track 3. Test in Task 7.
4. **Degenerate sessions:** a session under 1 s, and a session where play is never pressed (only freeze on frame 0), export valid files. Test in Task 8.
5. **Hostile paths and references:** paths with spaces, Unicode or a leading `-` work; `project.json` media references containing `..` or absolute paths outside allowed roots are rejected; `http://` sources are refused unless `--allow-remote` is given. Tests in Tasks 3 and 11.

---

## Phase 0 — Lab environment and feasibility

### Task 0: Lab environment and GPL FFmpeg build

**Files:**
- Create: `scripts/lab/setup-linux.sh` (idempotent: apt packages via cache, rustup stable, cargo registry mirror config)
- Create: `scripts/build-ffmpeg.sh` (downloads FFmpeg 9.1 and x264 sources, verifies SHA-256, configures `--enable-gpl --enable-libx264 --disable-nonfree --enable-shared --prefix=/opt/rs-ffmpeg`, builds)
- Create: `scripts/ffmpeg-sources.sha256` (hashes recorded at download time, from upstream signatures/checksums)

**Interfaces:**
- Produces: `/opt/rs-ffmpeg` with `PKG_CONFIG_PATH=/opt/rs-ffmpeg/lib/pkgconfig`; env file `/etc/profile.d/rs-ffmpeg.sh`. Later tasks assume this.

- [ ] **Step 1:** `provision_environment(project_id=reactionstudio, profile=linux, name=rs-dev, ttl=24)`; wait for the job. Expected: environment id and state `running`.
- [ ] **Step 2:** Upload and run `setup-linux.sh`. Apt set: `build-essential clang cmake pkg-config nasm git curl libssl-dev espeak-ng`. Expected: `cargo --version` and `clang --version` print versions.
- [ ] **Step 3:** Run `scripts/build-ffmpeg.sh`. Expected: `/opt/rs-ffmpeg/bin/ffmpeg -hide_banner -encoders | grep libx264` lists `libx264`, and `ffmpeg -buildconf` shows `--enable-gpl` but not `--enable-nonfree`.
- [ ] **Step 4:** `snapshot_environment` named `toolchain-ready`. If the environment expires later, restore it from this snapshot.
- [ ] **Step 5:** `git init`, then commit the scripts with the docs already on the share (bring the share's files in via `transfer_file` upload).

### Task 1: Workspace skeleton, licence gate, lint gate

**Files:**
- Create: `Cargo.toml` (workspace), `rust-toolchain.toml` (pin the exact stable version installed in Task 0), `deny.toml`, `LICENSE` (GPL-3.0 text), `.cargo/config.toml` (lab registry mirror only through env var, not committed as default)
- Create crates (lib unless noted): `crates/rs-core`, `crates/rs-media`, `crates/rs-testkit`, `crates/rs-session`, `crates/rs-audio`, `crates/rs-export`, `crates/rs-transcribe`, `crates/rs-subtitles`, `crates/rs-project`, `crates/rs-cli` (bin `reactionstudio`)

**Interfaces:**
- Produces: `rs_core::Error` (thiserror enum with `Io`, `InvalidInput(String)`, `Media(String)`, `Cancelled`, `Unsupported(String)`); `rs_core::Result<T>`; `rs_core::time::Ns(i64)` (nanoseconds newtype, `Ord`, `Add`, `Sub`, `as_secs_f64()`).

- [ ] **Step 1:** Write `deny.toml`: allow `GPL-3.0-or-later`, `LGPL-2.1-or-later`, `LGPL-3.0-or-later`, `MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `MPL-2.0`, `Unicode-3.0`, `Zlib`, `WTFPL`, `CC0-1.0`; deny everything else (including `GPL-2.0-only`).
- [ ] **Step 2:** Add `ffmpeg-next`, `whisper-rs`, `rusqlite` (`bundled`) to their crates and build. Run: `cargo build --workspace`. Expected: success, which proves FFmpeg 9.1 and whisper.cpp link.
- [ ] **Step 3:** Run: `cargo fmt --check && cargo clippy --workspace -- -D warnings && cargo deny check licenses`. Expected: all pass. A licence failure is fixed by replacing the crate, never by widening the allow list without an ADR.
- [ ] **Step 4:** Commit `chore: workspace skeleton with licence and lint gates`.

### Task 2: Deterministic test fixtures and analysers (`rs-testkit`)

**Files:**
- Create: `crates/rs-testkit/src/fixtures.rs`, `crates/rs-testkit/src/analyze.rs`, `crates/rs-testkit/tests/roundtrip.rs`

**Interfaces:**
- Produces:
  - `pub struct FixtureSpec { pub duration_s: f64, pub fps: (u32,u32), pub width: u32, pub height: u32, pub audio: Option<AudioFixture> }`
  - `pub struct AudioFixture { pub sample_rate: u32, pub channels: u16, pub tone_hz: f32, pub beep_every_s: f64, pub beep_len_ms: u32 }`
  - `pub fn source_video(path: &Path, spec: &FixtureSpec) -> Result<()>` — every frame carries its frame index as a 32-bit black/white block barcode in the top band (8×4 blocks, robust to H.264 at CRF 23 and to downscale to 25 %). Audio is a tone beep starting exactly at each `beep_every_s`.
  - `pub fn frame_indices(path: &Path, region: Rect) -> Result<Vec<(f64 /*pts s*/, u32 /*index*/)>>`, where `Rect { x, y, w, h }` is in output pixels (lets PiP regions be read).
  - `pub fn beep_onsets(path: &Path, audio_stream: usize, tone_hz: f32) -> Result<Vec<f64>>` (Goertzel per 5 ms window, onset = first window above −30 dBFS).
  - `pub fn band_energy_db(path: &Path, audio_stream: usize, hz: f32) -> Result<f64>`.

- [ ] **Step 1: Write failing tests.** `barcode_roundtrip`: a 5 s 30 fps 640×360 fixture gives `frame_indices` = `0..150` in order, each pts within 1 ms of `i/30`. `beep_roundtrip`: a 48 kHz 440 Hz beep every 1.0 s gives onsets within 5 ms of `[0,1,2,3,4]`. `barcode_survives_downscale`: read back a 25 % scaled copy.
- [ ] **Step 2:** Run `cargo test -p rs-testkit`. Expected: FAIL (functions missing).
- [ ] **Step 3:** Implement fixture generation with an in-process libavfilter graph (`color` + generated frames + `sine` with `volume` enable expressions) and the x264 encoder.
- [ ] **Step 4:** Run `cargo test -p rs-testkit`. Expected: PASS, 3 tests.
- [ ] **Step 5:** Commit `test: deterministic barcode/beep fixtures and analysers`.

### Task 3: Media inspection (`rs-media::probe`)

**Files:**
- Create: `crates/rs-media/src/probe.rs`, `crates/rs-media/src/source.rs`, `crates/rs-media/tests/probe.rs`

**Interfaces:**
- Produces:
  - `pub enum MediaSource { File(PathBuf), Url(Url) }` and `pub fn MediaSource::parse(s: &str, allow_remote: bool) -> Result<MediaSource>`. Only `http`/`https`, and only with `allow_remote`. `file:`, `data:`, `concat:`, `pipe:` and every other FFmpeg protocol are rejected. Input is opened with the protocol whitelist `file,http,https,tcp,tls`.
  - `pub struct MediaInfo { pub container: String, pub duration: Option<Ns>, pub streams: Vec<StreamInfo> }`
  - `pub struct StreamInfo { pub index: usize, pub kind: StreamKind, pub codec: String, pub width: Option<u32>, pub height: Option<u32>, pub fps: Option<(u32,u32)>, pub sample_rate: Option<u32>, pub channels: Option<u16>, pub language: Option<String>, pub title: Option<String>, pub default: bool }`
  - `pub fn probe(src: &MediaSource) -> Result<MediaInfo>`

- [ ] **Step 1: Failing tests.** `probe_fixture` (2 streams, 640×360, 30/1, 48000, 2). `probe_truncated_file` (first 10 KiB of a fixture → `Err(Error::Media(_))`, no panic). `probe_not_media` (a text file → `Err`). `probe_weird_path` (a file named `-x ñ space.mp4` is probed). `reject_protocols` (`concat:a|b`, `file:/etc/passwd`, `http://x` without the flag → `Err(InvalidInput)`).
- [ ] **Step 2:** Run `cargo test -p rs-media`. Expected: FAIL.
- [ ] **Step 3:** Implement with `ffmpeg_next::format::input_with_dictionary` plus `protocol_whitelist`.
- [ ] **Step 4:** Run `cargo test -p rs-media`. Expected: PASS, 5 tests.
- [ ] **Step 5:** Commit `feat(media): safe probing of local and remote sources`.

### Task 4: Session journal and composite timeline (`rs-session`) — critical path

**Files:**
- Create: `crates/rs-session/src/journal.rs`, `crates/rs-session/src/timeline.rs`, `crates/rs-session/src/clock.rs`, `crates/rs-session/tests/timeline.rs`

**Interfaces:**
- Produces:
  - `pub enum Event { SessionStart, Play { src: Ns }, Pause { src: Ns }, Seek { from: Ns, to: Ns }, Rate { rate: f64 }, SessionPause, SessionResume, Stop }`
  - `pub struct Entry { pub t: Ns /* session monotonic clock */, pub ev: Event }`. JSONL serialisation: `{"t":123,"ev":{"Play":{"src":0}}}`.
  - `pub struct JournalWriter` with `create(path) -> Result<Self>` and `append(&mut self, e: &Entry) -> Result<()>`, which writes one line and calls `sync_data` for each entry.
  - `pub fn read_journal(path) -> Result<Vec<Entry>>`. It ignores a truncated final line and rejects non-monotonic `t`.
  - `pub trait Clock: Send + Sync { fn now(&self) -> Ns; }` with `MonotonicClock` and `VirtualClock { fn advance(&self, d: Ns) }`.
  - `pub enum SegKind { Play { src_start: Ns, rate: f64 }, Freeze { src_pos: Ns } }`
  - `pub struct Segment { pub out_start: Ns, pub out_end: Ns, pub session_start: Ns, pub kind: SegKind }`. Output time excludes session-paused intervals.
  - `pub struct CompositeTimeline { pub segments: Vec<Segment>, pub duration: Ns }`
  - `pub fn reconstruct(entries: &[Entry], source_duration: Ns) -> Result<CompositeTimeline>`
  - `pub fn session_to_output(tl: &CompositeTimeline, t: Ns) -> Option<Ns>` (None inside a session pause)

- [ ] **Step 1: Failing tests** (all values in ms on a virtual clock):
  - `continuous`: start 0, play src 0 at 0, stop at 10 000 → one `Play{src_start:0, rate:1}` segment covering 0–10 000.
  - `pause_for_commentary`: play at 0, pause at 4 000 (src 4 000), play at 7 000 → `Play 0–4000`, `Freeze{4000} 4000–7000`, `Play{src_start:4000} 7000–…`; duration equals session length.
  - `seek_back_repeats_scene`: seek at 6 000 from 6 000 to 2 000 → next segment `Play{src_start:2000}`.
  - `rate_change`: rate 2.0 at 3 000 → segment `Play{src_start:3000, rate:2.0}`; at out 5 000 the source position is 7 000.
  - `session_pause_removed`: SessionPause 3 000, SessionResume 5 000, stop 8 000 → duration 6 000; `session_to_output(4000) == None`; `session_to_output(6000) == Some(4000)`.
  - `seek_past_end_clamped`: seeking to beyond source duration → `Freeze{src_pos: duration − 1 frame}`.
  - `play_never_pressed`: only start and stop → a single `Freeze{0}` (Review Focus 4).
  - `truncated_journal_line_ignored` and `nonmonotonic_rejected`.
- [ ] **Step 2:** Run `cargo test -p rs-session`. Expected: FAIL.
- [ ] **Step 3:** Implement `reconstruct` as a single pass over the events with a state machine (state: playing or paused, current src position, rate, session-paused flag). Source position while playing = `src_start + (t − seg_start) × rate`.
- [ ] **Step 4:** Run `cargo test -p rs-session`. Expected: PASS, 9 tests.
- [ ] **Step 5:** Commit `feat(session): event journal and deterministic composite timeline`.

### Task 5: Simulated recording session (proves playback + capture + journal together)

**Files:**
- Create: `crates/rs-session/src/capture.rs` (traits), `crates/rs-session/src/sim.rs`, `crates/rs-session/src/recorder.rs`, `crates/rs-session/tests/record_sim.rs`
- Create: `fixtures/scripts/pause-seek-rate.json` (scripted user actions)

**Interfaces:**
- Consumes: `Clock`, `JournalWriter` (Task 4), `testkit` fixtures (Task 2).
- Produces:
  - `pub trait VideoCapture { fn next_frame(&mut self) -> Result<Option<CapturedFrame>>; }` and `pub trait AudioCapture { fn next_chunk(&mut self) -> Result<Option<CapturedAudio>>; }`. `CapturedFrame { t: Ns, frame: ffmpeg_next::frame::Video }`, `CapturedAudio { t: Ns, frame: ffmpeg_next::frame::Audio }`. These are timestamped by the session clock at capture.
  - `SimCamera` (barcode = session frame index), `SimMic` (1 kHz beep at each whole session second), `SimPlayer` (decodes the source and follows the scripted actions; journals Play/Pause/Seek/Rate).
  - `pub struct SessionDir { pub root: PathBuf }`, laid out as `camera.mkv` (H.264), `mic.mkv` (FLAC 48 kHz), `journal.jsonl`, `session.json` (`{version:1, source, source_sha256, camera_start: Ns, mic_start: Ns, created_utc}`).
  - `pub fn record(script: &Script, source: &MediaSource, dir: &Path, clock: Arc<dyn Clock>, cam: Box<dyn VideoCapture>, mic: Box<dyn AudioCapture>) -> Result<SessionDir>`, with bounded channels (capacity 8 frames / 32 audio chunks) between capture threads and the writers.

- [ ] **Step 1: Failing tests.** `records_scripted_session` (60 s virtual session: play, pause at 10 s for 5 s, seek back 3 s, rate 1.5 at 30 s, SessionPause 40–45 s → all four files exist; journal events match the script). `capture_streams_are_continuous` (camera.mkv barcode indices are gap-free; mic beeps every 1 s ± 5 ms). `recoverable_after_kill` (truncate camera.mkv to 70 % → `probe` succeeds and frames decode up to the cut).
- [ ] **Step 2:** Run `cargo test -p rs-session --test record_sim`. Expected: FAIL.
- [ ] **Step 3:** Implement. Matroska with `cluster_time_limit` 1 s so a truncated file stays readable.
- [ ] **Step 4:** Run the same. Expected: PASS, 3 tests.
- [ ] **Step 5:** Write `docs/adr/0002-journal-and-timeline.md` (why the journal and not duration matching) and `docs/adr/0003-capture-containers.md`. Commit `feat(session): simulated recording session with recoverable captures`.

## Phase 1 (headless) — Audio, export, transcription, subtitles, project, CLI

### Task 6: Audio DSP — VAD, ducking, loudness (`rs-audio`)

**Files:**
- Create: `crates/rs-audio/src/vad.rs`, `crates/rs-audio/src/duck.rs`, `crates/rs-audio/src/loudness.rs`, `crates/rs-audio/tests/dsp.rs`

**Interfaces:**
- Produces:
  - `pub fn detect_voice(samples: &[f32], sr: u32, p: &VadParams) -> Vec<Range<usize>>` with `VadParams { threshold_db: f32 /* -45 */, min_speech_ms: u32 /* 200 */, hangover_ms: u32 /* 300 */ }` (energy + 300–3400 Hz band ratio; Plan 2 may swap in Silero).
  - `pub struct DuckParams { pub attenuation_db: f32 /*15.0, valid 12..=18 by default UI range but any >=0 accepted*/, pub attack_ms: f32 /*80*/, pub release_ms: f32 /*600*/ }`
  - `pub fn duck_gain(voice: &[Range<usize>], len: usize, sr: u32, p: &DuckParams) -> Vec<f32>`, using a one-pole smoothed gain in dB.
  - `pub struct LoudnessTarget { pub lufs: f64 /* -16.0 */, pub true_peak_dbtp: f64 /* -1.0 */ }` and `pub fn normalize(interleaved: &mut [f32], ch: u16, sr: u32, t: &LoudnessTarget) -> Result<LoudnessReport>`. Gain to target, then a lookahead true-peak limiter (4× oversampled peak detection).

- [ ] **Step 1: Failing tests.** `ducks_during_speech` (background 440 Hz at −20 dBFS, speech-band noise bursts 2–4 s → background gain at 3 s = −15 ± 0.5 dB, at 1 s = 0 dB). `smooth_transitions` (no gain change > 1.5 dB within any 10 ms). `restores_after_speech` (gain back within 0.5 dB of 0 by 4 s + 3 × release). `silence_never_ducks`. `normalize_hits_target` (integrated −16 ± 0.5 LU via `ebur128`, true peak ≤ −1.0 dBTP).
- [ ] **Step 2:** Run `cargo test -p rs-audio`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the same. Expected: PASS, 5 tests.
- [ ] **Step 5:** Commit `feat(audio): VAD, sidechain ducking and loudness normalisation`.

### Task 7: Three audio tracks from the timeline (`rs-export::audio`)

**Files:**
- Create: `crates/rs-export/src/audio.rs`, `crates/rs-export/tests/audio_tracks.rs`

**Interfaces:**
- Consumes: `CompositeTimeline`, `session_to_output` (Task 4), `SessionDir` (Task 5), `rs-audio` (Task 6).
- Produces:
  - `pub struct MixSettings { pub duck: DuckParams, pub loudness: LoudnessTarget, pub commentary_gain_db: f32, pub original_gain_db: f32 }` (Default = spec values).
  - `pub struct AudioTracks { pub original: PathBuf, pub commentary: PathBuf, pub mixed: PathBuf }` (temporary 48 kHz float WAV-in-MKV files in the export temp dir).
  - `pub fn render_tracks(tl: &CompositeTimeline, session: &SessionDir, s: &MixSettings, tmp: &Path, cancel: &CancelToken) -> Result<AudioTracks>`. Streams in 1 s blocks with bounded memory. Original: `Play` segments decode source audio from `src_start`, `atempo` for rate ≠ 1, resample to 48 kHz; `Freeze` = silence. Commentary: mic mapped through `camera/mic_start` offsets and `session_to_output`. Mixed: commentary + ducked original, normalized, stereo.
  - `pub struct CancelToken(Arc<AtomicBool>)` (in `rs-core`).

- [ ] **Step 1: Failing tests** on the Task 5 scripted session (source tone 440 Hz, mic 1 kHz):
  - `original_has_no_commentary`: track 1 band energy at 1 kHz < −60 dBFS.
  - `commentary_has_no_original`: track 2 at 440 Hz < −60 dBFS.
  - `original_silent_during_freeze`: track 1 RMS in 10–15 s < −70 dBFS.
  - `beeps_land_on_output_time`: track 2 beep onsets equal `session_to_output(k s)` ± 20 ms, with none in the session pause.
  - `mixed_ducks_original`: track 3 440 Hz level during beeps ≥ 12 dB lower than between them.
  - `channel_layouts` (Review Focus 3): mono and 5.1 fixtures → track 1 keeps 1 and 6 channels; tracks 2 and 3 are 2 channels.
- [ ] **Step 2:** Run `cargo test -p rs-export --test audio_tracks`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the same. Expected: PASS, 6 tests.
- [ ] **Step 5:** Commit `feat(export): render original, commentary and mixed tracks from the timeline`.

### Task 8: Video rendering — `reaction.mp4` and `combined.mp4` with PiP

**Files:**
- Create: `crates/rs-export/src/layout.rs`, `crates/rs-export/src/video.rs`, `crates/rs-export/src/mux.rs`, `crates/rs-export/tests/export.rs`, `crates/rs-export/tests/ffprobe_check.rs`

**Interfaces:**
- Consumes: Tasks 4, 5, 7; `Subtitles` from Task 10 is optional here (a `None` path until Task 10 lands, then wired in Task 12).
- Produces:
  - `pub enum Corner { TopLeft, TopRight, BottomLeft, BottomRight }`
  - `pub enum Layout { Pip { pos: PipPos, width_frac: f32 /*0.25*/, margin_px: u32 /*24*/, opacity: f32 /*1.0*/ }, SideBySide, ReactionOnly, OriginalOnly }` with `PipPos = Corner(Corner) | Custom { x_frac: f32, y_frac: f32 }`. Plan 1 implements `Pip` (rectangular) and `OriginalOnly`/`ReactionOnly`. Circle, rounded corners, borders, shadow, crop/zoom and side-by-side go to Plan 2 and are listed there.
  - `pub struct ExportSettings { pub container: Container /* Mp4|Mkv */, pub crf: u8 /*20*/, pub preset: String /*"medium"*/, pub max_height: Option<u32>, pub layout: Layout, pub mix: MixSettings }`
  - `pub fn export_reaction(session: &SessionDir, tl: &CompositeTimeline, subs: Option<&Path>, s: &ExportSettings, out: &Path, cancel: &CancelToken) -> Result<ExportReport>`. Camera video + commentary track. Output time follows the timeline (session pauses removed).
  - `pub fn export_combined(... same args ...) -> Result<ExportReport>`. Source frames per segment (Freeze = repeat the frame at `src_pos`; rate = pick the frame at `src_start + Δ×rate`), camera overlay through a libavfilter `scale`+`overlay` graph, 3 audio tracks with titles/language/disposition, `mov_text` subtitles (MP4) or `subrip` (MKV).
  - `pub struct ExportReport { pub reencoded: bool, pub downscaled_from: Option<(u32,u32)>, pub warnings: Vec<String> }` (§13: tell users about re-encoding or downscaling).
  - Both write to `out.tmp-<uuid>` and rename on success; on cancel or error the temp file is deleted.

- [ ] **Step 1: Failing tests:**
  - `combined_has_three_tracks` (ffprobe JSON: exactly 3 audio streams with titles `Original Audio`, `Commentary`, `Commentary + Original`; `disposition.default` = 0,0,1; language `und`).
  - `sync_under_40ms` (scripted session: for each mic beep onset in track 2, the camera barcode in the PiP region at that time maps to the same session frame ± 1 frame, and the source barcode follows `reconstruct` ± 1 frame; max audio/video offset < 40 ms).
  - `no_upscale` (480p source + 720p camera → combined is 854×480; reaction keeps the camera size).
  - `source_untouched` (source SHA-256 is identical before and after).
  - `cancel_leaves_no_output` (cancel at 50 % → `Err(Cancelled)`, no `combined.mp4`, no temp files).
  - `no_audio_source` (Review Focus 1: track 1 present and all zero).
  - `mixed_rates_in_sync` (Review Focus 2: 30000/1001 fps + 44.1 kHz source → sync < 40 ms; all tracks 48 kHz).
  - `tiny_and_never_played` (Review Focus 4: a 0.8 s session and a play-never-pressed session both export and probe valid).
  - `reaction_has_one_commentary_track`.
- [ ] **Step 2:** Run `cargo test -p rs-export --test export`. Expected: FAIL.
- [ ] **Step 3:** Implement. Video frames stay in `ffmpeg_next::frame::Video` buffers end to end, with no intermediate copies beyond the filter graph.
- [ ] **Step 4:** Run the same. Expected: PASS, 9 tests.
- [ ] **Step 5:** Commit `feat(export): reaction and PiP composite export with three audio tracks`. **Milestone A: Phase 0 risks retired (multi-track MP4 + sync proven).** Update `docs/plan/STATUS.md` with the actual test output.

### Task 9: Local transcription (`rs-transcribe`)

**Files:**
- Create: `crates/rs-transcribe/src/models.rs`, `crates/rs-transcribe/src/run.rs`, `crates/rs-transcribe/models.toml` (catalog), `crates/rs-transcribe/tests/transcribe.rs`

**Interfaces:**
- Produces:
  - `models.toml` entries `{ name, url, sha256, size_bytes, licence, multilingual }` for `tiny`, `base`, `small` and their `.en` variants. URL, SHA-256 and size are copied from the upstream Hugging Face repository metadata at implementation time and cited in the commit message. Never invent them.
  - `pub fn ensure_model(name: &str, dir: &Path, allow_download: bool) -> Result<PathBuf>`. Downloads to a temp file, verifies SHA-256, renames; on mismatch deletes the file and returns `Err(Media("checksum"))`.
  - `pub struct TranscribeOpts { pub model: PathBuf, pub language: Option<String> /* None = auto */, pub threads: u32, pub word_timestamps: bool }`
  - `pub struct Transcript { pub language: String, pub segments: Vec<TSegment> }` and `pub struct TSegment { pub start: Ns, pub end: Ns, pub text: String, pub confidence: f32, pub words: Vec<TWord> }` (times on the **session** clock).
  - `pub fn transcribe(mic_mkv: &Path, o: &TranscribeOpts, cancel: &CancelToken, progress: &dyn Fn(f32)) -> Result<Transcript>`. Decodes and resamples to 16 kHz mono, runs VAD first (Task 6) and transcribes only voiced spans; segments with `no_speech_prob > 0.6` or average log-prob < −1.0 are dropped.

- [ ] **Step 1: Failing tests** (fixture: `espeak-ng -w` the sentence "this is a reaction studio test" placed at 5 s in 20 s of silence, made at test time):
  - `transcribes_speech`: text contains `reaction` and `test`; first segment start within 5.0 ± 0.5 s.
  - `silence_gives_nothing`: 30 s silence → 0 segments.
  - `checksum_mismatch_rejected`: a corrupted model file → `Err`, file removed.
  - `offline_after_install`: `ensure_model(.., allow_download=false)` on an installed model makes no network call.
- [ ] **Step 2:** Run `cargo test -p rs-transcribe`. Expected: FAIL.
- [ ] **Step 3:** Implement with `whisper-rs` 0.16 (`FullParams` greedy, `set_token_timestamps` when word timestamps are on).
- [ ] **Step 4:** Run the same. Expected: PASS, 4 tests (model `base` cached in `~/.cache/reactionstudio/models` inside the environment, never committed).
- [ ] **Step 5:** Commit `feat(transcribe): offline whisper transcription with verified model downloads`.

### Task 10: Subtitles (`rs-subtitles`)

**Files:**
- Create: `crates/rs-subtitles/src/lib.rs`, `crates/rs-subtitles/src/format.rs`, `crates/rs-subtitles/tests/subtitles.rs`, `crates/rs-subtitles/tests/golden/*.srt|*.vtt`

**Interfaces:**
- Consumes: `Transcript` (Task 9), `CompositeTimeline` + `session_to_output` (Task 4).
- Produces:
  - `pub struct Cue { pub start: Ns, pub end: Ns, pub text: String }`
  - `pub struct CueRules { pub max_chars_per_line: usize /*42*/, pub max_lines: usize /*2*/, pub min_dur: Ns /*1 s*/, pub max_dur: Ns /*7 s*/ }`
  - `pub fn cues_from_transcript(t: &Transcript, r: &CueRules) -> Vec<Cue>` (session time)
  - `pub fn map_to_output(cues: &[Cue], tl: &CompositeTimeline) -> Vec<Cue>`. Clips cues that cross a session pause and drops cues entirely inside one.
  - `pub fn to_srt(cues: &[Cue]) -> String`, `pub fn to_vtt(cues: &[Cue]) -> String`

- [ ] **Step 1: Failing tests.** `srt_golden`, `vtt_golden` (byte-exact golden files, `HH:MM:SS,mmm` and `HH:MM:SS.mmm`), `line_wrapping` (an 80-char segment → 2 lines ≤ 42), `long_segment_split` (12 s → two cues ≤ 7 s), `mapping_across_session_pause` (a cue at session 6 s with a pause 3–5 s → output 4 s).
- [ ] **Step 2:** Run `cargo test -p rs-subtitles`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the same. Expected: PASS, 5 tests.
- [ ] **Step 5:** Commit `feat(subtitles): SRT/WebVTT generation mapped to output timelines`.

### Task 11: Project format and store (`rs-project`)

**Files:**
- Create: `crates/rs-project/src/format.rs`, `crates/rs-project/src/store.rs`, `crates/rs-project/src/atomic.rs`, `crates/rs-project/tests/project.rs`, `docs/project-format.md`

**Interfaces:**
- Produces:
  - Project directory: `project.json`, `sessions/<uuid>/` (SessionDir), `transcripts/<session>.json`, `subtitles/`, `exports/`.
  - `pub struct Project { pub version: u32 /* 1 */, pub id: Uuid, pub name: String, pub source: SourceRef, pub sessions: Vec<Uuid>, pub layout: Layout, pub mix: MixSettings, pub export: ExportSettings }` and `pub struct SourceRef { pub location: String, pub sha256: String, pub size: u64 }`
  - `pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()>` (temp in the same dir, `sync_all`, rename, fsync the dir)
  - `pub fn load(dir: &Path) -> Result<Project>` and `pub fn save(dir: &Path, p: &Project) -> Result<()>`
  - `pub fn validate(dir: &Path) -> Result<Vec<Issue>>` checks: the source exists and its hash matches, sessions are readable, there are no relative paths escaping the project dir and no absolute paths except `source.location`.
  - `pub struct Index` (SQLite at `$XDG_DATA_HOME/reactionstudio/index.sqlite`: table `projects(id TEXT PK, name, path, updated_utc)`)

- [ ] **Step 1: Failing tests.** `roundtrip`, `atomic_write_survives_crash` (simulate failure before rename → old file intact), `rejects_traversal` (Review Focus 5: a session path `../../etc` → validation issue), `rerender_with_new_layout` (change PiP corner on a saved project → `export_combined` succeeds without touching `sessions/`; PiP barcode found in the new corner), `unknown_future_version_rejected` (version 2 → clear error).
- [ ] **Step 2:** Run `cargo test -p rs-project`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the same. Expected: PASS, 5 tests.
- [ ] **Step 5:** Commit `feat(project): versioned project format, atomic saves, index`.

### Task 12: CLI (`reactionstudio`)

**Files:**
- Create: `crates/rs-cli/src/main.rs`, `crates/rs-cli/src/cmd/*.rs`, `crates/rs-cli/tests/cli.rs`, `docs/cli.md`

**Interfaces:**
- Consumes: everything above.
- Produces commands (§17). `--json` gives machine-readable output on stdout and errors as `{"error":{"code","message"}}` on stderr:
  - `media inspect <src> [--allow-remote]`
  - `project create <dir> --source <src> --name <n>` / `project validate <dir>`
  - `session record <project> --simulate <script.json>` (Plan 2 adds real devices)
  - `transcribe <project> [--session id] [--model base] [--language auto|xx] [--download-model]`
  - `subtitles export <project> --format srt|vtt --timeline reaction|combined -o <file>`
  - `audio mix <project> -o <dir>` (writes the three tracks as `.m4a`)
  - `render <project> [--layout ...] [--corner br] [--size 0.25]` → `exports/reaction.mp4` and `exports/combined.mp4`
  - `export <project> --asset mic|camera|transcript|srt|vtt|timeline -o <path>`
  - `diagnostics` (FFmpeg build config, encoders, CPU, memory, disk free)
  - Exit codes: 0 ok, 2 usage, 3 invalid input, 4 processing error, 5 cancelled (SIGINT).

- [ ] **Step 1: Failing tests** (`assert_cmd`): `end_to_end` (create → record --simulate → transcribe → render → both MP4s exist, `combined.mp4` passes the ffprobe check from Task 8, subtitles stream present), `json_errors` (missing source → exit 3 and parseable JSON error), `sigint_render` (exit 5, no `combined.mp4`), `diagnostics_reports_gpl_x264`.
- [ ] **Step 2:** Run `cargo test -p rs-cli`. Expected: FAIL.
- [ ] **Step 3:** Implement with clap derive. Install a SIGINT handler that sets the `CancelToken`.
- [ ] **Step 4:** Run `cargo test --workspace`. Expected: all tests PASS (record the count).
- [ ] **Step 5:** Commit `feat(cli): headless reactionstudio CLI`.

### Task 13: Benchmarks, memory bound, status report, review

**Files:**
- Create: `crates/rs-cli/benches/` (or `reactionstudio benchmark` subcommand), `docs/benchmarks/lab-linux-2026-12.md`
- Modify: `docs/plan/STATUS.md`, `PLATFORM_SUPPORT.md` (new: Linux x86-64 headless = "implemented, lab-tested, simulated devices only")

- [ ] **Step 1:** `reactionstudio benchmark` renders 2 min and 10 min 1080p30 fixture sessions and reports wall time, real-time factor and peak RSS (`/proc/self/status` VmHWM).
- [ ] **Step 2:** Run on the lab environment (4 vCPU). Expected: peak RSS at 10 min ≤ 1.2 × peak RSS at 2 min (bounded memory). Record the actual numbers. Do not invent targets for speed; just report them.
- [ ] **Step 3:** `cargo deny check` (licences + advisories) and `cargo audit` equivalent; record findings in STATUS.md.
- [ ] **Step 4:** Whole-branch review by a fresh reviewer (superpowers:requesting-code-review); fix findings.
- [ ] **Step 5:** Commit `docs: benchmarks and status for Plan 1`. **Milestone B: headless engine complete.**

---

## What comes after this plan (separate plans, written when Plan 1 is done)

- **Plan 2 — Live capture and desktop app (Linux + Windows):** real camera (V4L2/PipeWire; Media Foundation), real mic (cpal: PipeWire/ALSA, WASAPI), echo cancellation (`webrtc-audio-processing`, playback signal as reference), on-screen playback through a GPU surface (no frames over IPC), Tauri 2 UI (load, preview, record, PiP editor, export, en/es/ca/fr strings), remaining PiP styles, Windows x64 and ARM64 builds in the lab Windows VM. Ends with a **short hardware test session on linux-laptop and winarm-laptop** (asked for first).
- **Plan 3 — Project features and reliability:** subtitle editor, crash recovery UI, hardware encoder probing (NVENC/VA-API/MF), disk-space and device-loss handling, 2-hour soak test.
- **Plan 4 — macOS/Android/iOS, packaging, CI, docs, licence inventory/SBOM, publication.**
