//! Device lists: cameras through V4L2 ioctls on `/dev/video*` (Linux) or FFmpeg's dshow device
//! list (Windows), microphones through cpal.
use crate::camera::{CameraBackend, CameraSpec};
use rs_core::{Error, Result};
use rs_session::capture::VideoFormat;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraInfo {
    /// Device node on Linux (`/dev/video0`), `dshow:<name>` on Windows.
    pub id: String,
    pub name: String,
    /// Discrete sizes and frame rates the device offers (any pixel format), sorted, no duplicates.
    pub formats: Vec<VideoFormat>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicInfo {
    pub id: String,
    pub name: String,
    pub default: bool,
    pub rates: Vec<u32>,
    pub channels: Vec<u16>,
}

/// Capture devices on `/dev/video*`. No devices (or no `/dev`) is an empty list, not an error.
#[cfg(target_os = "linux")]
pub fn list_cameras() -> Result<Vec<CameraInfo>> {
    let Ok(dir) = std::fs::read_dir("/dev") else {
        return Ok(Vec::new());
    };
    let mut nodes: Vec<String> = dir
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.strip_prefix("video").is_some_and(|k| k.parse::<u32>().is_ok()))
        .map(|n| format!("/dev/{n}"))
        .collect();
    nodes.sort_by_key(|n| n[10..].parse::<u32>().unwrap_or(u32::MAX));
    Ok(nodes.iter().filter_map(|n| v4l2::describe(n)).collect())
}

/// DirectShow video devices as FFmpeg lists them, by friendly name (id `dshow:<name>`). Formats
/// are not listed: opening asks for 1280x720 at 30 fps and falls back to the device default.
/// No devices is an empty list, not an error.
#[cfg(windows)]
pub fn list_cameras() -> Result<Vec<CameraInfo>> {
    use ffmpeg_next::ffi;
    rs_media::init();
    let name = std::ffi::CString::new("dshow").expect("static name");
    // SAFETY: static descriptor or null.
    let fmt = unsafe { ffi::av_find_input_format(name.as_ptr()) };
    if fmt.is_null() {
        return Ok(Vec::new());
    }
    let mut list: *mut ffi::AVDeviceInfoList = std::ptr::null_mut();
    // SAFETY: fmt is a valid input format; FFmpeg allocates `list`, freed below.
    let r = unsafe {
        ffi::avdevice_list_input_sources(fmt as _, std::ptr::null(), std::ptr::null_mut(), &mut list)
    };
    let mut out = Vec::new();
    if r >= 0 && !list.is_null() {
        // SAFETY: FFmpeg filled `list` with nb_devices valid entries.
        unsafe {
            let l = &*list;
            for i in 0..l.nb_devices.max(0) as usize {
                let d = &**l.devices.add(i);
                let video = (0..d.nb_media_types.max(0) as usize)
                    .any(|k| *d.media_types.add(k) == ffi::AVMediaType::AVMEDIA_TYPE_VIDEO);
                if !video || d.device_description.is_null() {
                    continue;
                }
                let n = std::ffi::CStr::from_ptr(d.device_description)
                    .to_string_lossy()
                    .into_owned();
                out.push(CameraInfo {
                    id: format!("dshow:{n}"),
                    name: n,
                    formats: Vec::new(),
                });
            }
        }
    }
    // SAFETY: frees what avdevice_list_input_sources allocated (null is allowed).
    unsafe { ffi::avdevice_free_list_devices(&mut list) };
    Ok(out)
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn list_cameras() -> Result<Vec<CameraInfo>> {
    Ok(Vec::new())
}

/// The FFmpeg `input_format` to ask a V4L2 device for so it delivers `want` exactly: raw YUYV
/// when offered (no decode), else MJPEG. `None` when neither offers `want` (let the driver pick).
#[cfg(target_os = "linux")]
pub(crate) fn v4l2_input_format(device: &str, want: &VideoFormat) -> Option<&'static str> {
    let fmts = v4l2::formats_by_pixfmt(device)?;
    let offers = |fourcc: u32| fmts.iter().any(|(p, f)| *p == fourcc && f == want);
    if offers(v4l2::YUYV) {
        Some("yuyv422")
    } else if offers(v4l2::MJPG) {
        Some("mjpeg")
    } else {
        None
    }
}

const COMMON_RATES: [u32; 9] = [8000, 11025, 16000, 22050, 32000, 44100, 48000, 88200, 96000];

/// Input devices cpal sees on the default host (ALSA on Linux) that offer at least one capture
/// format at a common rate.
pub fn list_mics() -> Result<Vec<MicInfo>> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let default_id = host.default_input_device().and_then(|d| d.id().ok());
    let devices = host
        .input_devices()
        .map_err(|e| Error::Io(std::io::Error::other(format!("microphones: {e}"))))?;
    let mut out = Vec::new();
    for d in devices {
        let Ok(id) = d.id() else { continue };
        if id.to_string() == "alsa:null" {
            // ALSA's discard/zero-sample pcm: silence delivered faster than real time
            continue;
        }
        let name = d
            .description()
            .map(|x| x.name().to_string())
            .unwrap_or_else(|_| id.id().to_string());
        let (mut rates, mut channels) = (Vec::new(), Vec::new());
        if let Ok(cfgs) = d.supported_input_configs() {
            for c in cfgs {
                for r in COMMON_RATES {
                    if (c.min_sample_rate()..=c.max_sample_rate()).contains(&r) && !rates.contains(&r) {
                        rates.push(r);
                    }
                }
                if !channels.contains(&c.channels()) {
                    channels.push(c.channels());
                }
            }
        }
        rates.sort_unstable();
        channels.sort_unstable();
        if rates.is_empty() || channels.is_empty() {
            // a pcm that offers no capture format (ALSA rate converters, upmix, …) is no microphone
            continue;
        }
        out.push(MicInfo {
            default: default_id.as_ref() == Some(&id),
            id: id.to_string(),
            name,
            rates,
            channels,
        });
    }
    Ok(out)
}

/// Minimal V4L2 enumeration (linux/videodev2.h). Layouts are fixed by the kernel ABI.
#[cfg(target_os = "linux")]
mod v4l2 {
    use super::{CameraInfo, VideoFormat};
    use std::ffi::CString;

    const fn fourcc(a: u8, b: u8, c: u8, d: u8) -> u32 {
        a as u32 | (b as u32) << 8 | (c as u32) << 16 | (d as u32) << 24
    }
    pub const YUYV: u32 = fourcc(b'Y', b'U', b'Y', b'V');
    pub const MJPG: u32 = fourcc(b'M', b'J', b'P', b'G');

    const CAP_VIDEO_CAPTURE: u32 = 0x0000_0001;
    const CAP_DEVICE_CAPS: u32 = 0x8000_0000;
    const BUF_TYPE_VIDEO_CAPTURE: u32 = 1;
    const TYPE_DISCRETE: u32 = 1;

    #[repr(C)]
    struct Capability {
        driver: [u8; 16],
        card: [u8; 32],
        bus_info: [u8; 32],
        version: u32,
        capabilities: u32,
        device_caps: u32,
        reserved: [u32; 3],
    }
    #[repr(C)]
    struct FmtDesc {
        index: u32,
        type_: u32,
        flags: u32,
        description: [u8; 32],
        pixelformat: u32,
        mbus_code: u32,
        reserved: [u32; 3],
    }
    #[repr(C)]
    struct FrmSizeEnum {
        index: u32,
        pixel_format: u32,
        type_: u32,
        /// discrete: width, height; stepwise: 6 values
        u: [u32; 6],
        reserved: [u32; 2],
    }
    #[repr(C)]
    struct FrmIvalEnum {
        index: u32,
        pixel_format: u32,
        width: u32,
        height: u32,
        type_: u32,
        /// discrete: numerator, denominator (seconds per frame); stepwise: 6 values
        u: [u32; 6],
        reserved: [u32; 2],
    }

    const fn iowr(nr: u64, size: usize) -> u64 {
        (3 << 30) | ((size as u64) << 16) | (0x56 << 8) | nr
    }
    const QUERYCAP: u64 = (2 << 30) | ((std::mem::size_of::<Capability>() as u64) << 16) | (0x56 << 8);
    const ENUM_FMT: u64 = iowr(2, std::mem::size_of::<FmtDesc>());
    const ENUM_FRAMESIZES: u64 = iowr(74, std::mem::size_of::<FrmSizeEnum>());
    const ENUM_FRAMEINTERVALS: u64 = iowr(75, std::mem::size_of::<FrmIvalEnum>());
    const _: () = assert!(std::mem::size_of::<Capability>() == 104);
    const _: () = assert!(std::mem::size_of::<FmtDesc>() == 64);
    const _: () = assert!(std::mem::size_of::<FrmSizeEnum>() == 44);
    const _: () = assert!(std::mem::size_of::<FrmIvalEnum>() == 52);

    struct Fd(libc::c_int);
    impl Drop for Fd {
        fn drop(&mut self) {
            // SAFETY: fd opened by us, closed once.
            unsafe { libc::close(self.0) };
        }
    }

    fn open(path: &str) -> Option<Fd> {
        let c = CString::new(path).ok()?;
        // SAFETY: valid C string; the fd is owned by `Fd`.
        let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDWR | libc::O_NONBLOCK | libc::O_CLOEXEC) };
        (fd >= 0).then_some(Fd(fd))
    }

    /// ioctl with a kernel-ABI struct; true on success.
    fn ioctl<T>(fd: &Fd, req: u64, arg: &mut T) -> bool {
        // SAFETY: `arg` is a #[repr(C)] struct of exactly the size encoded in `req`.
        unsafe { libc::ioctl(fd.0, req as _, arg as *mut T) == 0 }
    }

    fn cstr(b: &[u8]) -> String {
        let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        String::from_utf8_lossy(&b[..n]).trim().to_string()
    }

    fn enumerate(fd: &Fd) -> Vec<(u32, VideoFormat)> {
        let mut out = Vec::new();
        for fi in 0..64 {
            // SAFETY: plain-old-data structs; all-zero is a valid value.
            let mut f: FmtDesc = unsafe { std::mem::zeroed() };
            f.index = fi;
            f.type_ = BUF_TYPE_VIDEO_CAPTURE;
            if !ioctl(fd, ENUM_FMT, &mut f) {
                break;
            }
            for si in 0..256 {
                let mut s: FrmSizeEnum = unsafe { std::mem::zeroed() };
                s.index = si;
                s.pixel_format = f.pixelformat;
                if !ioctl(fd, ENUM_FRAMESIZES, &mut s) || s.type_ != TYPE_DISCRETE {
                    break;
                }
                let (w, h) = (s.u[0], s.u[1]);
                for ii in 0..64 {
                    let mut i: FrmIvalEnum = unsafe { std::mem::zeroed() };
                    i.index = ii;
                    i.pixel_format = f.pixelformat;
                    i.width = w;
                    i.height = h;
                    if !ioctl(fd, ENUM_FRAMEINTERVALS, &mut i) || i.type_ != TYPE_DISCRETE {
                        break;
                    }
                    let (num, den) = (i.u[0], i.u[1]);
                    if num > 0 && den > 0 {
                        out.push((
                            f.pixelformat,
                            VideoFormat {
                                width: w,
                                height: h,
                                fps: (den, num),
                            },
                        ));
                    }
                }
            }
        }
        out
    }

    fn is_capture(fd: &Fd) -> Option<String> {
        // SAFETY: plain-old-data struct; all-zero is a valid value.
        let mut cap: Capability = unsafe { std::mem::zeroed() };
        if !ioctl(fd, QUERYCAP, &mut cap) {
            return None;
        }
        let caps = if cap.capabilities & CAP_DEVICE_CAPS != 0 {
            cap.device_caps
        } else {
            cap.capabilities
        };
        (caps & CAP_VIDEO_CAPTURE != 0).then(|| cstr(&cap.card))
    }

    pub fn describe(path: &str) -> Option<CameraInfo> {
        let fd = open(path)?;
        let name = is_capture(&fd)?;
        let mut formats: Vec<VideoFormat> = enumerate(&fd).into_iter().map(|(_, f)| f).collect();
        formats.sort_by_key(|f| (f.width, f.height, f.fps.0 * 1000 / f.fps.1.max(1)));
        formats.dedup();
        Some(CameraInfo {
            id: path.to_string(),
            name: if name.is_empty() { path.to_string() } else { name },
            formats,
        })
    }

    pub fn formats_by_pixfmt(path: &str) -> Option<Vec<(u32, VideoFormat)>> {
        let fd = open(path)?;
        is_capture(&fd)?;
        Some(enumerate(&fd))
    }
}

/// The format to ask a camera for: 1280x720 at 30 fps when offered, else the largest offered size
/// up to 1920x1080 at the rate closest to 30, else 1280x720 at 30 (the driver picks the nearest).
fn camera_format(offered: &[VideoFormat]) -> VideoFormat {
    let want = VideoFormat {
        width: 1280,
        height: 720,
        fps: (30, 1),
    };
    let fps = |f: &VideoFormat| f.fps.0 as f64 / f.fps.1.max(1) as f64;
    if offered
        .iter()
        .any(|f| f.width == 1280 && f.height == 720 && (fps(f) - 30.0).abs() < 0.5)
    {
        return want;
    }
    offered
        .iter()
        .filter(|f| f.width <= 1920 && f.height <= 1080 && fps(f) >= 14.0)
        .max_by(|a, b| {
            (a.width * a.height)
                .cmp(&(b.width * b.height))
                .then((fps(b) - 30.0).abs().total_cmp(&(fps(a) - 30.0).abs()))
        })
        .copied()
        .unwrap_or(want)
}

/// The capture for a camera id from [`list_cameras`]: `test` is a 640x360 30 fps test pattern,
/// None the first camera listed.
pub fn camera_spec(id: Option<&str>) -> Result<CameraSpec> {
    match id {
        Some("test") => Ok(CameraSpec {
            backend: CameraBackend::TestPattern,
            want: VideoFormat {
                width: 640,
                height: 360,
                fps: (30, 1),
            },
        }),
        Some(dev) if dev.starts_with("dshow:") => Ok(CameraSpec {
            backend: CameraBackend::Dshow {
                name: dev["dshow:".len()..].into(),
            },
            want: camera_format(&[]),
        }),
        Some(dev) => {
            let offered = list_cameras()?
                .into_iter()
                .find(|c| c.id == dev)
                .map(|c| c.formats)
                .unwrap_or_default();
            Ok(CameraSpec {
                backend: CameraBackend::V4l2 { device: dev.into() },
                want: camera_format(&offered),
            })
        }
        None => {
            let c = list_cameras()?.into_iter().next().ok_or_else(|| {
                Error::Unsupported("no camera found (the camera id `test` records a test pattern)".into())
            })?;
            camera_spec(Some(&c.id))
        }
    }
}
