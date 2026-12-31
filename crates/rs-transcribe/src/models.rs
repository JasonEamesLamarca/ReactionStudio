//! Whisper model catalog and verified installation.
use rs_core::{CancelToken, Error, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ModelEntry {
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub licence: String,
    pub multilingual: bool,
    /// Accuracy order: a higher rank is a more accurate (and slower) model.
    pub rank: u8,
    /// Working memory while transcribing.
    pub ram_bytes: u64,
    /// Time per 30 s window relative to `tiny` (estimates for models that are not installed).
    pub relative_cost: f64,
}

#[derive(Deserialize)]
struct Catalog {
    model: Vec<ModelEntry>,
}

/// The built-in catalog (`models.toml`).
pub fn catalog() -> Vec<ModelEntry> {
    let c: Catalog = toml::from_str(include_str!("../models.toml")).expect("models.toml is valid");
    c.model
}

pub fn find(name: &str) -> Result<ModelEntry> {
    catalog()
        .into_iter()
        .find(|m| m.name == name)
        .ok_or_else(|| Error::InvalidInput(format!("unknown model '{name}'")))
}

/// `~/.cache/reactionstudio/models` (XDG_CACHE_HOME, or LOCALAPPDATA on Windows).
pub fn default_model_dir() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .ok_or_else(|| Error::InvalidInput("no cache directory (HOME not set)".into()))?;
    Ok(base.join("reactionstudio").join("models"))
}

/// Threads for Whisper: one per processor core, at most 8 (more does not help whisper.cpp).
///
/// Not one per logical processor: whisper.cpp's worker threads wait for each other, so when
/// they outnumber the free cores (hyper-threads, or anything else running, such as this app's
/// own window) a transcription takes many times longer. Measured on a 4-core/8-thread i7-3770
/// with one core busy: 384 s with 8 threads, 58 s with 4, for the same 171 s recording.
pub fn default_threads() -> u32 {
    let logical = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(4);
    threads_for(
        logical,
        physical_cores(),
        cfg!(any(target_arch = "x86", target_arch = "x86_64")),
    )
}

/// See [`default_threads`]. `physical`: the core count when the system tells it (ignored when it
/// cannot be right, e.g. a container that sees the host's processors). Without it, an x86
/// machine is taken to have two threads per core. With as many cores as logical processors,
/// one is left for everything else.
pub fn threads_for(logical: u32, physical: Option<u32>, x86: bool) -> u32 {
    let logical = logical.max(1);
    let cores = match physical {
        Some(p) if p >= 1 && p <= logical => p,
        _ if x86 && logical >= 4 => logical / 2,
        _ => logical,
    };
    let n = if cores == logical && logical > 2 {
        logical - 1
    } else {
        cores
    };
    n.clamp(1, 8)
}

/// The processor numbers in a Linux list such as `0-3,8,10-11` (`Cpus_allowed_list`).
pub fn parse_cpu_list(list: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for part in list.trim().split(',') {
        let mut ends = part.trim().splitn(2, '-').map(|x| x.trim().parse::<u32>());
        match (ends.next(), ends.next()) {
            (Some(Ok(a)), None) => out.push(a),
            (Some(Ok(a)), Some(Ok(b))) if a <= b && b - a < 4096 => out.extend(a..=b),
            _ => {}
        }
    }
    out
}

/// Processor cores this program may run on, where the system reports them (Linux: the allowed
/// processors of the process and the sysfs topology, so a container limited to some of the
/// host's processors counts only its own cores).
fn physical_cores() -> Option<u32> {
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let allowed = status
            .lines()
            .find_map(|l| l.strip_prefix("Cpus_allowed_list:"))?;
        let mut cores = std::collections::HashSet::new();
        for cpu in parse_cpu_list(allowed) {
            let dir = format!("/sys/devices/system/cpu/cpu{cpu}/topology");
            let read = |f: &str| std::fs::read_to_string(format!("{dir}/{f}")).ok();
            if let (Some(pkg), Some(core)) = (read("physical_package_id"), read("core_id")) {
                cores.insert((pkg.trim().to_string(), core.trim().to_string()));
            }
        }
        (!cores.is_empty()).then_some(cores.len() as u32)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// The model `name` has a file in `dir` (not verified: `ensure_model` checks its hash).
pub fn installed(name: &str, dir: &Path) -> Result<bool> {
    Ok(dir.join(file_name(&find(name)?)).is_file())
}

/// Catalogue models that have a file in `dir`, in catalogue order (not verified, as [`installed`]).
pub fn installed_names(dir: &Path) -> Vec<String> {
    catalog()
        .into_iter()
        .filter(|m| dir.join(file_name(m)).is_file())
        .map(|m| m.name)
        .collect()
}

/// Install the model `name` from a local file, or from a folder that holds `ggml-<name>.bin`.
pub fn install_from(name: &str, from: &Path, dir: &Path) -> Result<PathBuf> {
    install_entry_from(&find(name)?, from, dir)
}

/// The file `from` (or `ggml-<name>.bin` in the folder `from`) is in the folder.
pub fn available_in(name: &str, from: &Path) -> Result<bool> {
    Ok(source_file(&find(name)?, from).is_file())
}

fn source_file(m: &ModelEntry, from: &Path) -> PathBuf {
    if from.is_dir() {
        from.join(file_name(m))
    } else {
        from.to_path_buf()
    }
}

/// As [`install_from`] for a catalogue entry. The source is only read; the copy is verified
/// (size and SHA-256) before it gets its final name, and nothing is left behind when it fails.
/// A model that is already installed and valid is kept.
pub fn install_entry_from(m: &ModelEntry, from: &Path, dir: &Path) -> Result<PathBuf> {
    let src = source_file(m, from);
    if !src.is_file() {
        return Err(Error::InvalidInput(format!(
            "{} is not a file (expected the model file {})",
            src.display(),
            file_name(m)
        )));
    }
    let dest = dir.join(file_name(m));
    if dest.is_file() && verify(&dest, m)? {
        return Ok(dest);
    }
    if std::fs::metadata(&src)?.len() != m.size_bytes {
        return Err(checksum_err(m));
    }
    std::fs::create_dir_all(dir)?;
    let part = dest.with_file_name(format!(".{}.part-{}", file_name(m), uuid::Uuid::new_v4()));
    let r = std::fs::copy(&src, &part)
        .map_err(Error::from)
        .and_then(|_| verify(&part, m))
        .and_then(|ok| if ok { Ok(()) } else { Err(checksum_err(m)) })
        .and_then(|()| Ok(std::fs::rename(&part, &dest)?));
    if r.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    r.map(|()| dest)
}

/// Delete the installed model `name` from `dir`.
pub fn remove(name: &str, dir: &Path) -> Result<()> {
    let path = dir.join(file_name(&find(name)?));
    if !path.is_file() {
        return Err(Error::InvalidInput(format!(
            "model '{name}' is not installed in {}",
            dir.display()
        )));
    }
    Ok(std::fs::remove_file(path)?)
}

fn file_name(m: &ModelEntry) -> String {
    format!("ggml-{}.bin", m.name)
}

fn hex(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// Size and SHA-256 of an existing file match the catalog.
fn verify(path: &Path, m: &ModelEntry) -> Result<bool> {
    if std::fs::metadata(path)?.len() != m.size_bytes {
        return Ok(false);
    }
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()) == m.sha256)
}

fn checksum_err(m: &ModelEntry) -> Error {
    Error::Media(format!("checksum mismatch for {}", file_name(m)))
}

/// Path of the verified model `name` in `dir`. An existing file is verified (size + SHA-256) and
/// removed if it does not match. Missing models are downloaded only when `allow_download`.
pub fn ensure_model(name: &str, dir: &Path, allow_download: bool) -> Result<PathBuf> {
    ensure_entry(&find(name)?, dir, allow_download)
}

/// As [`ensure_model`]; a download stops with `Error::Cancelled` when `cancel` fires.
pub fn ensure_model_with(
    name: &str,
    dir: &Path,
    allow_download: bool,
    cancel: &CancelToken,
) -> Result<PathBuf> {
    ensure_entry_with(&find(name)?, dir, allow_download, cancel)
}

pub fn ensure_entry(m: &ModelEntry, dir: &Path, allow_download: bool) -> Result<PathBuf> {
    ensure_entry_with(m, dir, allow_download, &CancelToken::new())
}

/// Time allowed for a model body of `size` bytes: 2 minutes plus 1 Mbit/s.
pub fn body_budget(size: u64) -> Duration {
    Duration::from_secs(120 + size.saturating_mul(8) / 1_000_000)
}

pub fn ensure_entry_with(
    m: &ModelEntry,
    dir: &Path,
    allow_download: bool,
    cancel: &CancelToken,
) -> Result<PathBuf> {
    let path = dir.join(file_name(m));
    if path.exists() {
        if verify(&path, m)? {
            return Ok(path);
        }
        std::fs::remove_file(&path)?;
        return Err(checksum_err(m));
    }
    if !allow_download {
        return Err(Error::InvalidInput(format!(
            "model '{}' is not installed in {} and downloads are disabled",
            m.name,
            dir.display()
        )));
    }
    std::fs::create_dir_all(dir)?;
    download(m, &path, cancel)?;
    Ok(path)
}

fn download(m: &ModelEntry, dest: &Path, cancel: &CancelToken) -> Result<()> {
    let part = dest.with_file_name(format!(".{}.part-{}", file_name(m), uuid::Uuid::new_v4()));
    let r = fetch(m, &part, cancel);
    match r {
        Ok(()) => {
            std::fs::rename(&part, dest)?;
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

fn fetch(m: &ModelEntry, part: &Path, cancel: &CancelToken) -> Result<()> {
    let neterr = |e: ureq::Error| Error::Media(format!("download of {} failed: {e}", m.name));
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::config::Config::builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        // a total budget for the body (ureq has no per-read timeout), scaled to the file size
        .timeout_recv_body(Some(body_budget(m.size_bytes)))
        .build()
        .new_agent();
    let resp = agent.get(&m.url).call().map_err(neterr)?;
    let mut body = resp.into_body().into_reader();
    let mut out = std::fs::File::create_new(part)?;
    let mut h = Sha256::new();
    let mut total = 0u64;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        cancel.check()?;
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > m.size_bytes {
            return Err(checksum_err(m));
        }
        h.update(&buf[..n]);
        out.write_all(&buf[..n])?;
    }
    out.sync_all()?;
    if total != m.size_bytes || hex(&h.finalize()) != m.sha256 {
        return Err(checksum_err(m));
    }
    Ok(())
}
