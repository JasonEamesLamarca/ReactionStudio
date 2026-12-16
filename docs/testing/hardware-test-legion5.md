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
(step 6 covers it). The folder `~/rs-hwtest-cli` holds `report.md`, the JSON outputs and the files
the script made.

## 3. App session: 10 minutes with pauses, seeks and a 2× section
1. Start ReactionStudio from the applications menu.
2. **Projects:** create a project from the video (type the path, or use "Choose video…").
3. **Studio:** pick the camera and microphone. Check the preview moves and the level meter reacts to
   your voice. Turn on "Mirror camera preview" and check that only the preview is mirrored.
4. Press **Record**, then **Play**. Over about 10 minutes:
   - pause the video twice for a few seconds while you keep talking;
   - seek backwards once and forwards once with the position bar;
   - play one stretch of at least 30 s at 2×;
   - use "Pause recording" once, then resume.
5. Press **Stop**. Expected: the REC indicator goes away, no error banner, and the session appears
   on the Export page.
6. While recording, switch to the Export and Settings pages: the REC indicator stays visible in
   the header.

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
On **Export**, choose Reaction video and Combined video, and leave "Subtitles in the video" off
unless you transcribed. Press **Start export** and note how long each job takes.

Expected:
- `exports/reaction.mp4` plays your camera and voice, without the paused stretches of the session.
- `exports/combined.mp4` plays the video with your camera in a corner. It has three audio tracks
  (video only, your voice only, both mixed) and track 3 plays by default. Check this in a player
  that lets you choose the track, such as mpv: `mpv --aid=1|2|3`.
- In combined.mp4, the video freezes where you paused it and jumps where you seeked, exactly as you
  saw it while recording, and the 2× stretch plays at 2×.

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
| combined.mp4: 3 tracks, track 3 default, freezes/seeks/2× right | PASS / FAIL |
| Clap offsets (ms, three claps) | |
| Transcription (optional) | PASS / FAIL / NOT EXECUTED |
| Memory and heat | notes |
