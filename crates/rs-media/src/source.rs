//! Where media comes from, and how it is opened without exposing FFmpeg's protocol zoo.
use crate::{fferr, init};
use ffmpeg_next as ff;
use rs_core::{Error, Result};
use std::net::IpAddr;
use std::path::PathBuf;
use url::{Host, Url};

/// A media location the engine is allowed to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaSource {
    File(PathBuf),
    Url(Url),
}

fn has_scheme(s: &str) -> bool {
    // RFC 3986 scheme followed by ':'; a single letter is a Windows drive ("C:\...").
    match s.find(':') {
        Some(i) if i >= 2 => {
            let scheme = &s[..i];
            scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        }
        _ => false,
    }
}

fn forbidden_host(h: &Host<&str>) -> bool {
    let ip_bad = |ip: IpAddr| match ip {
        IpAddr::V4(v) => v.is_loopback() || v.is_link_local() || v.is_unspecified() || v.is_broadcast(),
        IpAddr::V6(v) => v.is_loopback() || v.is_unspecified() || (v.segments()[0] & 0xffc0) == 0xfe80,
    };
    match h {
        Host::Domain(d) => {
            d.eq_ignore_ascii_case("localhost") || d.to_ascii_lowercase().ends_with(".localhost")
        }
        Host::Ipv4(v) => ip_bad(IpAddr::V4(*v)),
        Host::Ipv6(v) => ip_bad(IpAddr::V6(*v)),
    }
}

impl MediaSource {
    /// Parse a user-supplied location. Only plain paths, and `http(s)` URLs when `allow_remote`
    /// is set, are accepted; every other FFmpeg protocol (`concat:`, `file:`, `pipe:`, ...) is
    /// rejected, as are loopback and link-local hosts.
    pub fn parse(s: &str, allow_remote: bool) -> Result<MediaSource> {
        if !has_scheme(s) {
            return Ok(MediaSource::File(PathBuf::from(s)));
        }
        let url = Url::parse(s).map_err(|e| Error::InvalidInput(format!("bad URL: {e}")))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(Error::InvalidInput(format!(
                "unsupported scheme '{}'",
                url.scheme()
            )));
        }
        if !allow_remote {
            return Err(Error::InvalidInput("remote sources need --allow-remote".into()));
        }
        match url.host() {
            Some(h) if !forbidden_host(&h) => Ok(MediaSource::Url(url)),
            _ => Err(Error::InvalidInput("URL host not allowed".into())),
        }
    }

    /// Open for demuxing with a protocol whitelist matching the source kind.
    pub fn open(&self) -> Result<ff::format::context::Input> {
        init();
        let mut opts = ff::Dictionary::new();
        let target = match self {
            MediaSource::File(p) => {
                rs_core::paths::check_local(p)?;
                opts.set("protocol_whitelist", "file");
                // "file:" prefix so names like "concat:x" or "-x" are never read as protocols/options
                let abs = std::path::absolute(p)?;
                format!(
                    "file:{}",
                    abs.to_str()
                        .ok_or_else(|| Error::InvalidInput("non-UTF-8 path".into()))?
                )
            }
            MediaSource::Url(u) => {
                opts.set("protocol_whitelist", "http,https,tcp,tls");
                u.as_str().to_owned()
            }
        };
        ff::format::input_with_dictionary(&target, opts).map_err(fferr)
    }
}
