//! The commentary voice chain (spec §9): high-pass → echo cancellation (reference: the original as
//! played) → noise reduction → optional EQ → AGC → compressor. Clipping is counted on the raw
//! microphone first, whatever the settings. Everything off returns the input unchanged.
use crate::aec::{EchoCanceller, EchoReport, estimate_delay};
use crate::clip::{ClipReport, detect_clipping};
use crate::denoise::Denoiser;
use crate::dynamics::{Agc, AgcParams, Compressor, CompressorParams};
use crate::filters::{Eq, EqParams, HighPass};
use crate::vad::VadParams;
use serde::{Deserialize, Serialize};

/// Echo tail the canceller covers.
pub const ECHO_FILTER_MS: u32 = 200;
/// Longest acoustic + output delay searched.
pub const ECHO_SEARCH_MS: u32 = 500;
/// Seconds of signal used to find the delay.
pub const DELAY_WINDOW_S: u32 = 60;
/// The canceller runs only when the microphone correlates at least this much with the reference at
/// the found delay (an unrelated reference reads ~0.01; reverberant echo can read well under 0.3).
pub const AEC_RUN_MIN: f32 = 0.15;
/// Seconds the canceller adapts over before the real pass (see [`VoiceChain::warm_up`]).
pub const WARM_UP_S: u32 = 20;
const HIGHPASS_HZ: f32 = 80.0;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct VoiceSettings {
    /// Master switch: off = track 2 is the microphone as recorded.
    pub enabled: bool,
    pub highpass: bool,
    pub echo_cancel: bool,
    pub noise_reduction: bool,
    /// Most the noise reduction takes away (dB).
    pub noise_reduction_db: f32,
    pub eq: EqParams,
    pub agc: bool,
    pub agc_params: AgcParams,
    pub compressor: bool,
    pub compressor_params: CompressorParams,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        VoiceSettings {
            enabled: true,
            highpass: true,
            echo_cancel: true,
            noise_reduction: true,
            noise_reduction_db: 12.0,
            eq: EqParams::default(),
            agc: true,
            agc_params: AgcParams::default(),
            compressor: true,
            compressor_params: CompressorParams::default(),
        }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct VoiceReport {
    pub clipping: ClipReport,
    /// Present when the echo canceller ran.
    pub echo: Option<EchoReport>,
}

/// The echo delay (samples) and its correlation, to give [`VoiceChain::new`]: `Some` when echo
/// cancellation is on, the reference plays and the microphone hears it. Uses the first
/// [`DELAY_WINDOW_S`] seconds given.
pub fn echo_delay(mic: &[f32], reference: &[f32], sr: u32, s: &VoiceSettings) -> Option<(usize, f32)> {
    if !(s.enabled && s.echo_cancel) {
        return None;
    }
    let n = mic.len().min(reference.len()).min((DELAY_WINDOW_S * sr) as usize);
    estimate_delay(&mic[..n], &reference[..n], sr, ECHO_SEARCH_MS)
        .filter(|(_, c)| *c >= AEC_RUN_MIN)
}

/// Streaming chain, mono. `process` + `finish` return exactly as many samples as went in, aligned.
pub struct VoiceChain {
    sr: u32,
    enabled: bool,
    clip: ClipReport,
    hp: Option<HighPass>,
    aec: Option<EchoCanceller>,
    dn: Option<Denoiser>,
    dn_skip: usize,
    eq: Eq,
    agc: Option<Agc>,
    comp: Option<Compressor>,
    taken: usize,
    emitted: usize,
}

impl VoiceChain {
    /// `echo`: delay and correlation from [`echo_delay`]; `None` = no echo cancellation.
    pub fn new(sr: u32, s: &VoiceSettings, vad: &VadParams, echo: Option<(usize, f32)>) -> Self {
        let on = s.enabled;
        let dn = (on && s.noise_reduction).then(|| Denoiser::new(sr, s.noise_reduction_db));
        VoiceChain {
            sr,
            enabled: on,
            clip: ClipReport::default(),
            hp: (on && s.highpass).then(|| HighPass::new(sr, HIGHPASS_HZ)),
            aec: echo
                .filter(|_| on && s.echo_cancel)
                .map(|(d, c)| EchoCanceller::new(sr, ECHO_FILTER_MS, d).with_correlation(c)),
            dn_skip: dn.as_ref().map_or(0, |d| d.latency()),
            dn,
            eq: Eq::new(sr, &if on { s.eq } else { EqParams::default() }),
            agc: (on && s.agc).then(|| Agc::new(sr, &s.agc_params, vad)),
            comp: (on && s.compressor).then(|| Compressor::new(sr, &s.compressor_params)),
            taken: 0,
            emitted: 0,
        }
    }

    /// Let the echo canceller converge on the first [`WARM_UP_S`] seconds of `mic` and `reference`
    /// (the same signals `process` gets next), so echo is removed from the start. No-op without
    /// echo cancellation.
    pub fn warm_up(&mut self, mic: &[f32], reference: &[f32]) {
        let Some(a) = self.aec.as_mut() else { return };
        let n = mic.len().min(reference.len()).min((WARM_UP_S * self.sr) as usize);
        let mut x = mic[..n].to_vec();
        if self.hp.is_some() {
            HighPass::new(self.sr, HIGHPASS_HZ).process(&mut x);
        }
        a.warm_up(&x, &reference[..n]);
    }

    fn after_aec(&mut self, x: Vec<f32>, last: bool) -> Vec<f32> {
        let mut y = match self.dn.as_mut() {
            Some(d) => {
                let mut y = d.process(&x);
                if last {
                    y.extend(d.flush());
                }
                let k = self.dn_skip.min(y.len());
                self.dn_skip -= k;
                y.drain(..k);
                y
            }
            None => x,
        };
        self.eq.process(&mut y);
        if let Some(a) = self.agc.as_mut() {
            a.process(&mut y);
        }
        if let Some(c) = self.comp.as_mut() {
            c.process(&mut y);
        }
        y
    }

    /// `reference`: the original as played, same length as `mic` (ignored without echo cancellation).
    pub fn process(&mut self, mic: &[f32], reference: &[f32]) -> Vec<f32> {
        detect_clipping(mic, self.taken, &mut self.clip);
        self.taken += mic.len();
        if !self.enabled {
            self.emitted += mic.len();
            return mic.to_vec();
        }
        let mut x = mic.to_vec();
        if let Some(h) = self.hp.as_mut() {
            h.process(&mut x);
        }
        if let Some(a) = self.aec.as_mut() {
            x = a.process(&x, reference);
        }
        let y = self.after_aec(x, false);
        self.emitted += y.len();
        y
    }

    /// The tail and the report.
    pub fn finish(mut self) -> (Vec<f32>, VoiceReport) {
        let mut y = Vec::new();
        if self.enabled {
            let x = self.aec.as_mut().map_or_else(Vec::new, |a| a.flush());
            y = self.after_aec(x, true);
        }
        y.truncate(self.taken - self.emitted);
        let report = VoiceReport {
            clipping: self.clip,
            echo: self.aec.as_ref().map(|a| a.report()),
        };
        (y, report)
    }
}

/// Whole-buffer convenience over [`VoiceChain`]: mono in, mono out, same length.
pub fn process_voice(
    mic: &[f32],
    reference: Option<&[f32]>,
    sr: u32,
    s: &VoiceSettings,
    vad: &VadParams,
) -> (Vec<f32>, VoiceReport) {
    let delay = reference.and_then(|r| echo_delay(mic, r, sr, s));
    let mut c = VoiceChain::new(sr, s, vad, delay);
    if let Some(r) = reference {
        c.warm_up(mic, r);
    }
    let mut y = c.process(mic, reference.unwrap_or(&[]));
    let (tail, rep) = c.finish();
    y.extend(tail);
    (y, rep)
}
