//! Audio processing for commentary: voice activity detection, sidechain ducking,
//! loudness measurement/normalisation and true-peak limiting, and the voice chain (spec §9):
//! filters, clipping detection.
pub mod aec;
pub mod clip;
pub mod denoise;
pub mod duck;
pub mod dynamics;
pub mod filters;
pub mod loudness;
pub mod vad;
pub mod voice;
