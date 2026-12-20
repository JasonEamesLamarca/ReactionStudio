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
reactionstudio transcribe <project> [--session <id>] [--model base] [--language auto|xx] [--download-model]
reactionstudio subtitles show <project> [--session <id>]
reactionstudio subtitles set <project> <cues.json> [--session <id>]
reactionstudio subtitles export <project> [--session <id>] --format srt|vtt|ass --timeline session|reaction|combined -o <file>
reactionstudio audio mix <project> [--session <id>] -o <dir>
reactionstudio render <project> [--session <id>] [--layout pip|side-by-side|split|reaction-only|original-only]
                       [--corner tl|tr|bl|br] [--size 0.25] [--preset veryfast] [--crf 20] [--no-subtitles]
reactionstudio export <project> [--session <id>] --asset mic|camera|transcript|srt|vtt|ass|timeline -o <path>
reactionstudio diagnostics
```

Without `--session`, commands use the most recent session.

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
  pinned SHA-256 hashes and cached in `$XDG_CACHE_HOME/reactionstudio/models`.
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
