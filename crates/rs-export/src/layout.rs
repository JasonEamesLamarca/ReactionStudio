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

/// The PiP outline. `radius_frac` is a fraction of the shorter side, clamped to 0..=0.5; a circle
/// has the shorter side as its diameter, centred.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum PipShape {
    #[default]
    Rect,
    Rounded {
        radius_frac: f32,
    },
    Circle,
}

/// A border drawn outside the PiP, following its shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Border {
    pub width_px: u32,
    pub rgb: [u8; 3],
}

/// Camera crop: `zoom` 1..=4, centre fractions 0..=1.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crop {
    pub zoom: f32,
    pub cx: f32,
    pub cy: f32,
}

impl Default for Crop {
    fn default() -> Self {
        Crop {
            zoom: 1.0,
            cx: 0.5,
            cy: 0.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Layout {
    /// Camera over the source. `width_frac` of the output width, never upscaled.
    Pip {
        pos: PipPos,
        width_frac: f32,
        margin_px: u32,
        opacity: f32,
        #[serde(default)]
        shape: PipShape,
        #[serde(default)]
        border: Option<Border>,
        #[serde(default)]
        shadow: bool,
        #[serde(default)]
        crop: Crop,
    },
    /// Source and camera next to each other at equal height, letterboxed.
    SideBySide,
    /// Source and camera each filling half the width, cropped to fill.
    Split,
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
            shape: PipShape::Rect,
            border: None,
            shadow: false,
            crop: Crop::default(),
        }
    }
}

pub(crate) fn even(v: f64) -> u32 {
    ((v / 2.0).floor() as u32 * 2).max(2)
}

fn finite(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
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

/// PiP rectangle (x, y, w, h) on an `out_w`×`out_h` frame for a `cam_w`×`cam_h` camera picture
/// (after its crop); None when the layout has no PiP. Even-aligned for 4:2:0.
pub fn pip_rect(
    out_w: u32,
    out_h: u32,
    cam_w: u32,
    cam_h: u32,
    layout: &Layout,
) -> Option<(u32, u32, u32, u32)> {
    pip_rect_capped(out_w, out_h, cam_w, cam_h, cam_w, layout)
}

/// [`pip_rect`] for a cropped (zoomed) camera picture: the box is never wider than `cap_w`,
/// the camera's own width, so zooming in brings the face closer instead of shrinking the box.
fn pip_rect_capped(
    out_w: u32,
    out_h: u32,
    cam_w: u32,
    cam_h: u32,
    cap_w: u32,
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
    let frac = finite(width_frac, 0.25).clamp(0.05, 1.0) as f64;
    let mut pw = (out_w as f64 * frac).min(cap_w.max(cam_w) as f64);
    let mut ph = pw * cam_h as f64 / cam_w as f64;
    if ph > out_h as f64 {
        ph = out_h as f64;
        pw = ph * cam_w as f64 / cam_h as f64;
    }
    let (pw, ph) = (even(pw).min(out_w), even(ph).min(out_h));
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
            (free_x as f32 * finite(x_frac, 1.0).clamp(0.0, 1.0)) as u32,
            (free_y as f32 * finite(y_frac, 1.0).clamp(0.0, 1.0)) as u32,
        ),
    };
    Some((x & !1, y & !1, pw, ph))
}

/// Coverage of `shape` on a `w`×`h` picture: one alpha byte per pixel (row-major), 255 inside,
/// with a 1-pixel anti-aliased edge.
pub fn pip_mask(w: u32, h: u32, shape: PipShape) -> Vec<u8> {
    let n = (w as usize) * (h as usize);
    let short = w.min(h) as f64;
    let radius = match shape {
        PipShape::Rect => return vec![255; n],
        PipShape::Circle => short / 2.0,
        PipShape::Rounded { radius_frac } => finite(radius_frac, 0.0).clamp(0.0, 0.5) as f64 * short,
    };
    if radius <= 0.0 {
        return vec![255; n];
    }
    let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
    // a circle is a rounded box whose half-size is the radius in both directions
    let (hx, hy) = match shape {
        PipShape::Circle => (radius, radius),
        _ => (cx, cy),
    };
    let mut out = Vec::with_capacity(n);
    for y in 0..h {
        for x in 0..w {
            let qx = (x as f64 + 0.5 - cx).abs() - (hx - radius);
            let qy = (y as f64 + 0.5 - cy).abs() - (hy - radius);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
            let d = outside + qx.max(qy).min(0.0) - radius;
            out.push(((0.5 - d).clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    }
    out
}

/// The camera crop rectangle (x, y, w, h): even-aligned and inside the camera picture.
pub fn crop_rect(cam_w: u32, cam_h: u32, c: &Crop) -> (u32, u32, u32, u32) {
    let z = finite(c.zoom, 1.0).clamp(1.0, 4.0) as f64;
    let w = even(cam_w as f64 / z).min(cam_w & !1).max(2);
    let h = even(cam_h as f64 / z).min(cam_h & !1).max(2);
    let place = |frac: f32, full: u32, part: u32| {
        let centre = finite(frac, 0.5).clamp(0.0, 1.0) as f64 * full as f64;
        let max = full.saturating_sub(part) as f64;
        ((centre - part as f64 / 2.0).clamp(0.0, max) as u32) & !1
    };
    (place(c.cx, cam_w, w), place(c.cy, cam_h, h), w, h)
}

/// Destination rectangles [x, y, w, h] of the source (`a`) and the camera (`b`) on an
/// `out_w`×`out_h` frame. `fill`: each fills half the width (Split); otherwise both at equal
/// height, side by side, centred and letterboxed (SideBySide).
pub fn halves(out_w: u32, out_h: u32, a: (u32, u32), b: (u32, u32), fill: bool) -> ([u32; 4], [u32; 4]) {
    if fill {
        let half = even(out_w as f64 / 2.0);
        return ([0, 0, half, out_h], [half, 0, out_w - half, out_h]);
    }
    let ar = |s: (u32, u32)| s.0.max(1) as f64 / s.1.max(1) as f64;
    let (ra, rb) = (ar(a), ar(b));
    let hh = even((out_h as f64).min(out_w as f64 / (ra + rb)));
    let (wa, wb) = (even(hh as f64 * ra), even(hh as f64 * rb));
    let x0 = (out_w.saturating_sub(wa + wb) / 2) & !1;
    let y = (out_h.saturating_sub(hh) / 2) & !1;
    ([x0, y, wa, hh], [x0 + wa, y, wb, hh])
}

/// Picture sizes a composite works with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    /// Output frame.
    pub out: (u32, u32),
    /// Source picture.
    pub src: (u32, u32),
    /// Camera picture.
    pub cam: (u32, u32),
}

/// Shadow offset and blur radius in pixels.
pub const SHADOW_OFFSET: i32 = 6;
pub const SHADOW_BLUR: u32 = 8;

/// A rectangle whose x/y may be negative (clipped by the frame).
pub type IRect = (i32, i32, u32, u32);

/// The border ring: its colour and width, outer rectangle and outer shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderPlan {
    pub border: Border,
    pub outer: IRect,
    pub shape: PipShape,
}

/// Where every part of a PiP goes. Rectangles are (x, y, w, h); x/y may be negative (clipped).
#[derive(Debug, Clone, PartialEq)]
pub struct PipPlan {
    pub crop: (u32, u32, u32, u32),
    pub pip: (u32, u32, u32, u32),
    pub shape: PipShape,
    pub opacity: f32,
    pub border: Option<BorderPlan>,
    /// The shadow canvas (the outer shape blurred), offset below-right.
    pub shadow: Option<(i32, i32, u32, u32)>,
}

impl PipPlan {
    /// The PiP is drawn as a plain rectangle (no mask, border or shadow).
    pub fn plain(&self) -> bool {
        self.shape == PipShape::Rect && self.border.is_none() && self.shadow.is_none()
    }

    /// The outer rectangle and shape (with the border when there is one).
    pub fn outer(&self) -> (IRect, PipShape) {
        match self.border {
            Some(b) => (b.outer, b.shape),
            None => {
                let (x, y, w, h) = self.pip;
                ((x as i32, y as i32, w, h), self.shape)
            }
        }
    }
}

/// The PiP plan for `l` on `g`; None for the other layouts.
pub fn pip_plan(l: &Layout, g: &Geometry) -> Option<PipPlan> {
    let Layout::Pip {
        opacity,
        shape,
        border,
        shadow,
        crop,
        ..
    } = *l
    else {
        return None;
    };
    let crop = crop_rect(g.cam.0, g.cam.1, &crop);
    let pip = pip_rect_capped(g.out.0, g.out.1, crop.2, crop.3, g.cam.0, l)?;
    let (x, y, pw, ph) = pip;
    let border = border.filter(|b| b.width_px > 0).map(|b| {
        let bw = b.width_px.min(g.out.0.max(g.out.1));
        let (ow, oh) = (pw + 2 * bw, ph + 2 * bw);
        let outer_shape = match shape {
            PipShape::Rounded { radius_frac } => {
                let inner = finite(radius_frac, 0.0).clamp(0.0, 0.5) as f64 * pw.min(ph) as f64;
                PipShape::Rounded {
                    radius_frac: (((inner + bw as f64) / ow.min(oh) as f64) as f32).min(0.5),
                }
            }
            s => s,
        };
        BorderPlan {
            border: b,
            outer: (x as i32 - bw as i32, y as i32 - bw as i32, ow, oh),
            shape: outer_shape,
        }
    });
    let mut plan = PipPlan {
        crop,
        pip,
        shape,
        opacity: finite(opacity, 1.0).clamp(0.0, 1.0),
        border,
        shadow: None,
    };
    if shadow {
        let ((ox, oy, ow, oh), _) = plan.outer();
        let r = SHADOW_BLUR;
        plan.shadow = Some((
            ox + SHADOW_OFFSET - r as i32,
            oy + SHADOW_OFFSET - r as i32,
            ow + 2 * r,
            oh + 2 * r,
        ));
    }
    Some(plan)
}

/// The libavfilter graph for `l` on `g`, and its input pad names: `bg`, `cam`, and `mask`
/// (GRAY8, the PiP shape), `smask` and `bmask` (YUVA420P shadow and border layers) when needed.
pub fn filter_spec(l: &Layout, g: &Geometry) -> (String, Vec<&'static str>) {
    let (w, h) = g.out;
    let fin = ",format=yuv420p[out]";
    match l {
        Layout::OriginalOnly => (format!("[bg]scale={w}:{h}:flags=bicubic{fin}"), vec!["bg"]),
        Layout::ReactionOnly => (format!("[cam]scale={w}:{h}:flags=bicubic{fin}"), vec!["cam"]),
        Layout::SideBySide | Layout::Split => {
            let fill = matches!(l, Layout::Split);
            let (a, b) = halves(w, h, g.src, g.cam, fill);
            let fit = |r: [u32; 4]| {
                if fill {
                    format!(
                        "scale={}:{}:force_original_aspect_ratio=increase:flags=bicubic,crop={}:{}",
                        r[2], r[3], r[2], r[3]
                    )
                } else {
                    format!("scale={}:{}:flags=bicubic", r[2], r[3])
                }
            };
            (
                format!(
                    "[bg]{},format=yuv420p,pad={w}:{h}:{}:{}:black[l];\
                     [cam]{},format=yuv420p[r];\
                     [l][r]overlay=x={}:y={}:format=yuv420{fin}",
                    fit(a),
                    a[0],
                    a[1],
                    fit(b),
                    b[0],
                    b[1]
                ),
                vec!["bg", "cam"],
            )
        }
        Layout::Pip { .. } => {
            let p = pip_plan(l, g).expect("pip layout");
            let (cx, cy, cw, ch) = p.crop;
            let crop = if (cw, ch) == g.cam {
                String::new()
            } else {
                format!("crop={cw}:{ch}:{cx}:{cy},")
            };
            let (x, y, pw, ph) = p.pip;
            let bg = format!("[bg]scale={w}:{h}:flags=bicubic,format=yuv420p[b0];");
            if p.plain() {
                let alpha = if p.opacity < 1.0 {
                    format!(",format=yuva420p,colorchannelmixer=aa={:.3}", p.opacity)
                } else {
                    String::new()
                };
                return (
                    format!(
                        "{bg}[cam]{crop}scale={pw}:{ph}:flags=bicubic,format=yuv420p{alpha}[p];\
                         [b0][p]overlay=x={x}:y={y}:format=yuv420{fin}"
                    ),
                    vec!["bg", "cam"],
                );
            }
            let mut labels = vec!["bg", "cam"];
            let mut s = bg;
            s += &format!("[cam]{crop}scale={pw}:{ph}:flags=bicubic,format=yuva420p");
            if p.shape != PipShape::Rect {
                s += "[c0];[c0][mask]alphamerge";
                labels.push("mask");
            }
            if p.opacity < 1.0 {
                s += &format!(",colorchannelmixer=aa={:.3}", p.opacity);
            }
            s += "[p];";
            let mut base = "b0".to_string();
            if let Some((sx, sy, _, _)) = p.shadow {
                s += &format!("[{base}][smask]overlay=x={sx}:y={sy}:format=yuv420[b1];");
                base = "b1".into();
                labels.push("smask");
            }
            if let Some(BorderPlan {
                outer: (ox, oy, _, _),
                ..
            }) = p.border
            {
                s += &format!("[{base}][bmask]overlay=x={ox}:y={oy}:format=yuv420[b2];");
                base = "b2".into();
                labels.push("bmask");
            }
            s += &format!("[{base}][p]overlay=x={x}:y={y}:format=yuv420{fin}");
            (s, labels)
        }
    }
}

/// BT.601 limited-range YUV for an sRGB colour.
pub fn rgb_to_yuv(rgb: [u8; 3]) -> [u8; 3] {
    let [r, g, b] = rgb.map(|v| v as f64 / 255.0);
    let y = 16.0 + 65.481 * r + 128.553 * g + 24.966 * b;
    let u = 128.0 - 37.797 * r - 74.203 * g + 112.0 * b;
    let v = 128.0 + 112.0 * r - 93.786 * g - 18.214 * b;
    [y, u, v].map(|c| c.round().clamp(0.0, 255.0) as u8)
}

/// Alpha of the border ring (outer shape minus the PiP shape), `ow`×`oh`, row-major.
pub fn border_alpha(p: &PipPlan) -> Option<Vec<u8>> {
    let BorderPlan {
        outer: (_, _, ow, oh),
        shape: outer_shape,
        ..
    } = p.border?;
    let (.., pw, ph) = p.pip;
    let bw = ((ow - pw) / 2) as usize;
    let outer = pip_mask(ow, oh, outer_shape);
    let inner = pip_mask(pw, ph, p.shape);
    let mut a = outer;
    for y in 0..ph as usize {
        for x in 0..pw as usize {
            let i = (y + bw) * ow as usize + x + bw;
            a[i] = a[i].saturating_sub(inner[y * pw as usize + x]);
        }
    }
    Some(scale_alpha(a, p.opacity))
}

/// Alpha of the shadow canvas: the outer shape box-blurred, at 50 %.
pub fn shadow_alpha(p: &PipPlan) -> Option<Vec<u8>> {
    let (_, _, sw, sh) = p.shadow?;
    let ((_, _, ow, oh), shape) = p.outer();
    let r = SHADOW_BLUR as usize;
    let (sw, sh) = (sw as usize, sh as usize);
    let mut a = vec![0f32; sw * sh];
    let m = pip_mask(ow, oh, shape);
    for y in 0..oh as usize {
        for x in 0..ow as usize {
            a[(y + r) * sw + x + r] = m[y * ow as usize + x] as f32;
        }
    }
    let blur = |src: &[f32], len: usize, stride: usize, count: usize, step: usize| -> Vec<f32> {
        let mut out = vec![0f32; src.len()];
        for line in 0..count {
            let at = |i: usize| src[line * step + i * stride];
            for i in 0..len {
                let lo = i.saturating_sub(r);
                let hi = (i + r).min(len - 1);
                let sum: f32 = (lo..=hi).map(at).sum();
                out[line * step + i * stride] = sum / (2 * r + 1) as f32;
            }
        }
        out
    };
    let a = blur(&a, sw, 1, sh, sw); // rows
    let a = blur(&a, sh, sw, sw, 1); // columns
    let a: Vec<u8> = a.iter().map(|v| (v * 0.5).round() as u8).collect();
    Some(scale_alpha(a, p.opacity))
}

fn scale_alpha(mut a: Vec<u8>, opacity: f32) -> Vec<u8> {
    if opacity < 1.0 {
        for v in &mut a {
            *v = (*v as f32 * opacity).round() as u8;
        }
    }
    a
}
