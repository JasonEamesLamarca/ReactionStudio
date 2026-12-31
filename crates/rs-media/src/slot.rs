//! Latest-frame hand-off from a producer (decoder, camera) to a painter. `put` never blocks on the
//! painter: an unpainted frame is replaced and counted as dropped (preview quality gives way, §19).
use rs_core::time::Ns;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// A picture in cairo's native ARGB32 layout: bytes B, G, R, A per pixel (little-endian),
/// `stride` bytes per row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgraFrame {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub data: Vec<u8>,
    pub pts: Ns,
}

impl BgraFrame {
    /// A black, opaque frame.
    pub fn new(width: u32, height: u32, pts: Ns) -> BgraFrame {
        let stride = width as usize * 4;
        let mut data = vec![0u8; stride * height as usize];
        for px in data.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        BgraFrame {
            width,
            height,
            stride,
            data,
            pts,
        }
    }
}

#[derive(Debug, Default)]
pub struct FrameSlot {
    cur: Mutex<Option<BgraFrame>>,
    dropped: AtomicU64,
}

impl FrameSlot {
    pub fn new() -> FrameSlot {
        FrameSlot::default()
    }

    /// Replace the pending frame.
    pub fn put(&self, f: BgraFrame) {
        let old = self.cur.lock().unwrap_or_else(|e| e.into_inner()).replace(f);
        if old.is_some() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// The newest frame not yet taken.
    pub fn take_latest(&self) -> Option<BgraFrame> {
        self.cur.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    /// Whether a frame is waiting to be taken.
    pub fn has_pending(&self) -> bool {
        self.cur.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// Frames replaced before anyone took them.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}
