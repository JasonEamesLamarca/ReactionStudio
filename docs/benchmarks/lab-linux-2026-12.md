# Render benchmark: lab Linux, December 2026

Command: `BENCH_DIR=/work/bench cargo bench -p rs-cli --bench render` (release build), commit
`2e55628`, run 2026-12-16. Log in the lab: `/work/logs/t13-bench.log`.

Machine: lab-host lab environment `rs-dev`, Debian 13 LXC, 4 vCPU, 8 GiB RAM (host: Ryzen 9 5900X,
shared with other guests, so times vary from run to run). Rust 1.100.1, FFmpeg 9.1 + x264
(GPL build).

Workload per length:
- source: generated 1920x1080 30 fps H.264 barcode clip with 48 kHz stereo audio;
- session: simulated recording of the same length (640x360 30 fps camera, 48 kHz mono mic with
  1 kHz beeps), play from start, no pauses;
- measured: `reactionstudio render` (default settings: PiP bottom-right, x264 `medium`, CRF 20),
  which writes `reaction.mp4` and then `combined.mp4` (three audio tracks), without subtitles.

| length | fixture gen | sim record | render (reaction + combined) | real-time factor | peak RSS (render) | reaction.mp4 | combined.mp4 |
|---|---|---|---|---|---|---|---|
| 2 min | 16.7 s | 2.3 s | 28.3 s | 4.24x | 531 MiB | 0.8 MiB | 7.0 MiB |
| 10 min | 81.0 s | 12.4 s | 133.7 s | 4.49x | 543 MiB | 4.2 MiB | 34.9 MiB |

Real-time factor = media length / render wall time. Peak RSS = the render process's `ru_maxrss`
from `wait4` (same counter as VmHWM).

**Memory is bounded:** peak RSS at 10 min / 2 min = 543 / 531 = **1.02** (plan limit ≤ 1.2).

Caveats:
- One run per length; no variance measured.
- The synthetic barcode source compresses far better than real footage, so x264 is faster here than
  on real video and file sizes are not representative.
- No speed target was set (plan: report, don't invent targets). Hardware-encoder paths are not
  measured (Plan 3).
- Not measured: transcription speed (whisper `base` on 4 threads); the end-to-end test only shows it
  works on a 10 s clip.
