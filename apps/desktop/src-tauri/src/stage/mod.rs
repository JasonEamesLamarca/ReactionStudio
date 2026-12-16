//! The stage: a native drawing surface in the app window where Rust paints video frames.
//! Frames never cross the webview IPC (spec §3, ADR-0005).
use rs_export::layout::{Layout, crop_rect, halves, pip_rect};
use rs_media::slot::{BgraFrame, FrameSlot};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64};

pub mod geometry;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

/// Thread-safe handle to the stage. The native widget itself lives on the UI thread.
#[derive(Clone, Default)]
pub struct Stage {
    slot: Arc<FrameSlot>,
    /// New frames painted so far.
    pub painted: Arc<AtomicU64>,
    /// Current height of the drawing area in pixels.
    pub area_height: Arc<AtomicI32>,
    /// Whether the drawing area is shown (the UI hides it outside the Studio view).
    pub visible: Arc<AtomicBool>,
    /// Centre pixel (R, G, B) of the area as last read back from the screen (selftest only).
    #[cfg(feature = "selftest")]
    pub center_rgb: Arc<std::sync::Mutex<Option<[u8; 3]>>>,
    /// Top of the webview in the window's client area, in pixels, as last measured (selftest
    /// only; reported where the stage lays the webview out itself: Windows).
    #[cfg(feature = "selftest")]
    pub webview_y: Arc<std::sync::Mutex<Option<i32>>>,
}

impl Stage {
    /// Add the drawing area to `window`. Must run on the main (UI) thread.
    pub fn attach<R: tauri::Runtime>(window: &tauri::WebviewWindow<R>) -> tauri::Result<Stage> {
        let stage = Stage::default();
        stage.visible.store(true, std::sync::atomic::Ordering::Relaxed);
        #[cfg(target_os = "linux")]
        linux::attach(window, &stage)?;
        #[cfg(windows)]
        windows::attach(window, &stage)?;
        #[cfg(not(any(target_os = "linux", windows)))]
        let _ = window;
        Ok(stage)
    }

    pub fn slot(&self) -> Arc<FrameSlot> {
        self.slot.clone()
    }
}

/// The stage picture: the source frame with the camera preview over it in `layout`. `mirror`
/// flips the camera picture as drawn here only (recordings are never mirrored). With only one of
/// the two pictures, that picture is the stage; with none, there is nothing to draw.
pub fn compose(
    src: Option<&BgraFrame>,
    cam: Option<&BgraFrame>,
    layout: &Layout,
    mirror: bool,
) -> Option<BgraFrame> {
    let whole = |f: &BgraFrame| (0, 0, f.width, f.height);
    let full_cam = |c: &BgraFrame| {
        let mut out = BgraFrame::new(c.width, c.height, c.pts);
        blit(&mut out, c, whole(c), (0, 0, c.width, c.height), 1.0, mirror);
        out
    };
    match (src, cam) {
        (None, None) => None,
        (None, Some(c)) => Some(full_cam(c)),
        (Some(s), None) => Some(s.clone()),
        (Some(s), Some(c)) => match layout {
            Layout::OriginalOnly => Some(s.clone()),
            Layout::ReactionOnly => Some(full_cam(c)),
            Layout::SideBySide | Layout::Split => {
                let fill = matches!(layout, Layout::Split);
                let (ra, rb) = halves(s.width, s.height, (s.width, s.height), (c.width, c.height), fill);
                let mut out = BgraFrame::new(s.width, s.height, s.pts); // opaque black
                // Split crops each picture to fill its half (same centred crop as the export)
                let region = |f: &BgraFrame, r: [u32; 4]| {
                    if !fill {
                        return whole(f);
                    }
                    let (fw, fh) = (f.width as u64, f.height as u64);
                    let (rw, rh) = (r[2].max(1) as u64, r[3].max(1) as u64);
                    if fw * rh > fh * rw {
                        let w = (fh * rw / rh) as u32;
                        ((f.width - w) / 2, 0, w, f.height)
                    } else {
                        let h = (fw * rh / rw) as u32;
                        (0, (f.height - h) / 2, f.width, h)
                    }
                };
                let rect = |r: [u32; 4]| (r[0], r[1], r[2], r[3]);
                blit(&mut out, s, region(s, ra), rect(ra), 1.0, false);
                blit(&mut out, c, region(c, rb), rect(rb), 1.0, mirror);
                Some(out)
            }
            Layout::Pip { opacity, crop, .. } => {
                let mut out = s.clone();
                let cr = crop_rect(c.width, c.height, crop);
                if let Some(r) = pip_rect(s.width, s.height, cr.2, cr.3, layout) {
                    blit(&mut out, c, cr, r, opacity.clamp(0.0, 1.0), mirror);
                }
                Some(out)
            }
        },
    }
}

/// Draw the `from` region (x, y, w, h) of `src` scaled (nearest pixel) into `rect` (x, y, w, h)
/// of `dst`, blended at `opacity`; `mirror` flips the region horizontally.
fn blit(
    dst: &mut BgraFrame,
    src: &BgraFrame,
    from: (u32, u32, u32, u32),
    rect: (u32, u32, u32, u32),
    opacity: f32,
    mirror: bool,
) {
    let (fx, fy, fw, fh) = from;
    let (rx, ry, rw, rh) = rect;
    if rw == 0 || rh == 0 || fw == 0 || fh == 0 {
        return;
    }
    let a = (opacity * 255.0).round() as u32;
    for y in 0..rh.min(dst.height.saturating_sub(ry)) {
        let sy = fy as usize + (y as u64 * fh as u64 / rh as u64) as usize;
        let srow = &src.data[sy * src.stride..];
        let drow_start = (ry + y) as usize * dst.stride;
        for x in 0..rw.min(dst.width.saturating_sub(rx)) {
            let mut ox = (x as u64 * fw as u64 / rw as u64) as usize;
            if mirror {
                ox = fw as usize - 1 - ox;
            }
            let sx = fx as usize + ox;
            let sp = &srow[sx * 4..sx * 4 + 4];
            let di = drow_start + (rx + x) as usize * 4;
            let dp = &mut dst.data[di..di + 4];
            if a >= 255 {
                dp.copy_from_slice(sp);
            } else {
                for (d, s) in dp[..3].iter_mut().zip(&sp[..3]) {
                    *d = ((*s as u32 * a + *d as u32 * (255 - a)) / 255) as u8;
                }
            }
        }
    }
}
