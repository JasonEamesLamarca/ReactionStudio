//! `media inspect` and `diagnostics`.
use super::secs;
use crate::Out;
use ffmpeg_next as ff;
use rs_core::{Error, Result};
use rs_media::{MediaSource, StreamKind, probe};
use serde_json::{Value, json};

pub fn inspect(src: &str, allow_remote: bool) -> Result<Out> {
    let ms = MediaSource::parse(src, allow_remote)?;
    if let MediaSource::File(p) = &ms
        && !p.is_file()
    {
        return Err(Error::InvalidInput(format!("{} not found", p.display())));
    }
    let info = probe(&ms)?;
    let streams: Vec<Value> = info
        .streams
        .iter()
        .map(|s| {
            json!({
                "index": s.index,
                "kind": match s.kind { StreamKind::Video => "video", StreamKind::Audio => "audio", StreamKind::Subtitle => "subtitle", StreamKind::Data => "data", StreamKind::Other => "other" },
                "codec": s.codec, "width": s.width, "height": s.height,
                "fps": s.fps.map(|(n, d)| n as f64 / d.max(1) as f64),
                "sample_rate": s.sample_rate, "channels": s.channels,
                "language": s.language, "title": s.title, "default": s.default,
                "rotation": s.rotation, "sar": [s.sar.0, s.sar.1],
            })
        })
        .collect();
    let mut text = format!(
        "{}: {} , {}\n",
        src,
        info.container,
        info.duration
            .map(|d| format!("{:.3} s", d.as_secs_f64()))
            .unwrap_or_else(|| "unknown duration".into())
    );
    for s in &streams {
        text += &format!(
            "  #{} {} {}\n",
            s["index"],
            s["kind"].as_str().unwrap_or(""),
            s["codec"].as_str().unwrap_or("")
        );
    }
    Ok(Out::ok(
        json!({"container": info.container, "duration_s": info.duration.map(secs), "streams": streams}),
        text.trim_end(),
    ))
}

fn version(v: u32) -> String {
    format!("{}.{}.{}", v >> 16, (v >> 8) & 0xff, v & 0xff)
}

/// `/proc/meminfo` values in bytes (Linux only).
fn memory() -> Value {
    let Ok(m) = std::fs::read_to_string("/proc/meminfo") else {
        return Value::Null;
    };
    let get = |k: &str| {
        m.lines()
            .find(|l| l.starts_with(k))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<u64>().ok())
            .map(|kb| kb * 1024)
    };
    json!({"total_bytes": get("MemTotal:"), "available_bytes": get("MemAvailable:")})
}

#[cfg(unix)]
fn disk_free(path: &std::path::Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: valid NUL-terminated path and a zeroed out-struct of the right type.
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    #[allow(clippy::unnecessary_cast)] // field widths differ between platforms
    Some(st.f_bavail as u64 * st.f_frsize as u64)
}

/// Not implemented off Unix yet (Plan 3 adds Windows).
#[cfg(not(unix))]
fn disk_free(_path: &std::path::Path) -> Option<u64> {
    None
}

pub fn diagnostics() -> Result<Out> {
    let conf = ff::util::configuration().to_string();
    let lic = ff::util::license().to_string();
    let enc = |n: &str| ff::encoder::find_by_name(n).is_some();
    let encoders = json!({
        "libx264": enc("libx264"), "aac": enc("aac"), "mov_text": enc("mov_text"), "subrip": enc("subrip"),
        "h264_nvenc": enc("h264_nvenc"), "h264_vaapi": enc("h264_vaapi"), "h264_qsv": enc("h264_qsv"),
        "h264_videotoolbox": enc("h264_videotoolbox"), "h264_mf": enc("h264_mf"), "h264_mediacodec": enc("h264_mediacodec"),
    });
    let cwd = std::env::current_dir()?;
    let models = rs_transcribe::models::default_model_dir().ok();
    let installed: Vec<String> = models
        .as_ref()
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|it| {
            it.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("ggml-") && n.ends_with(".bin"))
                .collect()
        })
        .unwrap_or_default();
    let v = json!({
        "reactionstudio": env!("CARGO_PKG_VERSION"),
        "ffmpeg": {
            "libavutil": version(ff::util::version()),
            "libavcodec": version(ff::codec::version()),
            "libavformat": version(ff::format::version()),
            "license": lic, "configuration": conf,
            "abi_check": match rs_media::check_ffmpeg_abi() { Ok(()) => "ok".to_string(), Err(e) => e.to_string() },
        },
        "encoders": encoders,
        "cpu": {"logical": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1), "arch": std::env::consts::ARCH},
        "os": std::env::consts::OS,
        "memory": memory(),
        "disk": {"path": cwd.to_string_lossy(), "free_bytes": disk_free(&cwd)},
        "whisper_models": {"dir": models.map(|d| d.to_string_lossy().into_owned()), "installed": installed},
    });
    let text = format!(
        "ReactionStudio {}\nFFmpeg licence: {}\nlibx264: {}  aac: {}  mov_text: {}\nCPUs: {}\nFree disk: {}",
        v["reactionstudio"].as_str().unwrap_or(""),
        v["ffmpeg"]["license"].as_str().unwrap_or(""),
        v["encoders"]["libx264"],
        v["encoders"]["aac"],
        v["encoders"]["mov_text"],
        v["cpu"]["logical"],
        v["disk"]["free_bytes"],
    );
    Ok(Out::ok(v, text))
}
