//! Hardware H.264 encoders (ADR-0008): a runtime probe that encodes real frames, and one encoder
//! type for export that wraps libx264, encoders fed with software frames (NVENC, AMF, Media
//! Foundation) and VA-API (frames uploaded to the GPU).
use crate::encode::OutStream;
use crate::{fferr, received};
use ff::{Rational, codec, encoder, format, frame};
use ffmpeg_next as ff;
use rs_core::{Error, Result};
use serde::Serialize;
use std::sync::OnceLock;

#[cfg(target_os = "linux")]
mod vaapi;

/// The software encoder every machine has.
pub const SOFTWARE: &str = "libx264";

#[cfg(feature = "fault-inject")]
const FAULTY: &str = "libx264-faulty";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum EncoderKind {
    Software,
    Nvenc,
    Vaapi,
    Amf,
    MediaFoundation,
}

#[derive(Debug, Clone, Serialize)]
pub struct EncoderInfo {
    /// FFmpeg encoder name.
    pub name: &'static str,
    pub kind: EncoderKind,
    /// It encoded real frames on this machine.
    pub usable: bool,
    /// Why it is not usable (FFmpeg's error), or the device it uses.
    pub detail: String,
}

/// libx264 settings; hardware encoders use the bit-rate rule of ADR-0008 instead.
#[derive(Debug, Clone)]
pub struct Quality {
    pub crf: u8,
    pub preset: String,
}

/// Candidates in order of preference; libx264 last.
pub fn candidates() -> &'static [(&'static str, EncoderKind)] {
    use EncoderKind::*;
    #[cfg(windows)]
    {
        &[
            ("h264_nvenc", Nvenc),
            ("h264_amf", Amf),
            ("h264_mf", MediaFoundation),
            (SOFTWARE, Software),
        ]
    }
    #[cfg(not(windows))]
    {
        &[("h264_nvenc", Nvenc), ("h264_vaapi", Vaapi), (SOFTWARE, Software)]
    }
}

struct Probed {
    info: Vec<EncoderInfo>,
    vaapi_device: Option<String>,
}

fn probed() -> &'static Probed {
    static P: OnceLock<Probed> = OnceLock::new();
    P.get_or_init(|| {
        crate::init();
        // An encoder that cannot open here is reported in `detail`; FFmpeg's own error lines
        // for it would only be noise on stderr (unless RS_FFMPEG_LOG asks for them). `init` sets
        // Error; restore that afterwards.
        let diag = crate::diagnostic_log_level();
        ff::log::set_level(diag.unwrap_or(ff::log::Level::Quiet));
        let mut vaapi_device = None;
        let info = candidates()
            .iter()
            .map(|&(name, kind)| {
                let (usable, detail) = match try_encoder(name, kind) {
                    Ok(dev) => {
                        if kind == EncoderKind::Vaapi {
                            vaapi_device = dev.clone();
                        }
                        (true, dev.unwrap_or_default())
                    }
                    Err(e) => (false, e.to_string()),
                };
                EncoderInfo {
                    name,
                    kind,
                    usable,
                    detail,
                }
            })
            .collect();
        ff::log::set_level(diag.unwrap_or(ff::log::Level::Error));
        Probed { info, vaapi_device }
    })
}

/// Every candidate, probed once per process by encoding 10 frames of 320×240 at 30 fps.
pub fn probe() -> &'static [EncoderInfo] {
    &probed().info
}

/// A name `VideoEnc::open` accepts: a candidate (usable or not), or the test-only alias.
pub fn known(name: &str) -> bool {
    #[cfg(feature = "fault-inject")]
    if name == FAULTY {
        return true;
    }
    candidates().iter().any(|(n, _)| *n == name)
}

/// The encoder encoded real frames on this machine (the test-only alias counts as usable).
pub fn usable(name: &str) -> bool {
    #[cfg(feature = "fault-inject")]
    if name == FAULTY {
        return true;
    }
    probe().iter().any(|e| e.usable && e.name == name)
}

fn kind_of(name: &str) -> Result<EncoderKind> {
    candidates()
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, k)| *k)
        .ok_or_else(|| Error::InvalidInput(format!("unknown video encoder '{name}'")))
}

/// Ok(device) when `name` encodes real frames here.
fn try_encoder(name: &str, kind: EncoderKind) -> Result<Option<String>> {
    let fr = Rational(30, 1);
    let q = Quality {
        crf: 23,
        preset: "ultrafast".into(),
    };
    let devices: Vec<Option<String>> = if kind == EncoderKind::Vaapi {
        let d = render_nodes();
        if d.is_empty() {
            return Err(Error::Unsupported("no /dev/dri render node".into()));
        }
        d.into_iter().map(Some).collect()
    } else {
        vec![None]
    };
    let mut last = Error::Unsupported("not tried".into());
    for dev in devices {
        match open_core(name, kind, 320, 240, fr.invert(), fr, &q, false, dev.as_deref())
            .and_then(|mut c| c.smoke_test(10))
        {
            Ok(()) => return Ok(dev),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn render_nodes() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("/dev/dri")
        .map(|it| {
            it.flatten()
                .map(|e| e.path().to_string_lossy().into_owned())
                .filter(|p| p.contains("renderD"))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

struct Core {
    enc: encoder::Video,
    conv: Option<(ff::software::scaling::Context, format::Pixel)>,
    #[cfg(target_os = "linux")]
    up: Option<vaapi::Upload>,
}

fn pick_pixel(codec: ff::Codec, kind: EncoderKind) -> Result<format::Pixel> {
    let v = codec.video().map_err(fferr)?;
    let fm: Vec<format::Pixel> = v.formats().map(|i| i.collect()).unwrap_or_default();
    input_pixel(kind, &fm).map_err(|e| match e {
        Error::Unsupported(m) => Error::Unsupported(format!("encoder '{}': {m}", codec.name())),
        e => e,
    })
}

/// The pixel format to feed a hardware encoder that `offered` these input formats (FFmpeg's list;
/// empty means any). Media Foundation gets NV12 when offered: FFmpeg's h264_mf lists yuv420p too,
/// but hardware MFTs may take NV12 only (winarm-laptop's QCOM encoder: NV12 and P010).
pub fn input_pixel(kind: EncoderKind, offered: &[format::Pixel]) -> Result<format::Pixel> {
    use format::Pixel::{NV12, YUV420P};
    if kind == EncoderKind::MediaFoundation && offered.contains(&NV12) {
        Ok(NV12)
    } else if offered.is_empty() || offered.contains(&YUV420P) {
        Ok(YUV420P)
    } else if offered.contains(&NV12) {
        Ok(NV12)
    } else {
        Err(Error::Unsupported("takes neither yuv420p nor nv12".into()))
    }
}

#[allow(clippy::too_many_arguments)]
fn open_core(
    name: &str,
    kind: EncoderKind,
    w: u32,
    h: u32,
    tb: Rational,
    fr: Rational,
    q: &Quality,
    global_header: bool,
    device: Option<&str>,
) -> Result<Core> {
    let codec = encoder::find_by_name(name)
        .ok_or_else(|| Error::Unsupported(format!("encoder '{name}' is not in this FFmpeg build")))?;
    let mut ctx = codec::context::Context::new_with_codec(codec)
        .encoder()
        .video()
        .map_err(fferr)?;
    ctx.set_width(w);
    ctx.set_height(h);
    ctx.set_time_base(tb);
    ctx.set_frame_rate(Some(fr));
    if global_header {
        ctx.set_flags(codec::Flags::GLOBAL_HEADER);
    }
    let mut opts = ff::Dictionary::new();
    let mut sw_pix = format::Pixel::YUV420P;
    #[cfg(target_os = "linux")]
    let mut up = None;
    match kind {
        EncoderKind::Software => {
            ctx.set_format(format::Pixel::YUV420P);
            opts.set("crf", &q.crf.to_string());
            opts.set("preset", &q.preset);
        }
        _ => {
            let fps = f64::from(fr).max(1.0);
            let target = (w as f64 * h as f64 * fps * 0.1) as u64;
            opts.set("b", &target.to_string());
            opts.set("maxrate", &(target * 3 / 2).to_string());
            opts.set("bufsize", &(target * 3).to_string());
            opts.set("g", &((fps * 2.0).round() as u64).to_string());
            if kind == EncoderKind::MediaFoundation {
                opts.set("hw_encoding", "1");
            }
            if kind == EncoderKind::Vaapi {
                #[cfg(target_os = "linux")]
                {
                    let dev = device.ok_or_else(|| Error::Unsupported("no VA-API device".into()))?;
                    let u = vaapi::Upload::new(dev, w, h)?;
                    // SAFETY: the context is not open yet; the encoder takes its own reference.
                    unsafe { u.attach(ctx.as_mut_ptr()) };
                    ctx.set_format(format::Pixel::VAAPI);
                    sw_pix = format::Pixel::NV12;
                    up = Some(u);
                }
                #[cfg(not(target_os = "linux"))]
                {
                    let _ = device;
                    return Err(Error::Unsupported("VA-API is Linux only".into()));
                }
            } else {
                sw_pix = pick_pixel(codec, kind)?;
                ctx.set_format(sw_pix);
            }
        }
    }
    let enc = ctx.open_with(opts).map_err(fferr)?;
    let conv = if sw_pix == format::Pixel::YUV420P {
        None
    } else {
        let c = ff::software::scaling::Context::get(
            format::Pixel::YUV420P,
            w,
            h,
            sw_pix,
            w,
            h,
            ff::software::scaling::Flags::POINT,
        )
        .map_err(fferr)?;
        Some((c, sw_pix))
    };
    Ok(Core {
        enc,
        conv,
        #[cfg(target_os = "linux")]
        up,
    })
}

impl Core {
    fn send(&mut self, f: Option<&frame::Video>) -> Result<()> {
        let Some(f) = f else {
            return self.enc.send_eof().map_err(fferr);
        };
        let converted;
        let sw: &frame::Video = match &mut self.conv {
            Some((c, pix)) => {
                let mut o = frame::Video::new(*pix, f.width(), f.height());
                c.run(f, &mut o).map_err(fferr)?;
                o.set_pts(f.pts());
                converted = o;
                &converted
            }
            None => f,
        };
        #[cfg(target_os = "linux")]
        if let Some(u) = &self.up {
            let hw = u.upload(sw)?;
            return self.enc.send_frame(&hw).map_err(fferr);
        }
        self.enc.send_frame(sw).map_err(fferr)
    }

    /// Encode `n` grey frames and require at least one packet.
    fn smoke_test(&mut self, n: i64) -> Result<()> {
        let (w, h) = (self.enc.width(), self.enc.height());
        let mut f = frame::Video::new(format::Pixel::YUV420P, w, h);
        for p in 0..3 {
            let d = f.data_mut(p);
            d.fill(if p == 0 { 100 } else { 128 });
        }
        let mut packets = 0;
        let mut pkt = ff::Packet::empty();
        for i in 0..n {
            f.set_pts(Some(i));
            self.send(Some(&f))?;
            while !received(self.enc.receive_packet(&mut pkt))? {
                packets += 1;
            }
        }
        self.send(None)?;
        while !received(self.enc.receive_packet(&mut pkt))? {
            packets += 1;
        }
        if packets == 0 {
            return Err(Error::Media("encoder produced no packets".into()));
        }
        Ok(())
    }
}

/// One video encoder for export: open by FFmpeg name (a candidate), feed YUV420P frames.
pub struct VideoEnc {
    core: Core,
    name: String,
    fail_after: Option<u64>,
    sent: u64,
}

impl VideoEnc {
    pub fn open(
        octx: &mut format::context::Output,
        name: &str,
        w: u32,
        h: u32,
        tb: Rational,
        fr: Rational,
        q: &Quality,
    ) -> Result<(VideoEnc, OutStream)> {
        #[allow(unused_mut)]
        let (mut real, mut fail_after) = (name, None);
        #[cfg(feature = "fault-inject")]
        if name == FAULTY {
            (real, fail_after) = (SOFTWARE, Some(30));
        }
        let kind = kind_of(real)?;
        let device = (kind == EncoderKind::Vaapi)
            .then(|| probed().vaapi_device.clone())
            .flatten();
        let global = octx.format().flags().contains(format::Flags::GLOBAL_HEADER);
        let codec = encoder::find_by_name(real)
            .ok_or_else(|| Error::Unsupported(format!("encoder '{real}' is not in this FFmpeg build")))?;
        let core = open_core(real, kind, w, h, tb, fr, q, global, device.as_deref())?;
        let mut ost = octx.add_stream(codec).map_err(fferr)?;
        ost.set_parameters(&core.enc);
        ost.set_time_base(tb);
        let per_frame = (f64::from(fr.invert()) / f64::from(tb)).round().max(1.0) as i64;
        let index = ost.index();
        Ok((
            VideoEnc {
                core,
                name: name.to_string(),
                fail_after,
                sent: 0,
            },
            OutStream {
                index,
                enc_tb: tb,
                default_duration: per_frame,
            },
        ))
    }

    /// The name it was opened with.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Send `f` (None = end of stream) and write every packet the encoder returns.
    pub fn encode(
        &mut self,
        octx: &mut format::context::Output,
        os: &OutStream,
        f: Option<&frame::Video>,
    ) -> Result<()> {
        if let (Some(n), Some(_)) = (self.fail_after, f)
            && self.sent >= n
        {
            return Err(Error::Media(format!("{}: simulated encoder failure", self.name)));
        }
        self.core.send(f)?;
        if f.is_some() {
            self.sent += 1;
        }
        let out_tb = octx
            .stream(os.index)
            .ok_or_else(|| Error::Media("missing output stream".into()))?
            .time_base();
        let mut pkt = ff::Packet::empty();
        while !received(self.core.enc.receive_packet(&mut pkt))? {
            pkt.set_stream(os.index);
            if pkt.duration() == 0 && os.default_duration > 0 {
                pkt.set_duration(os.default_duration);
            }
            pkt.rescale_ts(os.enc_tb, out_tb);
            pkt.write_interleaved(octx).map_err(fferr)?;
        }
        Ok(())
    }
}
