# ADR-0008: Hardware H.264 encoders, probed at runtime, with a libx264 fallback

- Status: Accepted (2026-12-16, Plan 4)

## Context
Spec §15 asks for hardware video acceleration (NVENC, VA-API, Quick Sync, AMD, Media Foundation)
with "reliable CPU fallback paths", and says "do not assume that hardware acceleration is available
merely because a compatible GPU is detected. Probe actual codec and encoder capabilities at runtime."
Until Plan 4 our FFmpeg builds (ADR-0001, ADR-0007) had no hardware encoders. The lab has no GPU.

## Decision
- **FFmpeg configure flags** (both still `--enable-gpl --enable-libx264`, never `--enable-nonfree`;
  the scripts check `CONFIG_NONFREE 0` and that each encoder below is configured):
  - Linux (`scripts/build-ffmpeg.sh`): `--enable-ffnvcodec --enable-nvenc --enable-vaapi` →
    `h264_nvenc`, `h264_vaapi`.
  - Windows x64 and ARM64 (`scripts/build-ffmpeg-windows.sh`): `--enable-ffnvcodec --enable-nvenc
    --enable-amf --enable-mediafoundation` → `h264_nvenc`, `h264_amf`, `h264_mf`.
- **Sources** (pinned in `scripts/ffmpeg-sources.sha256`, shipped in every package):
  - nv-codec-headers n12.1.14.1 (commit `7c8e7fc7`), MIT, headers only. FFmpeg 9.1 accepts
    ≥ 12.1.14.0 (also 12.0.16.1 and 11.1.5.3 lines); the oldest accepted line keeps the minimum NVIDIA
    driver low: 530.41.03 (Linux) / 531.61 (Windows), per its README.
  - AMD AMF v1.5.3 (commit `57ee0cfb`), `amf/public/include` only, MIT. FFmpeg 9.1 needs ≥ 1.5.2.
  - libva 2.20.0 (MIT), pinned release tarball built by `scripts/build-libva.sh` into `/opt/rs-libva`
    for compiling only (DRM only, no libva-x11); at runtime the `.deb` needs `libva2` and
    `libva-drm2`, both ≥ 2.20. Changed 2026-12-29: built against the build system's `libva-dev`
    (2.22), libavutil called `vaMapBuffer2` (new in 2.21) and failed on Pop!_OS 24.04 (libva 2.20)
    with an undefined symbol. `scripts/check-libva-symbols.sh` now fails the FFmpeg build and the
    packaging when anything uses a VA-API function that libva 2.20 lacks.
- **Licences:** NVENC and AMF are not in FFmpeg's nonfree lists (FFmpeg 9.1 `configure`); both load
  the vendor driver at runtime (`nvenc_deps_any="libdl LoadLibrary"`, `amf_deps_any` the same).
  Media Foundation loads `mfplat.dll` at runtime (`mfenc.c`: `dlopen("mfplat.dll")` outside UWP),
  so Windows N editions without the Media Feature Pack still start; they only lose `h264_mf`.
  The AMF headers carry AMD's notice that it grants no codec patent licence; patents for H.264 are
  the same question as for x264 (ADR-0001) and are not changed by this decision.
- **Probe rule:** an encoder is "usable" only if, on this machine, it opened and encoded 10 frames of
  320×240 at 30 fps into at least one packet (`rs_media::hwenc::probe`, cached per process).
  `h264_mf` runs with `hw_encoding=1` (FFmpeg's option "Force hardware encoding"), so Windows'
  software H.264 MFT never counts as hardware. Media Foundation is fed NV12 whenever FFmpeg offers
  it (Plan 4d): FFmpeg's `h264_mf` lists yuv420p as well, but winarm-laptop's Qualcomm hardware MFT
  accepts NV12 and P010 only, and with yuv420p the probe failed with "format negotiation failed
  (1/0)" (seen with `RS_FFMPEG_LOG=verbose`). Other hardware encoders keep yuv420p when offered.
- **Quality rule:** hardware encoders get a bit rate, not a CRF: target `w*h*fps*0.1` bit/s
  (1080p30 ≈ 6.2 Mb/s), `maxrate` 1.5× the target, GOP 2 s. libx264 keeps `crf`/`preset`.
- **Fallback:** export setting `encoder` = `Auto` (default: first usable hardware encoder, else
  libx264), `Software`, or a named encoder. Any open or encode error from a hardware encoder ends in a
  libx264 re-run of the same export and a warning naming the encoder and the error. Recording stays
  libx264 (Plan 4b may revisit).
- Quick Sync on Linux is reached through VA-API (Intel's iHD driver); a separate libvpl/QSV path is
  not built.

## Consequences
- The lab can prove only that the encoders are compiled in, that the probe reports them unusable
  without a GPU, and that every fallback path produces a valid file. Real hardware encoding is first
  proven on linux-laptop (NVENC on the RTX 5060, VA-API on the AMD iGPU) and winarm-laptop (Media Foundation).
- The `.deb` gains a dependency on libva; the AppImage bundles libva (it loads the system's driver).
