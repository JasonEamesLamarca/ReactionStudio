# Project format (version 1)

A project is a directory:

```
<project>/
  project.json            # this format, written atomically
  sessions/<uuid>/        # one recorded session each (journal.jsonl, camera.mkv, mic.mkv, session.json)
  transcripts/<uuid>.json # transcript per session (session clock)
  subtitles/              # generated .srt / .vtt
  exports/                # reaction.mp4, combined.mp4
```

Original media are never copied or modified; the project references them.

## project.json

| Field | Type | Meaning |
|---|---|---|
| `version` | integer | Format version, `1`. Files with a newer version are refused with a clear error. |
| `id` | UUID | Project id (also the key in the project index). |
| `name` | string | Display name. |
| `source.location` | string | Absolute path of the original video, or a path relative to the project directory that stays inside it (no `..`). |
| `source.sha256` | hex string | SHA-256 of the original when it was added. |
| `source.size` | integer | Size in bytes of the original when it was added. |
| `sessions` | array of UUID | Sessions of this project; each is the directory `sessions/<uuid>/`. Anything that is not a plain UUID is rejected. |
| `export` | object | Layout, audio mix and encoder settings (`ExportSettings`): `container`, `crf`, `preset`, `max_height`, `layout`, `mix`. |

## Writes

`project.json` is replaced atomically: a temporary file in the same directory is written and
`fsync`ed, renamed over the old file, and the directory is `fsync`ed (Unix). A crash leaves either
the old or the new file, never a mix.

## Validation

`validate` reports: unparseable file, unsupported version, paths escaping the project directory,
a missing or changed source (size + SHA-256), and unreadable sessions.

## Index

Recently used projects are listed in SQLite at `$XDG_DATA_HOME/reactionstudio/index.sqlite`
(`%LOCALAPPDATA%` on Windows, `~/.local/share` otherwise): table
`projects(id TEXT PRIMARY KEY, name TEXT, path TEXT, updated_utc INTEGER)` with Unix seconds.
The index holds only locations; the project directory is the source of truth.
