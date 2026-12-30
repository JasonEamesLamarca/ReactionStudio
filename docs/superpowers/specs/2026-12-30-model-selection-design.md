# Choosing and installing the Whisper model per computer — design

Date: 2026-12-30. Approved by the owner in conversation ("yes, that sounds right, run with it").
Spec: §11 "Provide model selection based on available hardware, memory and desired accuracy",
"Allow model downloads on demand", "Validate downloaded models using checksums".

## Intent

ReactionStudio works out by itself which Whisper model suits the computer it runs on, and makes
getting that model onto the machine a single step, with or without internet. Reason: on test-pc
(i7-3770) `small` took 47 s for an 8 s recording while `base` took 5 s; nobody should have to find
that out by hand, and the models were installed there with `curl`.

## Goals

- A measured recommendation per computer, available to scripts (`--json`) and to the app.
- `auto` as a model choice in `transcribe` and in the app's Settings.
- List, install (download or from local files) and remove models from the command line; install the
  recommended model from Settings.

## Non-goals

- No new models in the catalogue (`medium`, `large`, quantized): a strong machine tops out at `small`.
- No GPU acceleration, no change to the transcription itself.
- No change of default: existing and new installs stay on `base` until `auto` is chosen (owner).
- No bundled audio (project rule: no media in the repo).

## Anti-goals

- A recommendation that is a guess presented as a measurement. Estimates are always marked.
- A speed test that slows a recording: it never runs while a session is recording.
- Downloads the user did not allow: `auto` in the app downloads only when "Allow downloading speech
  models" is on; the Install button and `models install` are explicit consent for that one model.

## The rule ("best")

Owner's rule: **the most accurate model that transcribes at least twice as fast as the recording
plays and fits in memory.**

- Accuracy order: `small` > `base` > `tiny` (the `.en` variant ranks with its size).
- Speed factor = seconds of speech / seconds of work. Target `2.0`, adjustable (`--min-speed`).
- Fits in memory: the model's working memory (catalogue field `ram_bytes`) is at most the
  available memory minus 1 GiB. Unknown memory (other OS) counts as fitting.
- If no model meets the target, the pick is `tiny`, with the reason "slower than the target".
- `--english` picks the `.en` variant of the chosen size. Default is the multilingual one.

## Approaches considered

1. **Guess from hardware facts** (processor flags, cores, memory). Instant, needs no model. Rejected
   as the main method: test-pc showed the processor name predicts speed badly; it would be a guess.
2. **Transcribe a bundled speech clip.** Most faithful. Rejected: needs an audio file in the repo and
   in every package, against the project rule.
3. **Measure the engine directly (chosen).** Load the model, time the encoder on one 30 s window and
   a fixed number of decoder steps. Both costs do not depend on what is said, so no audio is needed.
   The speed factor is `30 / (encode + TOKENS_PER_WINDOW × decode_step)`. The constant is calibrated
   once in the lab against real transcription of speech (plan task 1) and the comparison is recorded.
   Trade-off: it is a model of the work, not the work; the calibration is the evidence that it holds.

Models that are not installed cannot be measured. Their speed is estimated from the nearest
measured model with the catalogue's relative cost (`relative_cost`, measured in the lab) and marked
`"measured": false`. With no model installed, `models install --recommended` installs `tiny` first
(78 MB), measures, then installs the pick if it is a different one.

## What the user sees

Command line (all with `--json`; all accept `--models-dir <dir>`, as does `transcribe`):

```
reactionstudio models list
reactionstudio models recommend [--min-speed 2.0] [--english] [--refresh]
reactionstudio models install <name>... | --recommended   [--from <file-or-folder>]
reactionstudio models remove <name>...
reactionstudio transcribe <project> --model auto [--download-model]
```

- `list`: name, size, multilingual, installed, verified-on-use note, speed if known.
- `recommend`: threads, memory, one row per model (speed, measured or estimated, fits), the pick and
  the reason in a sentence. JSON: `{"recommended": "base", "reason": …, "target_speed": 2.0,
  "threads": 8, "memory": {…}, "models": [{"name", "installed", "speed", "measured", "fits_memory",
  "meets_target"}]}`.
- `install <name>`: download with the existing size + SHA-256 check. `--from <file>` copies one model
  file; `--from <folder>` takes `ggml-<name>.bin` from it. A local file is verified the same way and
  refused on mismatch; the source is never modified. Already installed and valid: says so, exit 0.
- `remove`: deletes the model file; a model that is not installed is an invalid-input error.
- `transcribe --model auto`: the best *installed* model by the rule; with `--download-model` the
  recommended one is installed first. Nothing installed and no download: invalid-input error that
  names `models install --recommended`. The result JSON gains `"model": "<name used>"`.

App, Settings: the model list gains "Automatic" (value `auto`). Under it, a line "Recommended for
this computer: base (4.1× real time)" or "not measured yet", a "Measure" button and an "Install"
button for the recommended model when it is missing (runs as a job with progress and cancel, like
exports). Strings in en, es, ca, fr.

## How it is built (builder's calls unless marked)

- `rs-transcribe::bench`: `measure(model_path, threads, cancel) -> Speed`; pure
  `recommend(inputs) -> Recommendation` (unit-tested without a model).
- `rs-transcribe::models`: catalogue fields `ram_bytes`, `relative_cost`, `rank`; `install_from`,
  `remove`, `list`; `default_threads()` shared by CLI, app and bench (today duplicated).
- Measurements are cached in `<models dir>/speed.json`, keyed by model name and SHA-256, thread
  count and app version; `--refresh` and the Measure button ignore the cache.
- App: `transcribe_model` accepts `auto`; commands `models_status` (reads the cache, never measures),
  `models_measure` and `model_install` (jobs). `transcribe_start` resolves `auto` inside its job, and
  measures there if there is no cached result. The job queue already keeps this off the UI thread.
- Tests: rule and cache logic as unit tests; CLI tests with a temporary models folder and a local
  HTTP server (as `tests/download.rs`); Playwright for the Settings changes; a lab test that
  measures the real `tiny` model (skipped when the model is absent, like the existing transcribe test).

## Verification before merge

Linux lab: workspace tests, fmt, clippy, Playwright. Windows lab: workspace tests for the touched
crates. test-pc: `models recommend`, `models install --from`, `transcribe --model auto` on real
hardware, compared with the times measured there on 2026-12-30.
