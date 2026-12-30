//! Subtitles painted into the picture ("burned in"), for players that draw a subtitle track
//! badly or not at all. The text is rasterised here with a system font and blended onto the
//! composited YUV 4:2:0 frame before it is encoded; FFmpeg needs no libass for it.
//!
//! Limits: one font per export, no complex shaping (Arabic, Indic scripts), no right-to-left
//! text, and characters the font lacks show its "missing glyph" box.
use crate::subs::SubCue;
use ffmpeg_next as ff;
use rs_core::{Error, Result};
use std::path::Path;

/// The script the style's sizes are in (the ASS `PlayResX`/`PlayResY` of `rs_subtitles::style`).
const SCRIPT_W: f32 = 384.0;
const SCRIPT_H: f32 = 288.0;
/// Left and right margin in script pixels (the ASS style's `MarginL`/`MarginR`).
const MARGIN_H: f32 = 10.0;
/// Fonts tried after the style's own, in order, before "any font the system has".
const FALLBACK_FAMILIES: [&str; 6] = [
    "Arial",
    "Liberation Sans",
    "DejaVu Sans",
    "Noto Sans",
    "Segoe UI",
    "Helvetica",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BurnAlign {
    #[default]
    Bottom,
    Middle,
    Top,
}

/// How burned-in subtitles look: the fields of `rs_subtitles::style::SubtitleStyle`.
#[derive(Debug, Clone, PartialEq)]
pub struct BurnStyle {
    pub font: String,
    /// Line height in script pixels (the script is 384×288).
    pub size: u32,
    pub rgb: [u8; 3],
    /// An opaque box behind the text instead of an outline.
    pub background: Option<[u8; 3]>,
    /// 0..=1, applied to the text and the box or outline.
    pub opacity: f32,
    pub align: BurnAlign,
    /// Outline width in script pixels.
    pub outline: u32,
    /// Distance from the top or bottom edge in script pixels.
    pub margin_v: u32,
}

impl Default for BurnStyle {
    fn default() -> Self {
        BurnStyle {
            font: "Arial".into(),
            size: 16,
            rgb: [255, 255, 255],
            background: None,
            opacity: 1.0,
            align: BurnAlign::Bottom,
            outline: 1,
            margin_v: 10,
        }
    }
}

/// The font for `family`: that family if the system has it, else the first of
/// `FALLBACK_FAMILIES` it has, else any font. An error when the system has no usable font.
pub fn load_font(family: &str) -> Result<fontdue::Font> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let mut families = vec![fontdb::Family::Name(family)];
    families.extend(FALLBACK_FAMILIES.iter().map(|f| fontdb::Family::Name(f)));
    families.push(fontdb::Family::SansSerif);
    let query = fontdb::Query {
        families: &families,
        ..fontdb::Query::default()
    };
    let ids = db.query(&query).into_iter().chain(db.faces().map(|f| f.id));
    for id in ids {
        let font = db.with_face_data(id, |data, index| {
            fontdue::Font::from_bytes(
                data,
                fontdue::FontSettings {
                    collection_index: index,
                    ..fontdue::FontSettings::default()
                },
            )
            .ok()
        });
        if let Some(Some(f)) = font {
            return Ok(f);
        }
    }
    Err(Error::Unsupported(
        "no font was found on this computer to draw the subtitles with".into(),
    ))
}

/// A rendered cue: where it goes in the frame, the coverage of the text and the coverage of
/// what lies behind it (outline or box), both `w`×`h`, row-major, 0..=255.
#[derive(Debug, Clone, PartialEq)]
pub struct Overlay {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub text: Vec<u8>,
    pub back: Vec<u8>,
}

fn advance(font: &fontdue::Font, prev: Option<char>, c: char, px: f32) -> f32 {
    let kern = prev.and_then(|p| font.horizontal_kern(p, c, px)).unwrap_or(0.0);
    kern + font.metrics(c, px).advance_width
}

fn width(font: &fontdue::Font, s: &str, px: f32) -> f32 {
    let mut prev = None;
    s.chars()
        .map(|c| {
            let a = advance(font, prev, c, px);
            prev = Some(c);
            a
        })
        .sum()
}

/// `text` as lines no wider than `max_w`: its own line breaks kept, long lines broken at spaces
/// (a single word wider than the frame stays whole and is clipped).
fn wrap(font: &fontdue::Font, text: &str, px: f32, max_w: f32) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut cur = String::new();
        for word in line.split_whitespace() {
            let candidate = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if !cur.is_empty() && width(font, &candidate, px) > max_w {
                out.push(std::mem::replace(&mut cur, word.to_string()));
            } else {
                cur = candidate;
            }
        }
        out.push(cur);
    }
    out
}

/// Maximum of each window of `2 * r + 1` values centred on every position.
fn row_max(src: &[u8], r: usize, dst: &mut [u8]) {
    let n = src.len();
    for (x, d) in dst.iter_mut().enumerate() {
        let (a, b) = (x.saturating_sub(r), (x + r + 1).min(n));
        *d = src[a..b].iter().copied().max().unwrap_or(0);
    }
}

/// `mask` grown by a disc of radius `r` pixels (the outline of the text).
fn dilate(mask: &[u8], w: usize, h: usize, r: f32) -> Vec<u8> {
    let ri = r.ceil() as usize;
    let mut out = mask.to_vec();
    if ri == 0 || w == 0 {
        return out;
    }
    let mut row = vec![0u8; w];
    // one horizontal pass per chord length of the disc, cached by half-width
    let mut passes: Vec<Option<Vec<u8>>> = vec![None; ri + 1];
    for dy in 0..=ri {
        let half = (r * r - (dy * dy) as f32).max(0.0).sqrt().floor() as usize;
        if passes[half].is_none() {
            let mut m = vec![0u8; w * h];
            for y in 0..h {
                row_max(&mask[y * w..(y + 1) * w], half, &mut row);
                m[y * w..(y + 1) * w].copy_from_slice(&row);
            }
            passes[half] = Some(m);
        }
        let m = passes[half].as_ref().expect("pass");
        for y in 0..h {
            for sy in [y.checked_sub(dy), (y + dy < h).then_some(y + dy)]
                .into_iter()
                .flatten()
            {
                let (o, s) = (&mut out[y * w..(y + 1) * w], &m[sy * w..(sy + 1) * w]);
                for (a, b) in o.iter_mut().zip(s) {
                    *a = (*a).max(*b);
                }
            }
        }
    }
    out
}

/// `text` drawn in `style` for a `frame.0`×`frame.1` picture; `None` when there is nothing to
/// draw.
pub fn render(font: &fontdue::Font, style: &BurnStyle, text: &str, frame: (u32, u32)) -> Option<Overlay> {
    let (fw, fh) = (frame.0 as usize, frame.1 as usize);
    if fw == 0 || fh == 0 {
        return None;
    }
    let scale = fh as f32 / SCRIPT_H;
    let line_h = (style.size.max(1) as f32 * scale).max(4.0);
    // the size is the line's height (ascent + descent), as ASS renderers take it
    let px = match font.horizontal_line_metrics(100.0) {
        Some(m) if m.ascent - m.descent > 1.0 => line_h * 100.0 / (m.ascent - m.descent),
        _ => line_h,
    };
    let (ascent, step) = match font.horizontal_line_metrics(px) {
        Some(m) => (m.ascent, m.new_line_size.max(line_h)),
        None => (line_h * 0.8, line_h * 1.2),
    };
    let outline = if style.background.is_some() {
        0.0
    } else {
        style.outline as f32 * scale
    };
    let pad = if style.background.is_some() {
        (line_h * 0.25).ceil() as usize
    } else {
        outline.ceil() as usize + 1
    };
    let max_w = (fw as f32 - 2.0 * MARGIN_H * fw as f32 / SCRIPT_W - 2.0 * pad as f32).max(line_h);
    let lines = wrap(font, text, px, max_w);
    if lines.is_empty() {
        return None;
    }
    let widths: Vec<f32> = lines.iter().map(|l| width(font, l, px)).collect();
    let text_w = widths.iter().copied().fold(0.0, f32::max).ceil() as usize;
    let w = (text_w + 2 * pad).min(fw).max(1);
    let h = ((step * (lines.len() - 1) as f32 + line_h).ceil() as usize + 2 * pad)
        .min(fh)
        .max(1);
    let mut mask = vec![0u8; w * h];
    for (i, line) in lines.iter().enumerate() {
        let baseline = pad as f32 + ascent + step * i as f32;
        let mut pen = (w as f32 - widths[i]) / 2.0;
        let mut prev = None;
        for c in line.chars() {
            pen += prev.and_then(|p| font.horizontal_kern(p, c, px)).unwrap_or(0.0);
            let (m, bitmap) = font.rasterize(c, px);
            let gx = (pen + m.xmin as f32).round() as i64;
            let gy = (baseline - m.ymin as f32 - m.height as f32).round() as i64;
            for row in 0..m.height {
                let y = gy + row as i64;
                if y < 0 || y >= h as i64 {
                    continue;
                }
                for col in 0..m.width {
                    let x = gx + col as i64;
                    if x < 0 || x >= w as i64 {
                        continue;
                    }
                    let d = &mut mask[y as usize * w + x as usize];
                    *d = (*d).max(bitmap[row * m.width + col]);
                }
            }
            pen += m.advance_width;
            prev = Some(c);
        }
    }
    let back = if style.background.is_some() {
        vec![255u8; w * h]
    } else if outline > 0.0 {
        dilate(&mask, w, h, outline.max(1.0))
    } else {
        vec![0u8; w * h]
    };
    let margin = (style.margin_v as f32 * scale).round() as usize;
    let y = match style.align {
        BurnAlign::Bottom => fh.saturating_sub(margin + h),
        BurnAlign::Middle => (fh - h) / 2,
        BurnAlign::Top => margin.min(fh - h),
    };
    Some(Overlay {
        x: (fw - w) / 2,
        y,
        w,
        h,
        text: mask,
        back,
    })
}

fn mix(dst: &mut u8, colour: u8, alpha: u32) {
    // alpha 0..=255*255
    let a = alpha.min(65025);
    *dst = ((*dst as u32 * (65025 - a) + colour as u32 * a + 32512) / 65025) as u8;
}

/// Blend `o` onto the YUV 4:2:0 planes of a frame: first what lies behind the text (black
/// outline, or the box in the background colour), then the text.
#[allow(clippy::too_many_arguments)]
pub fn blend(
    o: &Overlay,
    style: &BurnStyle,
    y_plane: &mut [u8],
    y_stride: usize,
    u_plane: &mut [u8],
    v_plane: &mut [u8],
    c_stride: usize,
    frame: (usize, usize),
) {
    let opacity = (style.opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    let text_yuv = crate::layout::rgb_to_yuv(style.rgb);
    let back_yuv = crate::layout::rgb_to_yuv(style.background.unwrap_or([0, 0, 0]));
    let (fw, fh) = frame;
    for row in 0..o.h {
        let y = o.y + row;
        if y >= fh {
            break;
        }
        for col in 0..o.w {
            let x = o.x + col;
            if x >= fw {
                break;
            }
            let i = row * o.w + col;
            let d = &mut y_plane[y * y_stride + x];
            mix(d, back_yuv[0], o.back[i] as u32 * opacity);
            mix(d, text_yuv[0], o.text[i] as u32 * opacity);
        }
    }
    // chroma: one sample per 2×2 block, with the block's mean coverage
    let (cx0, cy0) = (o.x / 2, o.y / 2);
    let (cx1, cy1) = (
        (o.x + o.w).div_ceil(2).min(fw.div_ceil(2)),
        (o.y + o.h).div_ceil(2).min(fh.div_ceil(2)),
    );
    let cover = |m: &[u8], cx: usize, cy: usize| -> u32 {
        let mut sum = 0u32;
        for (px, py) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let (x, y) = (cx * 2 + px, cy * 2 + py);
            if x >= o.x && x < o.x + o.w && y >= o.y && y < o.y + o.h {
                sum += m[(y - o.y) * o.w + (x - o.x)] as u32;
            }
        }
        sum / 4
    };
    for cy in cy0..cy1 {
        for cx in cx0..cx1 {
            let (b, t) = (cover(&o.back, cx, cy) * opacity, cover(&o.text, cx, cy) * opacity);
            let i = cy * c_stride + cx;
            mix(&mut u_plane[i], back_yuv[1], b);
            mix(&mut u_plane[i], text_yuv[1], t);
            mix(&mut v_plane[i], back_yuv[2], b);
            mix(&mut v_plane[i], text_yuv[2], t);
        }
    }
}

/// The text on screen at `ms` (overlapping cues joined by a line break).
pub fn text_at(cues: &[SubCue], ms: i64) -> Option<String> {
    let on: Vec<&str> = cues
        .iter()
        .filter(|c| c.start_ms <= ms && ms < c.end_ms)
        .map(|c| c.text.as_str())
        .collect();
    (!on.is_empty()).then(|| on.join("\n"))
}

/// Paints the cues of an SRT file (output timeline) onto the frames of one export.
pub struct Burner {
    cues: Vec<SubCue>,
    font: fontdue::Font,
    style: BurnStyle,
    /// The cue text last rendered and its overlay (a cue stays on screen for many frames).
    cached: Option<(String, (u32, u32), Option<Overlay>)>,
}

impl Burner {
    pub fn new(srt: &Path, style: &BurnStyle) -> Result<Burner> {
        let cues = crate::subs::parse_srt(&std::fs::read_to_string(srt)?)?;
        Ok(Burner {
            cues,
            font: load_font(&style.font)?,
            style: style.clone(),
            cached: None,
        })
    }

    /// Paint the cue shown at `ms` onto `f` (YUV 4:2:0, 8 bit).
    pub fn apply(&mut self, f: &mut ff::frame::Video, ms: i64) -> Result<()> {
        let Some(text) = text_at(&self.cues, ms) else {
            return Ok(());
        };
        if f.format() != ff::format::Pixel::YUV420P {
            return Err(Error::Unsupported(format!(
                "subtitles cannot be painted on {:?} frames",
                f.format()
            )));
        }
        let size = (f.width(), f.height());
        if !matches!(&self.cached, Some((t, s, _)) if *t == text && *s == size) {
            let o = render(&self.font, &self.style, &text, size);
            self.cached = Some((text, size, o));
        }
        let Some((_, _, Some(o))) = &self.cached else {
            return Ok(());
        };
        // SAFETY: `f` is a valid frame; the call gives it its own buffers if they are shared
        // (a filter may pass a decoder's frame through untouched).
        let rc = unsafe { ff::ffi::av_frame_make_writable(f.as_mut_ptr()) };
        if rc < 0 {
            return Err(Error::Media(format!("frame not writable ({rc})")));
        }
        let (ys, cs) = (f.stride(0), f.stride(1));
        let (fw, fh) = (size.0 as usize, size.1 as usize);
        // SAFETY: the three planes are distinct buffers of one writable frame, each at least
        // `stride * rows` bytes (rows = height for luma, ceil(height / 2) for chroma).
        let (yp, up, vp) = unsafe {
            let p = f.as_mut_ptr();
            let ch = fh.div_ceil(2);
            (
                std::slice::from_raw_parts_mut((*p).data[0], ys * fh),
                std::slice::from_raw_parts_mut((*p).data[1], cs * ch),
                std::slice::from_raw_parts_mut((*p).data[2], cs * ch),
            )
        };
        blend(o, &self.style, yp, ys, up, vp, cs, (fw, fh));
        Ok(())
    }
}
