//! How a decoded picture must be turned and stretched to look right on screen: rotation metadata
//! (phone clips) and non-square pixels (anamorphic video). Pictures are never upscaled: a pixel
//! aspect that would widen the picture shortens it instead.
use ff::{format, frame, software};
use ffmpeg_next as ff;
use rs_core::{Error, Result};

fn me(e: ff::Error) -> Error {
    Error::Media(e.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayTransform {
    /// Clockwise rotation needed for display: 0, 90, 180 or 270.
    pub rotation: u16,
    /// Sample (pixel) aspect ratio, reduced; (1, 1) for square pixels.
    pub sar: (u32, u32),
}

impl Default for DisplayTransform {
    fn default() -> Self {
        DisplayTransform {
            rotation: 0,
            sar: (1, 1),
        }
    }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

fn reduce(n: i32, d: i32) -> Option<(u32, u32)> {
    (n > 0 && d > 0).then(|| {
        let g = gcd(n as u32, d as u32);
        (n as u32 / g, d as u32 / g)
    })
}

/// Round down to an even size of at least 2.
fn even(v: f64) -> u32 {
    ((v / 2.0).floor() as u32 * 2).max(2)
}

/// Clockwise rotation from a display matrix angle (FFmpeg reports it counter-clockwise), snapped to
/// a multiple of 90°. Other angles are not supported and give 0.
pub fn rotation_from_angle(ccw_degrees: f64) -> u16 {
    if !ccw_degrees.is_finite() {
        return 0;
    }
    let cw = (-ccw_degrees).rem_euclid(360.0);
    let snapped = (cw / 90.0).round() * 90.0;
    if (cw - snapped).abs() > 1.0 {
        return 0;
    }
    (snapped as u16) % 360
}

impl DisplayTransform {
    pub fn from_stream(st: &format::stream::Stream) -> DisplayTransform {
        // SAFETY: the stream and its codec parameters are valid for the lifetime of `st`; side
        // data is only read when it is a full 3x3 int32 display matrix.
        unsafe {
            let par = st.parameters();
            let p = par.as_ptr();
            let sd = ff::ffi::av_packet_side_data_get(
                (*p).coded_side_data,
                (*p).nb_coded_side_data,
                ff::ffi::AVPacketSideDataType::AV_PKT_DATA_DISPLAYMATRIX,
            );
            let rotation = if !sd.is_null() && (*sd).size >= 9 * 4 && !(*sd).data.is_null() {
                rotation_from_angle(ff::ffi::av_display_rotation_get((*sd).data as *const i32))
            } else {
                0
            };
            let s = (*p).sample_aspect_ratio;
            let s2 = (*st.as_ptr()).sample_aspect_ratio;
            let sar = reduce(s.num, s.den)
                .or_else(|| reduce(s2.num, s2.den))
                .unwrap_or((1, 1));
            DisplayTransform { rotation, sar }
        }
    }

    pub fn is_identity(&self) -> bool {
        self.rotation == 0 && self.sar.0 == self.sar.1
    }

    /// Display size of a `w`x`h` coded picture: pixel aspect applied without upscaling, then
    /// rotation. Even sizes.
    pub fn display_size(&self, w: u32, h: u32) -> (u32, u32) {
        let (n, d) = (self.sar.0 as f64, self.sar.1 as f64);
        let (mut dw, mut dh) = (w as f64, h as f64);
        if n > d {
            dh = dh * d / n;
        } else if n < d {
            dw = dw * n / d;
        }
        let (dw, dh) = (even(dw), even(dh));
        if self.rotation % 180 == 90 {
            (dh, dw)
        } else {
            (dw, dh)
        }
    }

    /// Apply to one frame; `out_w`x`out_h` is the wanted display size. YUV420P out.
    pub fn apply(&self, src: &frame::Video, out_w: u32, out_h: u32) -> Result<frame::Video> {
        self.transformer().run(src, out_w, out_h)
    }

    /// A reusable transformer that keeps its scaler between frames.
    pub fn transformer(&self) -> Transformer {
        Transformer {
            tf: *self,
            scaler: None,
        }
    }
}

/// Input format and size plus output size the cached scaler was built for.
type ScalerKey = (format::Pixel, u32, u32, u32, u32);

pub struct Transformer {
    tf: DisplayTransform,
    scaler: Option<(software::scaling::Context, ScalerKey)>,
}

impl Transformer {
    pub fn run(&mut self, src: &frame::Video, out_w: u32, out_h: u32) -> Result<frame::Video> {
        let rot = self.tf.rotation % 360;
        // size before rotation
        let (pw, ph) = if rot % 180 == 90 {
            (out_h, out_w)
        } else {
            (out_w, out_h)
        };
        let scaled = if src.format() == format::Pixel::YUV420P && src.width() == pw && src.height() == ph {
            src.clone()
        } else {
            let key = (src.format(), src.width(), src.height(), pw, ph);
            if self.scaler.as_ref().is_none_or(|(_, k)| *k != key) {
                let ctx = software::scaling::Context::get(
                    src.format(),
                    src.width(),
                    src.height(),
                    format::Pixel::YUV420P,
                    pw,
                    ph,
                    software::scaling::Flags::BICUBIC,
                )
                .map_err(me)?;
                self.scaler = Some((ctx, key));
            }
            let mut o = frame::Video::empty();
            let (ctx, _) = self.scaler.as_mut().expect("scaler set above");
            ctx.run(src, &mut o).map_err(me)?;
            o
        };
        if rot == 0 {
            let mut o = scaled;
            o.set_pts(src.pts());
            return Ok(o);
        }
        let mut o = frame::Video::new(format::Pixel::YUV420P, out_w, out_h);
        for p in 0..3 {
            let (iw, ih) = if p == 0 {
                (pw as usize, ph as usize)
            } else {
                (pw as usize / 2, ph as usize / 2)
            };
            let (is, os) = (scaled.stride(p), o.stride(p));
            let inp = scaled.data(p);
            let out = o.data_mut(p);
            let (ow, oh) = if rot == 180 { (iw, ih) } else { (ih, iw) };
            for y in 0..oh {
                for x in 0..ow {
                    let (sx, sy) = match rot {
                        90 => (y, ih - 1 - x),
                        180 => (iw - 1 - x, ih - 1 - y),
                        _ => (iw - 1 - y, x), // 270
                    };
                    out[y * os + x] = inp[sy * is + sx];
                }
            }
        }
        o.set_pts(src.pts());
        Ok(o)
    }
}
