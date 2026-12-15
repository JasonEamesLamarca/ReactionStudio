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
reactionstudio session record <project> --simulate <spec.json>
reactionstudio transcribe <project> [--session <id>] [--model base] [--language auto|xx] [--download-model]
reactionstudio subtitles export <project> [--session <id>] --format srt|vtt --timeline session|reaction|combined -o <file>
reactionstudio audio mix <project> [--session <id>] -o <dir>
reactionstudio render <project> [--session <id>] [--layout pip|side-by-side|reaction-only|original-only]
                       [--corner tl|tr|bl|br] [--size 0.25] [--preset veryfast] [--crf 20] [--no-subtitles]
reactionstudio export <project> [--session <id>] --asset mic|camera|transcript|srt|vtt|timeline -o <path>
reactionstudio diagnostics
```

Without `--session`, commands use the most recent session.

- `render` writes `exports/reaction.mp4` and `exports/combined.mp4` (`.mkv` when the project's
  container is Matroska). Layout options are saved in `project.json`, so the next render reuses them.
  When the session has a transcript, both files get a subtitle track (`mov_text` in MP4, `subrip` in
  Matroska) and the SRT is kept in `subtitles/<session>.srt`. Side-by-side is not implemented yet
  (exit 3).
- `audio mix` writes `original.m4a`, `commentary.m4a` and `commentary_original.m4a` (the ducked mix).
- `transcribe` never downloads a model unless `--download-model` is given. Models are checked against
  pinned SHA-256 hashes and cached in `$XDG_CACHE_HOME/reactionstudio/models`.
- `project create`, `session record` and `render` register the project in the index
  (`$XDG_DATA_HOME/reactionstudio/index.sqlite`); `project list` reads it. If the index cannot be
  written, the command still succeeds and reports a warning.

## Simulated recording (`--simulate`)

Real camera and microphone capture arrive with the desktop app (Plan 2). The simulator records a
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
