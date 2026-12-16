//! Records the major versions of the FFmpeg headers the bindings are built from, so the runtime
//! can refuse a different FFmpeg picked up by the linker (see `check_ffmpeg_abi`).
use std::path::PathBuf;
use std::process::Command;

const LIBS: [(&str, &str); 6] = [
    ("libavformat", "LIBAVFORMAT"),
    ("libavcodec", "LIBAVCODEC"),
    ("libavutil", "LIBAVUTIL"),
    ("libavfilter", "LIBAVFILTER"),
    ("libswscale", "LIBSWSCALE"),
    ("libswresample", "LIBSWRESAMPLE"),
];

fn include_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("FFMPEG_DIR") {
        return Some(PathBuf::from(d).join("include"));
    }
    let o = Command::new("pkg-config")
        .args(["--variable=includedir", "libavformat"])
        .output()
        .ok()?;
    o.status
        .success()
        .then(|| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
}

fn main() {
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");
    let Some(inc) = include_dir() else { return };
    let mut majors = Vec::new();
    for (dir, prefix) in LIBS {
        let p = inc.join(dir).join("version_major.h");
        println!("cargo:rerun-if-changed={}", p.display());
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        let key = format!("#define {prefix}_VERSION_MAJOR");
        let major = text
            .lines()
            .find_map(|l| l.strip_prefix(&key))
            .and_then(|v| v.trim().parse::<u32>().ok());
        match major {
            Some(m) => majors.push(m.to_string()),
            None => return,
        }
    }
    println!("cargo:rustc-env=RS_FFMPEG_HEADER_MAJORS={}", majors.join(","));
}
