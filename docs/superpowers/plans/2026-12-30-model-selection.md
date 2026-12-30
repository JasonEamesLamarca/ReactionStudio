# Model Selection and Installation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** ReactionStudio measures each computer, recommends a Whisper model, offers `auto`, and installs, lists and removes models from the CLI and from Settings.

**Architecture:** `rs-transcribe` gains `bench` (measure the engine, pure recommendation rule, cache) and model management in `models`. `rs-cli` gains a `models` command group and `--model auto`. The desktop app gains three commands and a Settings section. No audio asset: the encoder and decoder are timed directly.

**Tech Stack:** Rust (whisper-rs 0.16: `WhisperState::pcm_to_mel`, `encode`, `decode`), clap, Tauri commands, Svelte 5, Playwright.

**Spec:** `docs/superpowers/specs/2026-12-30-model-selection-design.md`

## Global Constraints

- Rule: most accurate model with speed factor ≥ target (default `2.0`) whose `ram_bytes` ≤ available memory − 1 GiB; none qualifies → `tiny`. Unknown memory counts as fitting.
- Estimates are always marked (`measured: false`); never shown as measurements.
- No measurement while a session is recording (app).
- `auto` in the app downloads only when `model_download` is on. `models install` and the Install button are consent for that one model.
- Default model stays `base`. Catalogue gets no new models.
- No media files in the repo. Source files given to `--from` are never modified.
- Every model file is verified by size + SHA-256 before it is installed or used.
- Build and test only in the lab (`rs-dev`, `rs-win`). Branch `portable-whisper-cpu`, push after each task.
- UI strings in en, es, ca, fr.

## Review Focus

1. A stale cache after the app or the thread count changes → the cache entry is ignored (Task 2 test `cache_ignores_other_version_or_threads`).
2. `--from` pointing at a wrong or truncated file → refused, nothing installed, source untouched (Task 3 test `install_from_rejects_wrong_file`).
3. `auto` with nothing installed and downloads off → clear error naming the fix, not a crash (Task 4 test `auto_without_models_explains`).
4. `speed.json` unreadable or half-written → treated as empty, rewritten atomically (Task 2 test `corrupt_cache_is_empty`).
5. Removing the model that Settings currently names → transcription reports `model_missing` as today (Task 5 test `remove_then_transcribe_is_model_missing`).

---

### Task 1: Measure the engine and calibrate

**Files:** Create `crates/rs-transcribe/src/bench.rs`, `crates/rs-transcribe/tests/bench.rs`; modify `crates/rs-transcribe/src/lib.rs`, `models.rs`, `models.toml`, `run.rs`.

**Interfaces — produces:**
- `models::default_threads() -> u32` (available parallelism, max 8, fallback 4); `run.rs` callers in CLI and app switch to it in Tasks 4 and 5.
- `ModelEntry` gains `rank: u8` (tiny 1, base 2, small 3), `ram_bytes: u64`, `relative_cost: f64` (tiny = 1.0).
- `bench::Speed { encode_s: f64, decode_step_s: f64, load_s: f64, speed: f64 }` (serde).
- `bench::TOKENS_PER_WINDOW: f64`, `bench::speed_factor(encode_s, decode_step_s) -> f64` = `30.0 / (encode_s + TOKENS_PER_WINDOW * decode_step_s)`.
- `bench::measure(model: &Path, threads: u32, cancel: &CancelToken) -> Result<Speed>`: load the context, 30 s of zeros → `pcm_to_mel`, time one `encode(0, threads)` (after one untimed warm-up encode only if the first is >20 % slower in the lab; record which), then `decode` `[token_sot]` at `n_past` 0 followed by 32 single-token steps with rising `n_past`, timed; `cancel.check()` between stages.

- [ ] Step 1: test `speed_factor_formula` (`speed_factor(10.0, 0.05)` with the constant = `30/(10+TOKENS*0.05)`), and `measures_tiny` (uses `ensure_model("tiny", default dir, true)`; asserts `encode_s > 0`, `decode_step_s > 0`, `speed > 0.2`, a cancelled token gives `Error::Cancelled`). Run: fails to compile.
- [ ] Step 2: implement; tests pass.
- [ ] Step 3: calibrate in the lab. For tiny, base, small: `measure` (3 runs) and real `transcribe` of the 60 s speech file in `/work/scratch` (2 runs). Set `TOKENS_PER_WINDOW` so predicted time is within ±25 % of real for all three; set `relative_cost` from the measured speeds and `ram_bytes` from peak RSS (rounded up to 50 MB). Record the table in `docs/plan/STATUS.md`. If no constant reaches ±25 %, stop and report (design assumption failed).
- [ ] Step 4: commit, push.

### Task 2: The rule and the cache

**Files:** modify `bench.rs`; tests in `bench.rs` unit module.

**Interfaces — produces:**
- `bench::ModelSpeed { name: String, installed: bool, speed: Option<f64>, measured: bool, fits_memory: bool, meets_target: bool }`
- `bench::Recommendation { recommended: String, reason: String, target_speed: f64, threads: u32, memory_available: Option<u64>, models: Vec<ModelSpeed> }` (serde).
- `bench::Inputs { catalog: Vec<ModelEntry>, installed: Vec<String>, measured: BTreeMap<String, f64>, memory_available: Option<u64>, target_speed: f64, threads: u32, english: bool, installed_only: bool }`
- `bench::recommend(i: &Inputs) -> Recommendation` — pure. Estimate for an unmeasured model = speed of the measured model with the nearest `rank` × its `relative_cost` ÷ own `relative_cost`. Considers multilingual models unless `english` (then `.en`). `installed_only` restricts candidates to installed models (for `auto` without download); no candidate → `recommended` is empty and `reason` says so.
- `bench::Cache` at `<dir>/speed.json`: `load(dir) -> Cache`, `get(&self, m: &ModelEntry, threads) -> Option<Speed>`, `put(&mut self, m, threads, Speed)`, `save(&self, dir) -> Result<()>` (atomic: temp file + rename). Entry key: name, sha256, threads, `CARGO_PKG_VERSION`.
- `bench::survey(dir: &Path, target: f64, english: bool, installed_only: bool, refresh: bool, measure_missing: bool, cancel) -> Result<Recommendation>`: measures installed models not in the cache (all installed when `refresh`; none when `!measure_missing`), saves, calls `recommend` with `rs_core::sys::memory()`.

- [ ] Step 1: tests — `picks_most_accurate_meeting_target` (speeds tiny 9, base 4.1, small 1.3 → `base`); `falls_back_to_tiny` (all < 2 → `tiny`, reason contains "slower"); `memory_excludes` (small fast but available 1.2 GiB → not small); `unknown_memory_fits`; `estimates_marked` (only tiny measured → base, small `measured == false` with speeds from `relative_cost`); `english_picks_en`; `installed_only_none` (nothing installed → empty); `cache_ignores_other_version_or_threads`; `corrupt_cache_is_empty`. Run: fail.
- [ ] Step 2: implement; pass. Commit, push.

### Task 3: Model management

**Files:** modify `crates/rs-transcribe/src/models.rs`; create `crates/rs-transcribe/tests/manage.rs`.

**Interfaces — produces:**
- `models::installed_names(dir: &Path) -> Vec<String>` (catalogue names whose file exists).
- `models::install_from(name: &str, from: &Path, dir: &Path) -> Result<PathBuf>`: `from` is a file, or a folder holding `ggml-<name>.bin`; copies to a `.part` file in `dir`, verifies, renames. Mismatch → `Error::Media("checksum mismatch …")`, nothing left in `dir`. Missing source → `InvalidInput`.
- `models::remove(name: &str, dir: &Path) -> Result<()>`: not installed → `InvalidInput`.
- Tests use a private catalogue entry through new `install_entry_from(m: &ModelEntry, from, dir)`.

- [ ] Step 1: tests `install_from_file_and_folder`, `install_from_rejects_wrong_file` (source bytes unchanged, `dir` empty afterwards), `remove_deletes_and_errors_when_absent`, `installed_names_lists`. Fail → implement → pass. Commit, push.

### Task 4: Command line

**Files:** modify `crates/rs-cli/src/main.rs`, `cmd/mod.rs`, `cmd/work.rs`, `cmd/diag.rs`; create `cmd/models.rs`; tests in `crates/rs-cli/tests/cli.rs`.

**Interfaces:** consumes Tasks 1–3. Produces the commands of the spec:
`models list | recommend [--min-speed F] [--english] [--refresh] | install [NAME]... [--recommended] [--from PATH] | remove NAME...`, each with `--models-dir DIR`; `transcribe --model auto` and `--models-dir`.
- `install` needs names or `--recommended` (not both, clap). `--recommended` with nothing installed installs `tiny`, measures, then installs the pick. With `--from` and `--recommended`, candidates are the models present in the folder.
- `transcribe --model auto`: `survey(installed_only = !download, …)`; empty → `InvalidInput("no Whisper model is installed; run 'reactionstudio models install --recommended'")`. JSON gains `"model"`.
- `diagnostics` uses `installed_names`.

- [ ] Step 1: tests (temporary `--models-dir`, no network): `models_list_json` (6 entries, none installed); `models_install_from_and_remove` (a fake catalogue is not available to the binary, so: install from a folder holding a real `ggml-tiny.bin` when the shared cache has it, else skip with a note; wrong file → exit 4); `auto_without_models_explains` (exit 3, message names `models install --recommended`); `recommend_json_shape` (with tiny installed from the cache: `recommended` non-empty, tiny `measured == true`, others `false`). Fail → implement → pass.
- [ ] Step 2: `end_to_end` keeps passing with `--model base`; add one `transcribe --model auto` call after it that reports `"model"`. Commit, push.

### Task 5: App backend

**Files:** modify `apps/desktop/src-tauri/src/commands/settings.rs`, `export.rs`, `lib.rs`; create `commands/models.rs`; tests in `apps/desktop/src-tauri/tests/commands.rs`.

**Interfaces — produces (Tauri commands):**
- `models_status() -> ModelsStatus { dir: PathBuf, recommendation: Recommendation, measured_any: bool }` — `survey(measure_missing = false)`; never measures.
- `models_measure() -> String` (job id) — `survey(refresh = true)`; `ApiError "busy"` while recording.
- `model_install(name: String) -> String` (job id) — `ensure_model_with(name, dir, true, cancel)`; unknown name → invalid.
- `settings`: `transcribe_model` accepts `auto`.
- `transcribe_start`: for `auto`, the missing-model pre-check passes when any model is installed or `model_download` is on; inside the job: `survey(installed_only = !model_download, measure_missing = true)`, then `ensure_model_with` the pick; empty pick → `model_missing`.

- [ ] Step 1: tests `settings_accept_auto`, `models_status_never_measures` (empty dir → `measured_any == false`, six models), `model_install_unknown_is_invalid`, `remove_then_transcribe_is_model_missing`. Fail → implement → pass. Commit, push.

### Task 6: Settings UI

**Files:** modify `apps/desktop/src/lib/api.ts`, `views/Settings.svelte`, `locales/{en,es,ca,fr}.json`, `tests/e2e/mock.ts`; create `tests/e2e/model-auto.spec.ts`.

- Model select: `auto` first, labelled `settings.modelAuto` ("Automatic").
- Below: `settings.modelRecommended` ("Recommended for this computer: {name} ({speed}× real time)"), `settings.modelEstimated` (" — estimated") when not measured, `settings.modelNotMeasured`; buttons `settings.modelMeasure` ("Measure"), `settings.modelInstall` ("Install {name}") shown when the recommended model is not installed. Both run as jobs; the status is re-read on `job://done`.

- [ ] Step 1: Playwright tests: choosing Automatic calls `settings_set` with `transcribe_model: "auto"`; the recommendation line shows the mocked `base` and `4.1`; Install calls `model_install` with `base` and disappears after `job://done`; with `auto`, stopping a recording calls `transcribe_start` with `model: "auto"`. Fail → implement → pass; unit tests (`i18n.test.ts` key parity) pass. Commit, push.

### Task 7: Documents, gates, test-pc

- [ ] Step 1: `README.md` (commands), `PLATFORM_SUPPORT.md` (how the model is chosen), `docs/plan/STATUS.md` (row with the calibration table and results).
- [ ] Step 2: Linux lab gates: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, Playwright, unit tests, packaging with its three checks.
- [ ] Step 3: Windows lab: `cargo test` for `rs-transcribe`, `rs-cli`, the app crate.
- [ ] Step 4: test-pc with the new `.deb`: `models list`, `models recommend --refresh --json`, `models install tiny --from <folder>` into a temporary `--models-dir`, a simulated session with the lab's speech file, `transcribe --model auto`; compare predicted and real time per model. Report PASS/FAIL per item.
