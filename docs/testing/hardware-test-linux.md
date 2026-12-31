# Hardware test on linux-laptop (Linux)

First test of the Linux build on real hardware: built-in camera, built-in microphone, real sound
output. linux-laptop runs Pop!_OS 26.04 (x86-64). Allow about 45 minutes. Close heavy apps first: the
laptop had about 3.3 GB of free memory when last measured.

The test only installs the app and writes into one report folder in your home. It changes nothing
else. Remove the app afterwards with `sudo apt remove reaction-studio`.

## 0. What you need
- The `.deb` from the lab build (its SHA-256 is in `docs/plan/STATUS.md`).
- `scripts/hw-test-linux.sh` from the repository (needs `python3`; check with `python3 --version`).
- A video to react to, a few minutes long, in `~/Videos` (any common format). Without one, the
  script makes a test video if `ffmpeg` is installed.
- Headphones, so the video's sound does not leak into the microphone.

## 1. Install
```sh
sha256sum ReactionStudio_0.1.0_amd64.deb      # compare with STATUS.md
sudo apt install ./ReactionStudio_0.1.0_amd64.deb
reactionstudio diagnostics
reactionstudio devices list
```
Note the camera and microphone ids `devices list` prints. Expected: at least one camera
(`/dev/video…`) and one microphone (`alsa:…`).

## 2. CLI checks: a 60-second live recording
```sh
bash hw-test-linux.sh --out ~/rs-hwtest-cli --duration 60 --source ~/Videos/<video>
```
Talk and move in front of the camera for the minute. Add `--camera <id>` or `--mic <id>` if the
defaults pick the wrong device. Expected: every line PASS except "A/V sync", which is NOT EXECUTED
(step 6 covers it). The "hardware encoders" line lists which encoders work on this machine: expect
`h264_nvenc` usable (NVIDIA) and `h264_vaapi` usable (AMD, through `/dev/dri/renderD*`). "encoder
auto" must PASS: the render used the first usable hardware encoder (`h264_nvenc`). The folder `~/rs-hwtest-cli` holds `report.md`, the JSON outputs and the files
the script made.

## 3. App session: 10 minutes with pauses, seeks and a 2× section
1. Start ReactionStudio from the applications menu.
2. **Start page:** press **Choose a video…** (or **File → New project…**) and pick the video.
3. **Recording tab:** pick the camera and microphone. Check the preview moves and the level meter reacts to
   your voice. Turn on "Mirror camera preview" and check that only the preview is mirrored.
4. Press **Record**, then **Play**. Over about 10 minutes:
   - pause the video twice for a few seconds while you keep talking;
   - seek backwards once and forwards once with the position bar;
   - play one stretch of at least 30 s at 2×;
   - use "Pause recording" once, then resume.
5. Press **Stop**. Expected: the REC indicator goes away, no error banner, and the session appears
   in the session list of the Export tab.
6. While recording, switch to the Export tab and open **Options → Settings…**: the REC indicator stays
   visible in the header.

### 3b. Short sessions for the edge cases (about 1 minute each)
- **Record mid-play at 2×:** play the video, set 2×, seek to about 1 minute, then press Record;
  stop after 20 s and export. Expected: combined.mp4 starts at that point, at 2×, with no frozen
  first frame.
- **Record without preview and speak at once:** a fresh start of the app, press Record and talk
  immediately. Note how long the indicator says "Starting…". Expected: your first words are in the
  reaction video (note how many seconds are missing, if any).
- **Change the microphone or gain after previewing, then record:** Expected: no "device busy"
  error.
- **Discard:** while recording, press Discard once: it asks "Confirm discard"; wait 5 s and it goes
  back. Do not confirm.
- **Close the window while recording:** reopen the app and the project. Expected: the session is
  listed and exports normally.

Write down anything odd: dropped-frame count, error banners, stutter in the preview, sound glitches,
the app's memory use (`top`), and how warm the laptop gets.

## 4. Export
On the **Export** tab, choose Reaction video and Combined video, and leave "Subtitles in the video" off
unless you transcribed. Press **Start export** and note how long each job takes.

Expected:
- `exports/reaction.mp4` plays your camera and voice, without the paused stretches of the session.
- `exports/combined.mp4` plays the video with your camera in a corner. It has three audio tracks:
  1 both mixed (plays by default: your voice in front, the video's sound in the background),
  2 video only, 3 your voice only. Check this in a player
  that lets you choose the track, such as mpv: `mpv --aid=1|2|3`.
- In combined.mp4, the video freezes where you paused it and jumps where you seeked, exactly as you
  saw it while recording, and the 2× stretch plays at 2×.

### 4b. Video encoders and the styled picture-in-picture (Plan 4)
1. On the **Export** tab, open "Video encoder". Expected: Automatic, Software (x264) and the hardware encoders
   that work here (`h264_nvenc`, `h264_vaapi`).
2. Export Combined video once with each of `h264_nvenc`, `h264_vaapi` and Software, and note the
   time of each. Expected: all three play; the hardware ones are faster.
3. On the **Layout** tab, set the picture-in-picture to Circle, add a 6 px border in a colour of your choice,
   turn on Shadow, zoom the camera to 150 % and pan it a little. Save it as a preset named "Test",
   switch to Side by side, then apply "Test" again. Export Combined video. Expected: the export shows
   the circle with its border and shadow, framed as in the editor; Side by side and Split screen
   exports also work.

### 4c. Subtitles and project archives (Plan 4)
1. After transcribing (step 5), open the **Subtitles** tab: change one cue's text, split
   a cue, merge two, set the language, make the text yellow at the top of the picture, and save the
   style. Export Combined video with subtitles. Expected: the subtitles show your edits, in yellow, at
   the top; transcribing again keeps your edits.
2. In **File → Open project…**, press **Duplicate** on the project, then tick "Include the original video in
   archives" and press **Archive…**. Then **Restore…** the zip. Expected: the copy and the restored
   project open, and the restored project plays and exports even after you rename the original video.

### 4d. Plan 4b fixes
Fixes from the first hardware feedback (Plan 4b, 2026-12-17); check each and note PASS/FAIL:
- **Preview PiP:** pick a circle or rounded shape with a border and shadow on the Layout tab: the
  live preview shows the same shape, border and shadow as the exported file.
- **Audio tracks:** in the exported `combined` file the first audio track is "Commentary +
  Original" and is the default; then "Original Audio", then "Commentary". In the mix your voice is
  clearly louder than the video's sound (the original plays 6 dB lower and ducks 18 dB while you speak).
- **Transcription on by default:** after Stop, a transcription job starts by itself (**Options → "Transcribe each recording when it stops"**, also in Settings).
  If the Whisper model is missing and downloads are off, the
  message says so with a button to Settings.
- **Quiet microphone:** with the microphone input turned far down, a warning appears after about
  5 s of recording or preview, and goes when you speak up.
- **Full screen:** in full screen the header says "Press Esc to leave full screen", and Esc
  leaves it.
- **One export at a time:** while an export runs, Start export is greyed out.
- **Log file:** Settings shows where the log file is; attach it to a problem report.

### 4e. Plan 4c: one window with menus, and the audio mixer
The four pages are gone: one window, with a menu bar (File, Edit, View, Record, Jobs, Options, Help)
above the video. Check each and note PASS/FAIL:
- **No start page (Plan 4e):** the app reopens the project that was open when it last closed.
  With none (first run, or after **File → Close project**), the window shows a dark video area with
  one line, "No project open — Start with New project… or Open project…", and greyed-out controls;
  the camera light stays off. **File → New project…** (Ctrl+N) opens a three-step wizard: video
  and name; camera and microphone (the camera light comes on, "Camera: working" / "Microphone:
  working" and the level moves when you speak); Create and open. Cancel turns the camera off.
  **File → Open project…** (Ctrl+O) asks for a project folder. **File → Open recent** lists the
  last projects, newest first. **File → Manage projects…** has duplicate, archive and restore.
- **Menu bar:** it sits above the video, not under it, and every menu opens with the mouse and with
  the keyboard (F10 opens the first menu, arrows move, Enter chooses). Items that cannot be used are greyed out: without a project, Export and the
  panels; while recording, New / Open / Close project.
- **Tabs:** with a project open, the tabs Recording, Layout, Audio mix, Subtitles, Export and Jobs
  switch the panel under the video; **View** and **Edit** do the same, and View shows a tick on the
  open panel. The camera preview stays on when you change tabs.
- **Dialogs:** **Options → Settings…** (Ctrl+,), **File → Manage projects…** and **Help →
  Keyboard shortcuts** open over the window; the video hides while a dialog is open and comes back
  when you close it (Esc or Close). Opening a dialog while recording does not stop the recording.
- **Close project** (File) goes back to the empty video area, and the next launch starts without a
  project; while recording it says "Stop the recording first" instead.
- **File → Archive project…** opens a save dialog and writes the zip (this needed a permission the
  app did not have before).
- **Language:** switch the language in Settings: the menu bar changes language too.
- **Audio mix:** on the Audio mix tab, move "Original video level" to −12 dB and "Lower the original
  while you speak" to 6 dB, export Combined video, and compare with an export after **Reset to
  defaults**: the first is quieter in the background but ducks less. With **Options → Advanced
  mode** on, "Fade down", "Fade up", "Loudness target" and "Peak ceiling" appear too. The mix is
  heard in the export only: the player plays the original video.
- **Status line:** during an export or transcription the line under the panel shows how many jobs
  run and their progress; **Show jobs** (or Ctrl+J) opens the Jobs tab.
- **Shortcuts in a text box:** click in the project name or a subtitle line and press Ctrl+J,
  Ctrl+, and Ctrl+O: the menu commands still run (the webview must not swallow them), and typing
  plain letters there never triggers a command.
- **Full screen:** press F11: note whether the menu bar stays visible; Esc closes an open dialog
  first and only a second Esc leaves full screen.
- **Ticks:** choose **Options → Theme → Dark** twice, and **View → Layout** twice: the tick stays
  on the current choice (a known issue may untick it; note what you see).
- **Preview while styled:** on the Layout tab pick a rounded shape with a border and a shadow,
  then record 20 s: the preview stays smooth and the REC timer keeps counting every second.
- **Zoom:** on the Layout tab set camera zoom to 2: your face gets bigger inside the box; the box
  itself keeps its size (before this fix it shrank to half).
- **Quit:** **File → Quit** (Ctrl+Q) while recording: on the next start the session is listed and
  exports normally.

### 4f. Plan 4d: Layout A (the video gets the window) and smooth exported camera
The panels no longer fill the bottom half. Under the menu bar the video takes most of the window,
with one slim control bar under it; the panels open in a drawer only when asked. Check each and note
PASS/FAIL:
- **Slim bar:** with a project open, the bar under the video holds Record (and Preview), Play/Pause,
  the position slider and time, a small microphone level meter, the picture-in-picture picker,
  full screen (⛶) and **Panels**. Nothing else sits under the video while the drawer is closed.
- **Video size:** maximise the window: the video fills everything between the menu bar and the
  slim bar. Make the window short (about 600 px tall): the video keeps at least a usable strip and
  the bar is never cut off.
- **Drawer:** **Panels** (or **View → Panels**) opens the drawer with the tabs; the video shrinks to
  make room and grows back when it closes. Drag the grip at the top of the drawer (or focus it and
  press the up/down arrows) to change its height. Choosing a panel from **View** or **Edit** opens
  the drawer on that panel. Close the app with the drawer open at a new height: it reopens the same
  way, on the same tab.
- **While recording:** with the drawer closed, Record starts the recording; the bar shows the red REC
  line with the time (and dropped frames if any) and Stop / Pause recording / Discard / Restart.
- **Quick PiP picker:** change the picker in the bar (corners, Side by side, Split, Reaction only,
  Original only): the preview changes straight away and the Layout panel shows the same choice.
- **Quiet mic:** speak very softly or mute the mic for a few seconds while previewing: the warning
  appears in the bar, not hidden in the drawer.
- **Video only:** press **V** (or **View → Video only**): the bar and the drawer go away and only a
  thin strip with **Show controls** stays (it shows REC while recording). V again, or Show controls,
  brings them back. Full screen (F) still works as before.
- **Dialogs:** opening Settings or Open project still hides the video and brings it back at the same
  size when the dialog closes.
- **Exported camera smoothness:** export a session you recorded above and step through a few
  seconds of the reaction video frame by frame. The camera never shows the same frame twice in a row
  or jumps over one (before this fix a camera timed to the millisecond could show a repeated frame
  about once a second).

### 4g. Plan 5: your voice cleaned up, and Listen

Needs the speakers for the first part and headphones for the second.

- **With speakers:** record 1 minute with the video playing through the laptop speakers at a normal
  level, talking now and then. Open the **Audio mix** panel, set **Listen from** to a moment where
  the video plays and you are quiet, press **Voice only**: the video's sound should be gone or faint.
  Press **Mix**: your voice in front, the video behind. If a note says some echo stays in your voice,
  write it down (that is the headphones advice).
- **Switch off:** untick **Clean up my voice** and press **Voice only** again: now you hear the
  video's sound in your microphone, as recorded. Tick it again.
- **With headphones:** record 1 minute with headphones; **Voice only** should be your voice alone,
  without the headphone advice.
- **Clipping:** while recording, shout close to the microphone: a note "The microphone is clipping"
  appears under the control bar and goes a few seconds after.
- **Export** the speakers session (Reaction video): play it; note anything odd in the voice (cut
  syllables, a "watery" sound, pumping level).

## 5. Optional: transcription
On **Export**, press **Transcribe** with the `base` model. The model is downloaded only if
"Allow downloading speech models when needed" is on in Settings. Then export the combined video again with subtitles on,
and check that the subtitles match what you said and when you said it.

## 6. A/V sync (clap test)
Record a short session (about 20 s): play the video, then clap three times in front of the camera,
about two seconds apart. Export the reaction video and step through it frame by frame around each
clap (in mpv, `.` steps forward one frame). Compare the frame where your hands meet with the start of
the clap's sound (an audio editor such as Audacity shows it exactly).

Expected: within 40 ms (about one frame at 30 fps) for all three claps, and the same direction each
time.

## 6b. Optional: two-hour recording with the real camera and microphone
Only with the laptop plugged in and two free hours. The lab runs the scripted soak test with test
devices (`docs/benchmarks/soak-2026-12.md`); this step is the same idea with your real devices.
1. In the app, create a project from a video at least two hours long (or loop a shorter one by
   seeking back to the start when it ends).
2. Record for two hours. Five minutes in, note the app's memory use in the System Monitor (or `top`); note it again just
   before you stop.
3. Stop, then export Combined video.

Expected: no error banner during the recording; memory at the end is less than 64 MB above the
five-minute value; the session's camera and microphone files cover the whole two hours; the export
completes and plays to the end.

## 7. Report
Send back the `~/rs-hwtest-cli` folder (no media needed, just `report.md` and the JSON files) and
fill in:

| Item | Result |
|---|---|
| Install, `diagnostics`, `devices list` | PASS / FAIL, ids seen |
| CLI 60 s recording (`report.md`) | PASS / FAIL, dropped frames |
| App session 10 min | PASS / FAIL, notes |
| Edge cases (3b): mid-play 2×, cold start lag, device change, discard, close | PASS / FAIL each, seconds of missing speech |
| Mirror affects the preview only | PASS / FAIL |
| Export times (reaction, combined) | seconds |
| combined.mp4: 3 tracks, track 1 (mix) default, freezes/seeks/2× right | PASS / FAIL |
| Clap offsets (ms, three claps) | |
| Transcription (optional) | PASS / FAIL / NOT EXECUTED |
| Encoders listed; "encoder auto" line; export time with nvenc, vaapi, software (4b) | PASS / FAIL, seconds |
| Styled PiP (circle, border, shadow, zoom), presets, side by side, split (4b) | PASS / FAIL |
| Subtitle edits and style in the export; kept after re-transcribing (4c) | PASS / FAIL / NOT EXECUTED |
| Duplicate, archive with video, restore (4c) | PASS / FAIL |
| Two-hour soak (optional, 6b) | PASS / FAIL / NOT EXECUTED |
| Memory and heat | notes |
