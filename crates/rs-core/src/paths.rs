//! Local path checks. Network paths are refused for sources and projects (owner default,
//! 2026-12-16): recording and export need a disk that does not disappear.
use crate::{Error, Result};
use std::path::Path;

pub const NETWORK_PATH_MESSAGE: &str =
    "network paths are not supported; copy the file to this computer first";

/// `Err(InvalidInput)` with [`NETWORK_PATH_MESSAGE`] for a Windows network path (`\\server\share`,
/// `\\?\UNC\…`, `//server/share`). Every other path, and every path off Windows, is accepted.
pub fn check_local(p: &Path) -> Result<()> {
    if is_network(p) {
        return Err(Error::InvalidInput(format!(
            "{NETWORK_PATH_MESSAGE}: {}",
            p.display()
        )));
    }
    Ok(())
}

#[cfg(windows)]
fn is_network(p: &Path) -> bool {
    use std::path::{Component, Prefix};
    matches!(
        p.components().next(),
        Some(Component::Prefix(pre)) if matches!(pre.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
    )
}

#[cfg(not(windows))]
fn is_network(_p: &Path) -> bool {
    false
}
