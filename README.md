# ReactionStudio

Record your reaction to a video. ReactionStudio plays the video, records your camera and microphone
at the same time, remembers every play, pause, seek and speed change, and exports:

- **`reaction.mp4`**: your camera and voice alone;
- **`combined.mp4`**: the video exactly as you watched it, with your camera on top
  (picture-in-picture, side by side or split screen), your voice mixed over the video's sound, and
  optional subtitles of what you said.

Everything runs on your computer. Nothing is uploaded: transcription uses a local Whisper model.

**Status: Beta 1.** It works end to end on Linux and Windows, but it has been used by very few
people on very few machines. Read [Known issues](docs/known-issues.md) before relying on it.

## Download

Packages are on the [releases page](https://github.com/JasonEamesLamarca/ReactionStudio/releases).

| System | File | Notes |
|---|---|---|
| Linux x86-64 (Debian 13, Ubuntu 24.04, Pop!_OS 24.04 or newer) | `ReactionStudio_0.1.0_amd64.deb` | `sudo apt install ./ReactionStudio_0.1.0_amd64.deb` |
| Linux x86-64, other distributions | `ReactionStudio_0.1.0_amd64.AppImage` | Built and checked for missing libraries; not run on other distributions |
| Windows 11 x64 | `ReactionStudio_0.1.0_x64-setup.exe` or `…-portable.zip` | Installs for the current user, no administrator needed |
| Windows 11 ARM64 | `ReactionStudio_0.1.0_arm64-setup.exe` or `…-portable.zip` | Partly tested on one Snapdragon laptop |

The Windows packages are not code-signed: SmartScreen warns on first start; choose
**More info → Run anyway**. macOS and mobile are not supported.

The processor must have AVX (Intel from 2012, AMD from 2012) for transcription on Linux.

## First recording

1. Start ReactionStudio and choose **File › New project…**. Pick the video, choose the language you
   will speak, check that the camera shows a picture and the microphone level moves, then create
   the project.
2. Press **Record**, then **Play**. Pause, seek and change speed as you like; it is all recorded.
3. Press **Stop**. Your speech is transcribed automatically (the first time, allow the speech model
   to be downloaded in **Options › Settings…**).
4. Open **Panels › Export** and press **Start export**. The files appear in the project's
   `exports` folder.

Wear headphones if you can: the microphone then hears only you.

The [user guide](docs/user-guide.md) covers layouts, the audio mix, subtitles, speech models and
troubleshooting.

## What it does

- One window with a menu bar; the video fills it, with a slim control bar and panels in a drawer.
- Layouts: picture-in-picture (rectangle, rounded or circle, with border, shadow, zoom and pan,
  saved as presets), side by side, split screen, reaction only, original only.
- Three audio tracks in the combined video: the mix (played by default), the video's sound alone,
  your voice alone. The video's sound is lowered while you speak.
- Voice clean-up at export: echo of the video removed, noise reduced, rumble filtered, level evened
  out. The microphone recording itself is never changed.
- Subtitles from local Whisper transcription, with an editor (edit, split, merge, retime, find and
  replace, style). Export them as a track, painted into the picture, or as SRT, VTT or ASS files.
- The app measures how fast your computer runs each speech model and recommends one.
- Hardware video encoding when it works on the machine (NVENC, VAAPI, AMF, Media Foundation),
  otherwise x264.
- Projects can be duplicated, archived to a zip and restored. Original videos are never modified.
- Interface in English, Spanish, Catalan and French.
- A command line, `reactionstudio`, does everything the app does: [docs/cli.md](docs/cli.md).

## Documentation

| | |
|---|---|
| [User guide](docs/user-guide.md) | Installing, recording, editing, exporting, troubleshooting |
| [Known issues](docs/known-issues.md) | What does not work yet, and what has not been tested |
| [Command line](docs/cli.md) | The `reactionstudio` command |
| [Platform support](PLATFORM_SUPPORT.md) | What was tested where, in detail |
| [Project format](docs/project-format.md) | What is inside a project folder |
| [Building from source](docs/building.md) | Linux and Windows builds, packages |
| [Third-party software](docs/third-party.md) | What the packages contain and under which licences |
| [Changelog](CHANGELOG.md) | What each release contains |
| [Decisions](docs/adr/) | Why things are built the way they are |

`docs/plan/` and `docs/superpowers/` are the development log: plans, test results and decisions as
they were made. They are kept for the record and are not user documentation.

## Licence

GPL-3.0-or-later, see [LICENSE](LICENSE). The packages include FFmpeg and x264 built under the GPL
([ADR-0001](docs/adr/0001-licence-gpl3-with-x264.md)); the scripts that build them from pinned
sources are in `scripts/`.

## Reporting problems

Open an [issue](https://github.com/JasonEamesLamarca/ReactionStudio/issues). Attach the log file
(its path is shown in **Options › Settings…**) and the output of `reactionstudio diagnostics`.
See [CONTRIBUTING.md](CONTRIBUTING.md).
