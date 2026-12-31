# ReactionStudio user guide (Beta 1)

## 1. Install

### Linux (Debian 13, Ubuntu 24.04, Pop!_OS 24.04 or newer)

```sh
sudo apt install ./ReactionStudio_0.1.0_amd64.deb
```

This installs the app (in the applications menu) and the `reactionstudio` command. FFmpeg and x264
are inside the package; nothing else is downloaded. Remove it with `sudo apt remove reaction-studio`.

On other distributions use the AppImage: `chmod +x ReactionStudio_0.1.0_amd64.AppImage`, then run
it. It has been checked for missing libraries but not run on other distributions.

### Windows

Run `ReactionStudio_0.1.0_x64-setup.exe` (or `arm64` on a Snapdragon machine). It installs for the
current user into `%LOCALAPPDATA%\ReactionStudio` and needs no administrator. Or unpack the
portable zip anywhere and start `reactionstudio-app.exe`.

The packages are not code-signed. On first start Windows SmartScreen says "Windows protected your
PC": choose **More info → Run anyway**.

### Check the install

```sh
reactionstudio diagnostics     # FFmpeg build, video encoders that work here, processor, memory, disk
reactionstudio devices list    # cameras and microphones ReactionStudio can see
```

## 2. The window

The video fills the window. Under it is one slim bar: play and pause, position, the record
buttons, the picture-in-picture corner, full screen, and **Panels**.

**Panels** opens a drawer under the video with six tabs: **Recording**, **Layout**, **Audio mix**,
**Subtitles**, **Export** and **Jobs**. Drag its top edge to resize it. **View › Video only**
(key `V`) hides everything but the video.

The app opens the last project you used. With no project it shows an empty video area.

## 3. Make a project

**File › New project…** is a three-step wizard:

1. **Video and language.** Choose the video you will react to (or drop a file on the window) and
   name the project. Choose **Commentary spoken in**: the language you will speak. Choosing it is
   more reliable than "Detect automatically", above all for close languages such as Catalan and
   Spanish.
2. **Camera and microphone.** The camera must show a picture; speak and the level must move.
3. **Create and open.**

A project is a folder, by default in `Videos/ReactionStudio` (change it in **Options ›
Settings… › Projects folder**). It holds a reference to your video, the recordings, transcripts,
subtitles and exports. Your original video is never changed.

## 4. Record

1. Open **Panels › Recording** to pick the camera and microphone if the defaults are wrong.
   **Preview devices** shows the camera before recording.
2. Press **Record** (key `R`), then play the video (`Space`).
3. React. You can pause the video, seek and change the speed: all of it is recorded and reproduced
   in the export. **Pause recording** (`P`) pauses the camera and microphone too.
4. Press **Stop** (`R`). The session is saved; **Discard** throws it away instead.

While recording the app shows dropped frames and free disk space. If the disk is almost full it
stops and saves. It warns when the microphone is very quiet or clipping.

Wear headphones. Without them the microphone records the video's sound as well as your voice. The
app removes that echo when exporting, but headphones do it better.

Each recording is a **session**. A project can have several; Export lets you choose one.

## 5. Layout

**Panels › Layout** chooses how the combined video looks:

- **Picture in picture**: your camera in a corner. Drag the box to place it; set size, margin and
  opacity. Shape: rectangle, rounded or circle, with border and shadow.
- **Side by side** and **Split screen**.
- **Reaction only** and **Original only**.

**Camera framing** zooms and pans your camera picture. Layouts can be saved as presets.

## 6. Audio mix

**Panels › Audio mix** sets how track 1 of the combined video sounds:

- **Original video level** and **Your voice level**.
- **Lower the original while you speak**: how far the video's sound drops under your voice.
- **Loudness target** for the whole mix.
- **Clean up my voice** (on by default): remove echo of the video, reduce background noise, remove
  rumble, even out your level. Each can be turned off.

**Listen** plays a few seconds of your latest recording with the current settings, so you can hear
a change without exporting. Fades, EQ and amounts appear in advanced mode (**Options › Settings… ›
Advanced mode**).

The combined video always has three audio tracks: the mix (played by default), the original video's
sound, and your voice alone.

## 7. Subtitles

Transcription starts by itself when a recording stops (turn this off in Settings). It can also be
started from **Jobs › Transcribe latest recording** or the Subtitles panel. It runs on your
computer with a Whisper speech model; nothing is uploaded.

**Panels › Subtitles** is an editor: change the text and times of each cue, split and merge cues,
find and replace, set the subtitle language and the style (font, size, colour, background box,
outline, position). Your edits are kept if you transcribe again.

### Speech models

| Model | Size | |
|---|---|---|
| `tiny` | 78 MB | Fastest, least accurate |
| `base` | 148 MB | The default |
| `small` | 488 MB | Clearly more accurate; needed for good results in many languages other than English |

`.en` variants are English only. In **Options › Settings… › Transcription model**:

- **Automatic** measures the models on your computer and uses the most accurate one that is fast
  enough. **Measure** runs the measurement; **Install** downloads a model.
- **Allow downloading speech models when needed** lets the app fetch a model the first time.

From the command line: `reactionstudio models list`, `models recommend`, `models install small`.
`models install <name> --from <folder>` installs from files you copied yourself, for a computer
without internet.

The speed shown ("2.8× real time") is an estimate for someone speaking without pause. A real
recording with silences transcribes faster, often several times faster.

## 8. Export

**Panels › Export** (or **File › Export…**):

- **Session**: which recording.
- **Outputs**: reaction video, combined video, the separate audio tracks, subtitle files (SRT, VTT,
  ASS).
- **Subtitles in the video**:
  - **As a track**: the player shows or hides them.
  - **Painted into the picture**: always visible, the same in every player. Use this if your
    player shows green frames or garbled text with a subtitle track.
  - **None**.
- **Quality preset**, **Maximum height**, **Video encoder** (Automatic uses the graphics card's
  encoder when it works, otherwise x264) and **Output folder**.

**Start export** runs as a job; the **Jobs** tab shows progress and lets you cancel.

## 9. Projects

**File** menu: open, open recent, close, duplicate, **Archive project…** (a zip, with or without
the original video), **Restore from archive…**, and **Manage projects…**.

## 10. Settings

**Options › Settings…**: theme, interface language (English, Spanish, Catalan, French), **Text
size** (Small, Medium, Large), projects folder, speech models folder, transcription model,
commentary language, automatic transcription, advanced mode, and the path of the **log file**.

## 11. Keyboard

| Key | |
|---|---|
| `Space` | Play / pause the video |
| `←` / `→` | Back / forward 5 seconds |
| `,` / `.` | Previous / next frame |
| `R` | Start / stop recording |
| `P` | Pause / resume recording |
| `F` or `F11` | Full screen |
| `V` | Video only: hide or show the controls |
| `Esc` | Leave full screen; close a dialog |

## 12. Troubleshooting

**The subtitles are in the wrong language.** Automatic detection confuses close languages,
especially with `base`. Set **Commentary spoken in** in Settings and transcribe again; use `small`
for languages other than English.

**Green flashes when subtitles appear.** Seen with GStreamer players (COSMIC Player) on an AMD
graphics card: the player's fault, it happens with any video that has a subtitle track. Export with
**Painted into the picture**, or use another player.

**Transcription is very slow.** Check that nothing else is using the processor. Try a smaller
model. `reactionstudio models recommend` shows what your computer can run.

**"Transcription needs a Whisper model that is not installed."** Allow downloads in Settings, or
run `reactionstudio models install base`.

**No camera or microphone.** Run `reactionstudio devices list`. On Linux your user must be allowed
to use the camera (the `video` group on some systems). Close other apps that use the camera.

**Windows: the app cannot write to the projects folder.** Windows Security's Controlled folder
access protects Videos and Documents. Choose another projects folder in Settings, or allow
ReactionStudio in Windows Security.

**My voice has an echo of the video.** Use headphones. Keep **Remove echo of the video** on.

**Reporting a problem.** Open an issue with the log file (path in Settings) and the output of
`reactionstudio diagnostics`. Say what you did, what you expected and what happened. Do not attach
recordings you do not want to be public.
