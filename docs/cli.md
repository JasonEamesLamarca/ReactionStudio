# `reactionstudio` command line

Headless access to everything the app does (spec §17). Every command accepts `--json`: results go
to stdout as one JSON object, errors go to stderr as `{"error":{"code":"…","message":"…"}}`.

| Exit | Meaning | `error.code` |
|---|---|---|
| 0 | success | |
| 2 | usage error (bad arguments) | `usage` |
| 3 | invalid input (missing file, not a project, bad option value, unsupported request) | `invalid_input`, `unsupported` |
| 4 | processing error (decoding, encoding, I/O) | `processing`, `io` |
| 5 | cancelled (Ctrl-C / SIGINT); partial outputs are removed | `cancelled` |

`project validate` exits 3 when it finds issues and still prints them.

## Commands

```
reactionstudio media inspect <file|url> [--allow-remote]
reactionstudio project create <dir> --source <file> --name <name>
reactionstudio project validate <dir>
reactionstudio project list
reactionstudio project duplicate <src> <dst> --name <name>
reactionstudio project archive <dir> -o <file.zip> [--include-source] [--include-exports]
reactionstudio project restore <file.zip> <dst>
reactionstudio session record <project> --simulate <spec.json>
reactionstudio session record <project> --live --duration <s> [--camera <id>|test|test-barcode] [--mic <id>|default] [--script <events.json>]
reactionstudio devices list
reactionstudio benchmark render [--minutes 2]
reactionstudio transcribe <project> [--session <id>] [--model base|auto|…] [--language auto|xx] [--download-model]
                           [--models-dir <dir>]
reactionstudio models list
reactionstudio models recommend [--min-speed 2.0] [--english] [--refresh]
reactionstudio models install <name>... | --recommended [--min-speed 2.0] [--english]   [--from <file-or-folder>]
reactionstudio models remove <name>...
reactionstudio subtitles show <project> [--session <id>]
reactionstudio subtitles set <project> <cues.json> [--session <id>]
reactionstudio subtitles export <project> [--session <id>] --format srt|vtt|ass --timeline session|reaction|combined -o <file>
reactionstudio audio mix <project> [--session <id>] -o <dir>
reactionstudio render <project> [--session <id>] [--layout pip|side-by-side|split|reaction-only|original-only]
                       [--corner tl|tr|bl|br] [--size 0.25] [--preset veryfast] [--crf 20] [--no-subtitles]
                       [--burn-subtitles on|off]
reactionstudio export <project> [--session <id>] --asset mic|camera|transcript|srt|vtt|ass|timeline -o <path>
reactionstudio diagnostics
```

Without `--session`, commands use the most recent session.

`transcribe --language auto` detects the language on speech taken from the whole recording (up to
three 30-second stretches), not on the first phrase. Detection can still confuse close languages,
Catalan and Spanish above all with the smaller models: give the code (`--language ca`) when you know
it. For Catalan `small` is clearly better than `base`.

`render --burn-subtitles on` paints the subtitles into the picture instead of adding a subtitle
track, so every player shows them the same way (and they cannot be switched off). The choice is saved
in the project. The text is drawn with the style's font if the computer has it, else with Arial,
Liberation Sans, DejaVu Sans, Noto Sans or any other installed font; scripts that need shaping
(Arabic, Indic) and right-to-left text are not supported.

- `render` writes `exports/reaction.mp4` and `exports/combined.mp4` (`.mkv` when the project's
  container is Matroska). Layout options are saved in `project.json`, so the next render reuses them.
  When the session has subtitles (edited cues, or a transcript), both files get a subtitle track
  (`mov_text` in MP4, `subrip` in Matroska) tagged with the cue document's language and styled
  with its style; the SRT is kept in `subtitles/<session>.srt`.
- `subtitles show --json` prints the session's cue document: the edited one
  (`subtitles/<session>.cues.json`), else one generated from the transcript. `subtitles set` checks
  a document in that format (cues in order, none empty, none overlapping, `start < end`; exit 3
  with the reason otherwise) and saves it as the edited cues. Edited cues are used by `render`,
  `subtitles export` and `export --asset srt|vtt|ass`, and a new `transcribe` keeps them (its JSON
  says `"cues_kept": true`).
- `audio mix` writes `original.m4a`, `commentary.m4a` and `commentary_original.m4a` (the ducked mix).
- The commentary in `render` and `audio mix` goes through the voice chain set in the project's
  `export.mix.voice` (on by default: high-pass, echo cancellation with the played original as the
  reference, noise reduction, optional EQ, automatic gain, compressor; `"enabled": false` gives the
  microphone as recorded). The export report warns when the microphone clipped or when echo of the
  original stayed in the voice (use headphones). `sessions/<id>/mic.mkv` is never changed.
- `transcribe` never downloads a model unless `--download-model` is given. Models are checked against
  pinned SHA-256 hashes and cached in `$XDG_CACHE_HOME/reactionstudio/models`. `--model auto` uses
  the best installed model for this computer (see Models below; with `--download-model` the
  recommended model is installed first); the JSON result says which one in `"model"`.
- `project duplicate` copies `sessions/`, `transcripts/` and `subtitles/` into `<dst>` (absent or
  empty) under a new id; `exports/` is not copied and the original video is referenced, not copied.
  `project archive` writes a zip with the project files at its root (see `docs/project-format.md`);
  the project itself is only read. `project restore` unpacks one into `<dst>` (absent or empty),
  refusing entries that would land outside it, damaged archives and an included video whose SHA-256
  differs from the recorded one; nothing is left behind on failure. A restored project whose id is
  already in the index gets a new id. All three register the result in the index.
- `project create` and `session record` register the project in the index
  (`$XDG_DATA_HOME/reactionstudio/index.sqlite`); `project list` reads it. If the index cannot be
  written, the command still succeeds and reports a warning.

## Models (`models`)

Which Whisper model to use depends on the computer. The `models` commands measure it and manage
the model files. All take `--models-dir <dir>` (default: the cache folder above) and `--json`.

- `models list`: the catalogue (`tiny`, `base`, `small`, each also as English-only `.en`), sizes,
  what is installed, and the measured speed where there is one.
- `models recommend`: measures every installed model that has no saved measurement (a few seconds
  each; `--refresh` measures all again) and names the model to use: **the most accurate one that
  transcribes at least `--min-speed` times faster than the recording plays (default 2.0) and fits in
  the available memory; if none does, `tiny`.** `--english` chooses among the `.en` models.
  JSON: `recommended`, `reason`, `target_speed`, `threads`, `memory_available`, and per model
  `installed`, `speed` (seconds of speech per second of work), `measured`, `fits_memory`,
  `meets_target`, `encode_s`, `decode_step_s`.
  A model that is not installed cannot be measured: its speed is an estimate from the nearest
  measured model and has `"measured": false`. With nothing installed there are no speeds at all.
- `models install <name>...` downloads and verifies models. `--from <file>` takes one model from a
  local file and `--from <folder>` takes `ggml-<name>.bin` files from a folder (a USB stick, another
  machine's cache): nothing is downloaded, the file is verified the same way and refused if it does
  not match, and the source is only read.
- `models install --recommended` installs the model this computer should use. It measures as it
  goes: with nothing installed the smallest model comes first, then the pick is installed and
  measured, until the pick is an installed, measured model. With `--from <folder>` only the models
  in that folder are considered.
- `models remove <name>...` deletes model files (exit 3 if one is not installed; nothing is deleted then).

How the speed is measured: the app times Whisper's encoder on one 30 s window and its decoder on a
fixed number of steps, with no audio file, and combines the two with constants calibrated against
real transcription (`crates/rs-transcribe/src/bench.rs`; the comparison is in `docs/plan/STATUS.md`).
It is an estimate of real transcription speed, not a guarantee: speech with many short phrases and
long pauses costs more per minute than continuous speech. Measurements are saved in
`speed.json` in the models folder and reused for the same model file, thread count and app version.

Setting up a machine without internet: copy the models folder (or just the `ggml-*.bin` files) from
a machine that has them, then `reactionstudio models install --recommended --from <folder>`.

## Live recording (`--live`)

Records the camera and microphone while a headless player plays the project's source (no sound
output, no window). Without `--script` the source simply plays from the start; with one, the
player follows the script's actions at their session times (the `script` object below:
`Play`, `Pause`, `Seek`, `Rate`, `SessionPause`, `SessionResume`). Everything the player does is
journaled, exactly as in the app. Ctrl-C stops the recording early and keeps the session (exit 0).

- `--camera`: an id from `devices list` (a `/dev/video*` node), `test` for a moving test
  pattern (640x360, 30 fps), or `test-barcode` for 640x360 frames that show their session frame
  index (for `rs-sync-check`). Default: the first camera. The camera is asked for 1280x720 at 30 fps
  when it offers that, else its largest size up to 1920x1080.
- `--mic`: an id or name from `devices list`, or `default` (the default).
- The session stops by itself, keeping what was recorded, when less than 500 MiB of disk is left.
  A camera or microphone that fails mid-recording is reported as a warning; the other device keeps
  recording.

`devices list` prints the cameras (with the sizes and frame rates they offer) and microphones.

## Benchmark

`benchmark render [--minutes 2]` generates a 1080p30 source with stereo audio, records a simulated
session of the same length and times `render` (reaction + combined) in its own process. It prints
the real-time factor and the render's peak memory (Linux). Work files go to the system temp
directory, or `BENCH_DIR`.

## Simulated recording (`--simulate`)

The simulator records a
barcode camera and a synthetic microphone, driven by a script of user actions on the session clock
(nanoseconds):

```json
{
  "script": {"end": 10000000000, "events": [
    {"t": 0, "ev": {"Play": {"src": 0}}},
    {"t": 4000000000, "ev": {"Pause": {"src": 4000000000}}},
    {"t": 5000000000, "ev": {"Play": {"src": 4000000000}}}
  ]},
  "camera": {"width": 320, "height": 180, "fps": 30},
  "mic": {"rate": 48000, "beeps": true, "speech": "speech.wav", "speech_at_s": 1.5}
}
```

`camera` and `mic` are optional. `beeps` adds a 100 ms 1 kHz tone every second. `speech` is any
audio file (relative to the spec file), mixed in at `speech_at_s`.
