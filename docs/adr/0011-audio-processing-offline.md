# ADR-0011: Voice processing runs offline at export, in pure Rust

- Status: Accepted (2026-12-20, Plan 5)

## Context
Spec §9 asks for automatic gain control, noise suppression, acoustic echo cancellation "using the
actual playback signal as a reference where technically supported", high-pass filtering, optional
EQ, compression, clipping detection, headphone advice when echo cannot be removed, a clean microphone
recording kept apart from the processed audio, and a mixer with live preview. Spec §10 lets track 2
(Commentary) carry optional speech enhancement and noise suppression; track 1 stays unprocessed.

The usual library, webrtc-audio-processing, is C++ built with meson: one more native build for
Windows x64/ARM64 and later Android, iOS and macOS. RNNoise needs model weights (no model files in
the repository) and was trained on real speech, so the lab's synthetic tests could not show what it
does.

## Decision
- The voice is processed **when exporting**, not while recording. `mic.mkv` stays the clean recording
  (never changed, spec §14). Processing is deterministic and tested in the lab on synthetic signals.
- The echo reference is **track 1**: the original exactly as the player played it, pauses and speed
  changes included, on the same output timeline as the aligned microphone. The remaining delay
  (output buffer, speaker to microphone) is found by GCC-PHAT; a partitioned-block frequency-domain
  NLMS filter (200 ms) removes the echo, followed by a mild residual-echo suppressor.
- Chain: high-pass 80 Hz → echo cancellation → noise reduction (STFT Wiener filter, minimum-
  statistics noise estimate) → optional 3-band EQ → AGC (voiced frames only) → compressor. All own
  code in `rs-audio`, with `realfft` (MIT/Apache-2.0) for FFTs. Every stage can be switched off; all
  off gives the old track 2 bit for bit.
- Voice activity (ducking) is detected on the processed voice, so echo of the original no longer
  ducks the original.
- Clipping is counted on the raw microphone, live while recording and again at export.
- The mixer's "Listen" renders a few seconds of the export chain and plays them; there is no live
  processed monitor while recording (the user hears their own voice acoustically).

## Consequences
- What the user hears while recording is unprocessed; only exports and Listen are processed.
- Non-linear speaker distortion, a moving laptop or very loud playback leave residual echo; the
  export then warns "use headphones next time". Real speakers and microphones are not tested until
  the owner's hardware session (spec §20).
- Exports take longer: two passes over the microphone and the FFT work (measured in the lab).
