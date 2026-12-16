# Project format (version 1)

A project is a directory:

```
<project>/
  project.json            # this format, written atomically
  sessions/<uuid>/        # one recorded session each (journal.jsonl, camera.mkv, mic.mkv, session.json)
  transcripts/<uuid>.json # transcript per session (session clock)
  subtitles/              # <uuid>.cues.json (edited subtitles), generated .srt / .vtt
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
| `export` | object | Layout, audio mix and encoder settings (`ExportSettings`): `container`, `crf`, `preset`, `max_height`, `layout`, `mix`, `encoder` (`"Auto"`, `"Software"` or `{"Named": "h264_nvenc"}`; missing = `Auto`). |

### `export.layout`

One of `"SideBySide"`, `"Split"`, `"ReactionOnly"`, `"OriginalOnly"`, or `{"Pip": {...}}` with:

| Field | Type | Meaning |
|---|---|---|
| `pos` | `{"Corner": "TopLeft"…}` or `{"Custom": {"x_frac", "y_frac"}}` | Corner, or fractions of the free space. |
| `width_frac` | number 0.05–1 | PiP width as a fraction of the output width (never upscaled). |
| `margin_px` | integer | Distance from the frame edge in a corner. |
| `opacity` | number 0–1 | Applies to the camera, border and shadow. |
| `shape` | `"Rect"`, `{"Rounded": {"radius_frac"}}` or `"Circle"` | `radius_frac` is a fraction of the shorter side, 0–0.5. A circle has the shorter side as diameter. Default `"Rect"`. |
| `border` | `null` or `{"width_px", "rgb": [r, g, b]}` | Drawn outside the PiP, following its shape. Default `null`. |
| `shadow` | boolean | A soft shadow 6 px below-right. Default `false`. |
| `crop` | `{"zoom", "cx", "cy"}` | Camera zoom 1–4 around a centre (fractions 0–1). Default `{1, 0.5, 0.5}`. |

`shape`, `border`, `shadow` and `crop` were added in Plan 4: a Plan 3 file has none of them and
loads with the defaults. `SideBySide` puts both pictures at equal height, letterboxed; `Split` gives
each half the width, cropped to fill.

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

## subtitles/<uuid>.cues.json

The edited subtitles of one session, written atomically when the first edit is saved (until then the
cues are generated from the transcript). A new transcription never replaces this file; the editor's
"Regenerate selection" and "Regenerate all" do, on request.

| Field | Type | Meaning |
|---|---|---|
| `version` | integer | `1`. |
| `language` | `null` or two-letter code | Tags the exported subtitle stream (overrides the transcript's language). |
| `cues` | array of `{"start", "end", "text"}` | Session clock, nanoseconds. In order, `start < end`, no overlaps, text not empty (lines separated by `\n`). |
| `style` | object | `font`, `size` (ASS script pixels on a 384×288 script, 1–200), `rgb`, `background` (`null` or `[r, g, b]`: an opaque box instead of an outline), `opacity` 0–1, `align` (`"Bottom"`, `"Middle"`, `"Top"`), `outline`, `margin_v`. Missing = the Plan 3 default (Arial 16, white, outline 1, bottom). |
| `edited` | boolean | Set by every edit. |

## Project archives (`project archive`)

A zip file with the project at its root:

```
project.json            # as on disk, except source.location (below)
sessions/<uuid>/...
transcripts/<uuid>.json
subtitles/...
exports/...             # only with --include-exports
media/<file name>       # only with --include-source: the original video, stored uncompressed
```

With `--include-source`, the archived `source.location` is `media/<file name>`; otherwise it is the
absolute path of the original video, which must still be there after a restore. Text files are
deflated; media are stored. Restoring checks every entry name (no absolute paths, `..`, backslashes or
links) before writing anything, extracts into a hidden folder beside the destination, checks an
included video against `source.sha256` and `source.size`, and only then renames the folder into place.
