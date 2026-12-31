# Known issues in Beta 1

This is a beta. It has been built and tested automatically in a lab (Debian 13 container, Windows
11 x64 virtual machine) and used by hand on three machines. Tests with simulated cameras are not
proof of behaviour on real hardware. Details per platform: [PLATFORM_SUPPORT.md](../PLATFORM_SUPPORT.md).

## Not supported

- macOS, Android, iOS.
- Processors without AVX (before about 2012): transcription stops. The app does not check for it.
- H.265 and AV1 export: H.264 only.
- Live transcription while recording.
- Hearing your processed voice live while recording. **Listen** plays a short processed excerpt
  afterwards instead.

## Tested little or not at all

- **Audio/video sync on real hardware** has not been measured with a clap test on any machine. It
  is measured in the lab with a simulated camera only.
- **Windows ARM64**: built by cross-compilation, partly run on one Snapdragon laptop. Its camera
  delivered about 17 frames per second where 30 were requested; exports stayed in sync.
- **Windows x64**: tested in a virtual machine with simulated devices, not with a real camera.
- **AppImage**: checked for missing libraries, not run on distributions other than Debian.
- **Painted subtitles**, the **text size** setting and the **commentary language** choice are new
  in this release and have been checked by automated tests only.
- **Windows video area**: this release changed when the video area repaints. The change passed
  compilation and the automated tests on Windows; it was not watched running in a desktop session.

## Known problems

- **Language detection** still confuses close languages with the small models: on one Catalan
  recording `base` detected Spanish and `small` detected Catalan. Choose the language yourself.
- **The model recommendation looks at speed only**, not at how well a model handles your
  language. For languages other than English prefer `small` when your computer can run it.
- **The speed figures are estimates** for continuous speech. Real recordings with pauses are
  faster (about 3× faster than the figure on the recordings we measured).
- **Live camera preview uses a noticeable share of one processor core** (about 25 % for painting,
  20 % for capture on a Ryzen 7 laptop).
- **Painted subtitles** do not support scripts that need shaping (Arabic, Indic) or right-to-left
  text.
- **Green frames in some Linux players** while a subtitle track is shown (GStreamer with AMD
  graphics-card decoding). Not caused by the file; painted subtitles avoid it.
- **Linux: the first second or two of commentary can be silent.** In the lab the microphone's
  first audio arrived up to 1.8 s after the first camera frame. Exports stay in sync.
- **The panel drawer's height is stored in pixels** and does not follow the text size setting.
- **Windows**: cameras are opened through DirectShow only; two cameras with the same name cannot be
  told apart. The packages are not code-signed.
- **No automatic updates.** Install a new package over the old one.
