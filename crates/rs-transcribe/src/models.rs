//! Whisper model catalog and verified installation.
use rs_core::{CancelToken, Error, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ModelEntry {
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub licence: String,
    pub multilingual: bool,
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

/// The model `name` has a file in `dir` (not verified: `ensure_model` checks its hash).
pub fn installed(name: &str, dir: &Path) -> Result<bool> {
    Ok(dir.join(file_name(&find(name)?)).is_file())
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
