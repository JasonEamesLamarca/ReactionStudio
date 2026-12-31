# Changelog

## Beta 1 (0.1.0-beta.1), 2026-12-31

First public release. Linux x86-64 (`.deb`, AppImage) and Windows x64 and ARM64 (installer,
portable zip). See [docs/known-issues.md](docs/known-issues.md).

### What is in it

- Recording: the video plays while camera and microphone are captured; every play, pause, seek and
  speed change is journaled and reproduced in the export. Pause, restart and discard a recording.
- Export: `reaction.mp4` (camera and voice) and `combined.mp4` (the video as watched, the camera on
  top, three audio tracks). Hardware H.264 encoders when they work (NVENC, VAAPI, AMF, Media
  Foundation), otherwise x264.
- Layouts: picture-in-picture (rectangle, rounded, circle; border, shadow, zoom and pan; presets),
  side by side, split screen, reaction only, original only.
- Audio: mix with ducking and loudness target; voice clean-up at export (echo removal against the
  sound that was played, noise reduction, rumble filter, levelling, optional EQ); Listen preview.
- Subtitles: local Whisper transcription (`tiny`, `base`, `small`), an editor, styles; export as a
  track, painted into the picture, or SRT, VTT, ASS files.
- Speech models: the app measures them on the computer and recommends one; install from the
  internet or from local files.
- One window with a native menu bar, a new-project wizard, panels in a drawer.
- Projects: duplicate, archive to zip, restore.
- Interface in English, Spanish, Catalan and French; three text sizes.
- `reactionstudio` command line for everything above.

### Changed since the last test build (2026-12-30)

- Automatic language detection listens to speech from the whole recording, not the first phrase.
- The language you speak can be chosen in the new-project wizard and in Settings.
- Whisper runs one thread per processor core the program may use (it was one per logical
  processor, which made transcription up to six times slower when a core was busy).
- The video area repaints only when there is a new frame or its size changed; before, it kept one
  processor core busy all the time.
- Subtitles can be painted into the picture.
- Interface text is 75 % of the system size by default, with a Text size setting.
- Transcription runs on processors with AVX but without AVX2 (2012-era Intel).
- The Linux packages work with libva 2.20 (Ubuntu 24.04, Pop!_OS 24.04).
