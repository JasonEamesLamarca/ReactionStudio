//! Command implementations. Each takes `&AppState` and plain values, so they run without a
//! window; `lib.rs` exposes them to the UI as Tauri commands of the same name.
pub mod devices;
pub mod export;
pub mod mixpreview;
pub mod models;
pub mod player;
pub mod project;
pub mod record;
pub mod settings;
pub mod subtitles;
