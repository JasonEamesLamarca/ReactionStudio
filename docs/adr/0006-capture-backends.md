# ADR-0006: Camera through libavdevice, microphone through cpal

- Status: Accepted (2026-12-16)

## Context
Spec §6 needs live camera and microphone capture stamped on one session clock, on Linux now and on
Windows and macOS in Plan 3. We already link a GPL FFmpeg build (ADR-0001) for decoding and encoding.
The capture layer must hand the recorder (`rs_session::capture::{VideoCapture, AudioCapture}`)
timestamped frames and chunks, and must report device loss as an error rather than stalling.

## Decision
- **Camera:** libavdevice, through `ffmpeg-next`. On Linux the `video4linux2` input, asked for YUYV,
  or MJPEG when the camera offers only that, at 1280x720 30 fps when offered (else the largest size
  up to 1920x1080). Devices are listed by probing `/dev/video*` nodes with V4L2 ioctls
  (`rs_capture::devices`). Frames are stamped on the session clock when they arrive
  (`rs_capture::timing::Mapper`), not with the driver's timestamps, so all devices share one clock.
- **Microphone:** cpal (ALSA host on Linux), 48 kHz mono requested, gain applied in software,
  chunks stamped on the session clock the same way. Device ids are `alsa:<pcm>`.
- **Test devices:** a moving test pattern (`test`) and, with `RS_TEST_DEVICES=1` in the app, a
  barcode camera (`test-barcode`) whose frames carry their session frame index, used by the
  end-to-end sync check (`rs-sync-check`). They are never listed unless asked for.
- **Windows and macOS (Plan 3):** the same two traits. Camera through libavdevice `dshow` on Windows
  and `avfoundation` on macOS (both in our FFmpeg build); microphone through cpal's WASAPI and
  CoreAudio hosts. A native capture API (Media Foundation, AVFoundation directly) is the fallback if
  libavdevice's camera inputs prove unreliable on the test laptops.

## Consequences
- One capture path per platform family, mostly shared code; the recorder and its tests do not know
  which backend is behind a trait.
- Stamping on arrival adds the driver and USB latency to the camera timestamps (typically one frame).
  The A/V sync check on hardware (clap test, `docs/testing/hardware-test-legion5.md`) measures what
  is left; if it is consistent, a per-device offset can be added later.
- In the lab, the microphone's first audio has been seen up to 1.8 s after the camera's first frame
  (PulseAudio null sink). Exports honour each device's own start time, so sync is kept, but the start
  of the commentary can be silent. To be measured on hardware.
- cpal on Linux uses ALSA directly; on PulseAudio or PipeWire systems it goes through their ALSA
  plugins. The probe of ALSA and JACK devices prints noise on stderr on machines without sound cards.

## Windows (Plan 3, as built)
- **Camera:** libavdevice `dshow`. Devices are listed with `avdevice_list_input_sources`; ids are
  `dshow:<friendly name>`. Opening asks for 1280x720 at 30 fps and falls back to the device's default
  format; dshow picks the matching pin. No Media Foundation format enumeration: a camera without
  720p30 records at whatever its default is, and two cameras with the same friendly name cannot be
  told apart.
- **Microphone:** cpal's WASAPI host (the default on Windows); ids are cpal's device ids (`devices list`
  prints them with the device name; `--mic` accepts either).
- **Test devices:** the camera test pattern as on Linux, and a software test microphone (`test`,
  a paced synthetic tone through the same chunking, stamping and gain as a device) instead of the
  Linux PulseAudio null sink. Both are listed only with `RS_TEST_DEVICES=1` (or `--camera test` /
  `--mic test` in the CLI).
- Evidence: Windows 11 x64 VM, which has no camera and no audio endpoint: the workspace tests, app
  command tests and the WebDriver end-to-end run (3 of 3, camera timing error at most 19.9 ms) all use
  the test devices. dshow and WASAPI on real hardware: not tested yet; the first run is the
  jasonyoga checklist (`docs/testing/hardware-test-jasonyoga.md`). The Media Foundation fallback
  stays the plan if dshow proves unreliable there.

## Evidence
Lab only (no camera in the lab): `crates/rs-capture/tests/` (test pattern, virtual microphone through
a private PulseAudio null sink), `apps/desktop/src-tauri/tests/commands.rs`, and the WebDriver
end-to-end run (`apps/desktop/e2e/`, 3 of 3 runs: camera timing error at most 20.8 ms, source frame
within one frame). Real cameras and microphones: not tested yet (spec §20).
