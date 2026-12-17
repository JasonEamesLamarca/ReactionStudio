# Hardware test on jasonyoga (Windows ARM64)

The first run of the Windows ARM64 build anywhere: the lab has no ARM64 Windows machine, so the
ARM64 package has only passed static checks (every binary ARM64, every DLL present). This is also
the first test on a real camera, microphone and sound output under Windows. jasonyoga runs
Windows 11 on ARM64 with a standard (non-administrator) account. Allow about 45 minutes.

Nothing here needs administrator rights. The test writes only into the folders named below:
- the unpacked portable ZIP;
- one report folder;
- for the installer part, `%LOCALAPPDATA%\ReactionStudio`, which the uninstaller removes again.

The app also keeps its settings in `%APPDATA%\org.reactionstudio.app`, its projects in
`Videos\ReactionStudio` and its project index in `%LOCALAPPDATA%\reactionstudio`. Delete those
afterwards if you want no trace.

## 0. What you need
- `ReactionStudio_0.1.0_arm64-portable.zip` and `ReactionStudio_0.1.0_arm64-setup.exe` from the lab
  build. Their SHA-256 hashes are in `docs/plan/STATUS.md`.
- `scripts/hw-test-windows.ps1` and `scripts/windows/test-install.ps1` from the repository.
- A video to react to, a few minutes long (any MP4). If you have none, record one minute with the
  Windows **Camera** app; it saves to `Pictures\Camera Roll`.
- Headphones, so the video's sound does not leak into the microphone.

Check the hashes in PowerShell:
```powershell
Get-FileHash .\ReactionStudio_0.1.0_arm64-portable.zip, .\ReactionStudio_0.1.0_arm64-setup.exe
```

## 1. Camera and microphone access
Windows blocks desktop apps from the camera and microphone unless allowed. Open **Settings →
Privacy & security → Camera** and turn on **Camera access** and **Let desktop apps access your
camera**. Do the same under **Microphone**. ReactionStudio is not listed by name there: desktop
apps share that one switch.

## 2. Unpack and first start (SmartScreen)
Right-click the ZIP → **Extract All…**, for example to `Downloads\ReactionStudio`. The programs
are not code-signed. The first time you start `reactionstudio-app.exe`, Windows SmartScreen may show
"Windows protected your PC": choose **More info → Run anyway**. Close the app again for now.

If Windows Security's **Controlled folder access** is on, Windows blocks the app from creating
projects in Videos: the app then says so, with the steps to allow it (Windows Security → Virus &
threat protection → Manage ransomware protection → Allow an app through Controlled folder access →
Add an allowed app → Recently blocked apps → `reactionstudio-app.exe`; this may need an
administrator), or lets you choose another projects folder. Note which you did in the report.

In PowerShell, in the unpacked `ReactionStudio` folder:
```powershell
.\reactionstudio.exe diagnostics
.\reactionstudio.exe devices list
```
Expected:
- `diagnostics` reports `cpu.arch` aarch64, FFmpeg licence "GPL version 2 or later", ABI check ok,
  and libx264 true.
- `devices list` shows at least one camera and one microphone. Note their ids.

## 3. CLI checks: a 60-second live recording
```powershell
powershell -ExecutionPolicy Bypass -File .\hw-test-windows.ps1 -Cli .\reactionstudio.exe `
  -Source "$env:USERPROFILE\Videos\<video>.mp4" -Duration 60 -Out "$env:USERPROFILE\rs-hwtest-cli"
```
Talk and move in front of the camera for the minute. Add `-Camera "<id>"` or `-Mic "<id>"` if the
defaults pick the wrong device.

Expected: every line PASS except:
- "A/V sync" is NOT EXECUTED (step 6 covers it);
- "ffprobe" is NOT EXECUTED unless ffprobe is installed.

The live recording line also reports how late the camera and the microphone started after the
session began. Note both numbers. The "hardware encoders" line lists which encoders work on this
machine: on Windows on ARM expect `h264_mf` (Media Foundation) usable, and `h264_nvenc`/`h264_amf`
not usable. "encoder auto" must PASS: the render used the first usable hardware encoder.

## 4. App session: 10 minutes with pauses, seeks and a 2× section
1. Start `reactionstudio-app.exe` from the unpacked folder.
2. **Projects:** create a project from the video (type the path, or use "Choose video…").
3. **Studio:**
   - pick the camera and microphone;
   - check the preview moves and the level meter reacts to your voice;
   - turn on "Mirror camera preview" and check that only the preview is mirrored.
4. Press **Record**, then **Play**. Over about 10 minutes:
   - pause the video twice for a few seconds while you keep talking;
   - seek backwards once and forwards once with the position bar;
   - play one stretch of at least 30 s at 2×;
   - use "Pause recording" once, then resume.
5. Press **Stop**. Expected: the REC indicator goes away, no error banner appears, and the session
   appears on the Export page.
6. While recording, switch to the Export and Settings pages. Expected: the REC indicator stays
   visible in the header.
7. Resize and maximise the window during playback. Expected: the video stays inside its area above
   the controls (the video is drawn by a native child window, not by the web page).

### 4b. Short sessions for the edge cases (about 1 minute each)
- **Record mid-play at 2×:** play the video, set 2×, seek to about 1 minute, then press Record.
  Stop after 20 s and export. Expected: combined.mp4 starts at that point, at 2×, with no frozen
  first frame.
- **Cold start:** start the app fresh, press Record and talk at once. Note how long the indicator
  says "Starting…". Expected: your first words are in the reaction video. Note how many seconds are
  missing, if any.
- **Change the microphone or gain after previewing, then record.** Expected: no "device busy"
  error.
- **Discard:** while recording, press Discard once. Expected: it asks "Confirm discard" and goes
  back after 5 s. Do not confirm.
- **Close the window while recording,** then reopen the app and the project. Expected: the session
  is listed and exports normally.
- **Camera already in use:** start the Camera app, then try to record in ReactionStudio. Expected:
  a clear error, not a hang.

Write down anything odd:
- the dropped-frame count;
- error banners;
- stutter in the preview;
- sound glitches;
- the app's memory use (Task Manager);
- how warm the laptop gets.

## 5. Export (and optional transcription)
On **Export**, choose Reaction video and Combined video. Leave "Subtitles in the video" off unless
you transcribed. Press **Start export** and note how long each job takes.

Expected:
- `exports\reaction.mp4` plays your camera and voice, without the paused stretches of the session.
- `exports\combined.mp4` plays the video with your camera in a corner.
- combined.mp4 has three audio tracks: 1 both mixed (plays by default: your voice in front, the
  video's sound in the background), 2 video only, 3 your voice only. Check this in a player that lets you choose the audio track: VLC (Audio → Audio
  Track) or mpv (`--aid=1|2|3`).
- In combined.mp4, the video freezes where you paused it and jumps where you seeked, exactly as you
  saw it while recording, and the 2× stretch plays at 2×.

Optional: press **Transcribe** with the `base` model. The model downloads only if "Allow
downloading speech models when needed" is on in Settings. Then export the combined video again
with subtitles on, and check the subtitles match what you said and when.

### 5b. Video encoders, styled picture-in-picture, subtitles and archives (Plan 4)
1. On **Export**, open "Video encoder". Expected: Automatic, Software (x264) and `h264_mf`. Export
   Combined video with `h264_mf` and with Software and note both times. Expected: both play.
2. In **Studio**, set the picture-in-picture to Circle with a 6 px border and Shadow, zoom the camera
   to 150 %, save it as preset "Test", switch to Split screen, apply "Test" again, and export.
   Expected: the export shows the circle with border and shadow, framed as in the editor.
3. If you transcribed: on **Export**, edit a cue's text, split one, merge two, make the text yellow
   at the top, save the style, and export with subtitles. Expected: the edits and the style show in
   the export; transcribing again keeps the edits.
4. On **Projects**: **Duplicate**, then **Archive…** with "Include the original video in archives"
   ticked, then **Restore…** the zip. Expected: the copy and the restored project open and export.

### 5c. Plan 4b fixes
Fixes from the first hardware feedback (Plan 4b, 2026-12-17); check each and note PASS/FAIL:
- **Preview PiP:** pick a circle or rounded shape with a border and shadow in the Studio: the
  live preview shows the same shape, border and shadow as the exported file.
- **Audio tracks:** in the exported `combined` file the first audio track is "Commentary +
  Original" and is the default; then "Original Audio", then "Commentary". In the mix your voice is
  clearly louder than the video's sound (the original plays 6 dB lower and ducks 18 dB while you speak).
- **Transcription on by default:** after Stop, a transcription job starts by itself (Settings → "Transcribe each recording when it stops").
  If the Whisper model is missing and downloads are off, the
  message says so with a button to Settings.
- **Quiet microphone:** with the microphone input turned far down, a warning appears after about
  5 s of recording or preview, and goes when you speak up.
- **Full screen:** in full screen the header says "Press Esc to leave full screen", and Esc
  leaves it.
- **One export at a time:** while an export runs, Start export is greyed out.
- **Log file:** Settings shows where the log file is; attach it to a problem report.
- **Blocked folder (Windows):** if Controlled folder access is on and blocks the app, Create
  shows a message that names Controlled folder access, gives the steps to allow the app, and has a
  "Choose projects folder" button; the chosen folder is used from then on (Settings shows it).

## 6. A/V sync (clap test)
1. Record a short session (about 20 s): play the video, then clap three times in front of the
   camera, about two seconds apart.
2. Export the reaction video and step through it frame by frame around each clap (in mpv, `.`
   steps forward one frame; in VLC, `E`).
3. Compare the frame where your hands meet with the start of the clap's sound. An audio editor such
   as Audacity shows the sound's start exactly.

Expected: within 40 ms (about one frame at 30 fps) for all three claps, and the same direction each
time.

## 6b. Optional: two-hour recording with the real camera and microphone
Only with the laptop plugged in and two free hours. The lab runs the scripted soak test with test
devices (`docs/benchmarks/soak-2026-12.md`); this step is the same idea with your real devices.
1. In the app, create a project from a video at least two hours long (or loop a shorter one by
   seeking back to the start when it ends).
2. Record for two hours. Five minutes in, note the app's memory use in Task Manager (Details tab, `reactionstudio-app.exe`, Memory); note it again just
   before you stop.
3. Stop, then export Combined video.

Expected: no error banner during the recording; memory at the end is less than 64 MB above the
five-minute value; the session's camera and microphone files cover the whole two hours; the export
completes and plays to the end.

## 7. The installer (per user, no administrator)
In PowerShell, in the folder with the downloads:
```powershell
powershell -ExecutionPolicy Bypass -File .\test-install.ps1 `
  -Setup .\ReactionStudio_0.1.0_arm64-setup.exe -Zip .\ReactionStudio_0.1.0_arm64-portable.zip
```
It installs silently for your user, runs the installed CLI with a minimal PATH, compares the
installed files with the ZIP, and uninstalls.

Expected:
- every line PASS;
- no administrator prompt appears at any point.

## 8. Report
Send back the `rs-hwtest-cli` folder: `report.md` and the JSON files, no media needed. Then fill in:

| Item | Result |
|---|---|
| SmartScreen prompt seen; "Run anyway" worked | yes / no |
| `diagnostics` (aarch64, GPL, ABI ok, libx264), `devices list` | PASS / FAIL, ids seen |
| CLI 60 s recording (`report.md`) | PASS / FAIL, dropped frames, camera/mic start lag |
| App session 10 min | PASS / FAIL, notes |
| Stage stays in place on resize/maximise | PASS / FAIL |
| Edge cases (4b): mid-play 2×, cold start lag, device change, discard, close, camera in use | PASS / FAIL each, seconds of missing speech |
| Mirror affects the preview only | PASS / FAIL |
| Export times (reaction, combined) | seconds |
| combined.mp4: 3 tracks, track 1 (mix) default, freezes/seeks/2× right | PASS / FAIL |
| Clap offsets (ms, three claps) | |
| Transcription (optional) | PASS / FAIL / NOT EXECUTED |
| Encoders listed; "encoder auto" line; export time with h264_mf and software (5b) | PASS / FAIL, seconds |
| Styled PiP, presets, split screen (5b) | PASS / FAIL |
| Subtitle edits and style in the export (5b) | PASS / FAIL / NOT EXECUTED |
| Duplicate, archive with video, restore (5b) | PASS / FAIL |
| Two-hour soak (optional, 6b) | PASS / FAIL / NOT EXECUTED |
| Installer test (`test-install.ps1`), no admin prompt | PASS / FAIL |
| Memory and heat | notes |
