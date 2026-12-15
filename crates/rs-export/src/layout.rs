//! Composite layouts and their geometry.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum PipPos {
    Corner(Corner),
    /// Fractions of the free space (0 = left/top, 1 = right/bottom).
    Custom {
        x_frac: f32,
        y_frac: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Layout {
    /// Camera as a rectangle over the source. `width_frac` of the output width, never upscaled.
    Pip {
        pos: PipPos,
        width_frac: f32,
        margin_px: u32,
        opacity: f32,
    },
    /// Plan 2.
    SideBySide,
    /// Camera only (at camera size).
    ReactionOnly,
    /// Source only.
    OriginalOnly,
}

impl Default for Layout {
    fn default() -> Self {
        Layout::Pip {
            pos: PipPos::Corner(Corner::BottomRight),
            width_frac: 0.25,
            margin_px: 24,
            opacity: 1.0,
        }
    }
}

pub(crate) fn even(v: f64) -> u32 {
    ((v / 2.0).floor() as u32 * 2).max(2)
}

/// Output size for a `w`×`h` picture: never upscaled, limited to `max_height`, even dimensions.
/// Returns the size and whether it is smaller than the input.
pub fn fit(w: u32, h: u32, max_height: Option<u32>) -> (u32, u32, bool) {
    let scale = match max_height {
        Some(m) if h > m => m as f64 / h as f64,
        _ => 1.0,
    };
    let (ow, oh) = (even(w as f64 * scale), even(h as f64 * scale));
    (ow, oh, scale < 1.0)
}

/// PiP rectangle (x, y, w, h) on an `out_w`×`out_h` frame for a `cam_w`×`cam_h` camera; None when the
/// layout has no PiP. Even-aligned for 4:2:0.
pub fn pip_rect(
    out_w: u32,
    out_h: u32,
    cam_w: u32,
    cam_h: u32,
    layout: &Layout,
) -> Option<(u32, u32, u32, u32)> {
    let Layout::Pip {
        pos,
        width_frac,
        margin_px,
        ..
    } = *layout
    else {
        return None;
    };
    let frac = width_frac.clamp(0.05, 1.0) as f64;
    let mut pw = (out_w as f64 * frac).min(cam_w as f64);
    let mut ph = pw * cam_h as f64 / cam_w as f64;
    if ph > out_h as f64 {
        ph = out_h as f64;
        pw = ph * cam_w as f64 / cam_h as f64;
    }
    let (pw, ph) = (even(pw), even(ph));
    let m = margin_px
        .min(out_w.saturating_sub(pw) / 2)
        .min(out_h.saturating_sub(ph) / 2);
    let (free_x, free_y) = (out_w - pw, out_h - ph);
    let (x, y) = match pos {
        PipPos::Corner(Corner::TopLeft) => (m, m),
        PipPos::Corner(Corner::TopRight) => (free_x - m, m),
        PipPos::Corner(Corner::BottomLeft) => (m, free_y - m),
        PipPos::Corner(Corner::BottomRight) => (free_x - m, free_y - m),
        PipPos::Custom { x_frac, y_frac } => (
            (free_x as f32 * x_frac.clamp(0.0, 1.0)) as u32,
            (free_y as f32 * y_frac.clamp(0.0, 1.0)) as u32,
        ),
    };
    Some((x & !1, y & !1, pw, ph))
}
