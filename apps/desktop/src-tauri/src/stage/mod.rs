//! The stage: a native drawing surface in the app window where Rust paints video frames.
//! Frames never cross the webview IPC (spec §3, ADR-0005).
use rs_export::layout::{
    Geometry, IRect, Layout, PipPlan, PipShape, border_alpha, halves, pip_mask, pip_plan, shadow_alpha,
};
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
    /// Height the webview below the stage asks for, in CSS pixels (Layout A); 0 = not reported.
    pub panel_css: Arc<AtomicI32>,
    /// The window's display scale × 1000 when `panel_css` was set (Windows lays out in physical
    /// pixels; GTK in logical ones).
    pub scale_milli: Arc<AtomicI32>,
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
    compose_with(src, cam, layout, mirror, &mut Layers::default())
}

/// The PiP plan and its shadow, border and shape layers, kept while the layout and the
/// picture sizes stay the same: building them (a blur, square roots per pixel) on every
/// preview frame would slow the loop that also sends the REC status.
#[derive(Default)]
pub struct Layers {
    key: Option<(Layout, Geometry)>,
    plan: Option<PipPlan>,
    shadow: Option<Vec<u8>>,
    border: Option<Vec<u8>>,
    mask: Option<Vec<u8>>,
    builds: u64,
}

impl Layers {
    /// How many times the layers were built (tests).
    pub fn builds(&self) -> u64 {
        self.builds
    }

    fn update(&mut self, layout: &Layout, g: &Geometry) {
        if self.key == Some((*layout, *g)) {
            return;
        }
        let plan = pip_plan(layout, g);
        self.shadow = plan.as_ref().and_then(shadow_alpha);
        self.border = plan.as_ref().and_then(border_alpha);
        self.mask = plan
            .as_ref()
            .filter(|p| p.shape != PipShape::Rect)
            .map(|p| pip_mask(p.pip.2, p.pip.3, p.shape));
        self.plan = plan;
        self.key = Some((*layout, *g));
        self.builds += 1;
    }
}

/// [`compose`] reusing `layers` between frames.
pub fn compose_with(
    src: Option<&BgraFrame>,
    cam: Option<&BgraFrame>,
    layout: &Layout,
    mirror: bool,
    layers: &mut Layers,
) -> Option<BgraFrame> {
    let whole = |f: &BgraFrame| (0, 0, f.width, f.height);
    let full_cam = |c: &BgraFrame| {
        let mut out = BgraFrame::new(c.width, c.height, c.pts);
        blit(
            &mut out,
            c,
            whole(c),
            (0, 0, c.width, c.height),
            1.0,
            mirror,
            None,
        );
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
                blit(&mut out, s, region(s, ra), rect(ra), 1.0, false, None);
                blit(&mut out, c, region(c, rb), rect(rb), 1.0, mirror, None);
                Some(out)
            }
            Layout::Pip { opacity, .. } => {
                let mut out = s.clone();
                let g = Geometry {
                    out: (s.width, s.height),
                    src: (s.width, s.height),
                    cam: (c.width, c.height),
                };
                // the same plan and masks as the export, so the preview looks like the result
                layers.update(layout, &g);
                if let Some(p) = &layers.plan {
                    if let (Some(r), Some(a)) = (p.shadow, &layers.shadow) {
                        tint(&mut out, r, a, [0, 0, 0]);
                    }
                    if let (Some(b), Some(a)) = (p.border, &layers.border) {
                        let [r, g, b2] = b.border.rgb;
                        tint(&mut out, b.outer, a, [b2, g, r]);
                    }
                    blit(
                        &mut out,
                        c,
                        p.crop,
                        p.pip,
                        opacity.clamp(0.0, 1.0),
                        mirror,
                        layers.mask.as_deref(),
                    );
                }
                Some(out)
            }
        },
    }
}

/// Blend `bgr` into `dst` over `rect` (x/y may be negative: clipped) with per-pixel `alpha`
/// (`rect.w * rect.h` values).
fn tint(dst: &mut BgraFrame, rect: IRect, alpha: &[u8], bgr: [u8; 3]) {
    let (rx, ry, rw, rh) = rect;
    for y in 0..rh as i32 {
        let dy = ry + y;
        if dy < 0 || dy >= dst.height as i32 {
            continue;
        }
        for x in 0..rw as i32 {
            let dx = rx + x;
            if dx < 0 || dx >= dst.width as i32 {
                continue;
            }
            let a = alpha[(y * rw as i32 + x) as usize] as u32;
            if a == 0 {
                continue;
            }
            let di = dy as usize * dst.stride + dx as usize * 4;
            for (d, s) in dst.data[di..di + 3].iter_mut().zip(bgr) {
                *d = ((s as u32 * a + *d as u32 * (255 - a)) / 255) as u8;
            }
        }
    }
}

/// Draw the `from` region (x, y, w, h) of `src` scaled (nearest pixel) into `rect` (x, y, w, h)
/// of `dst`, blended at `opacity` and, when given, the per-pixel `mask` (`rect.w * rect.h`
/// values); `mirror` flips the region horizontally.
fn blit(
    dst: &mut BgraFrame,
    src: &BgraFrame,
    from: (u32, u32, u32, u32),
    rect: (u32, u32, u32, u32),
    opacity: f32,
    mirror: bool,
    mask: Option<&[u8]>,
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
            let a = match mask {
                Some(m) => a * m[(y * rw + x) as usize] as u32 / 255,
                None => a,
            };
            if a == 0 {
                continue;
            }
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
