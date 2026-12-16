//! The stage: a native drawing surface in the app window where Rust paints video frames.
//! Frames never cross the webview IPC (spec §3, ADR-0005).
use rs_media::slot::FrameSlot;
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, AtomicU64};

#[cfg(target_os = "linux")]
mod linux;

/// Thread-safe handle to the stage. The native widget itself lives on the UI thread.
#[derive(Clone, Default)]
pub struct Stage {
    slot: Arc<FrameSlot>,
    /// New frames painted so far.
    pub painted: Arc<AtomicU64>,
    /// Current height of the drawing area in pixels.
    pub area_height: Arc<AtomicI32>,
    /// Centre pixel (R, G, B) of the area as last read back from the screen (selftest only).
    #[cfg(feature = "selftest")]
    pub center_rgb: Arc<std::sync::Mutex<Option<[u8; 3]>>>,
}

impl Stage {
    /// Add the drawing area to `window`. Must run on the main (UI) thread.
    pub fn attach<R: tauri::Runtime>(window: &tauri::WebviewWindow<R>) -> tauri::Result<Stage> {
        let stage = Stage::default();
        #[cfg(target_os = "linux")]
        linux::attach(window, &stage)?;
        #[cfg(not(target_os = "linux"))]
        let _ = window;
        Ok(stage)
    }

    pub fn slot(&self) -> Arc<FrameSlot> {
        self.slot.clone()
    }
}
