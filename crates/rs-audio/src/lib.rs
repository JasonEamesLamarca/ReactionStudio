//! Audio processing for commentary: voice activity detection, sidechain ducking,
//! loudness measurement/normalisation and true-peak limiting.
pub mod duck;
pub mod loudness;
pub mod vad;
