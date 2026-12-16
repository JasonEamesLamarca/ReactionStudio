//! Local path checks. Network paths are refused for sources and projects (owner default,
//! 2026-12-16): recording and export need a disk that does not disappear.
use crate::{Error, Result};
use std::path::Path;

pub const NETWORK_PATH_MESSAGE: &str =
    "network paths are not supported; copy the file to this computer first";

/// `Err(InvalidInput)` with [`NETWORK_PATH_MESSAGE`] for a Windows network path (`\\server\share`,
/// `\\?\UNC\…`, `\\.\UNC\…`, `//server/share`, or a drive letter mapped to a share). Every other
/// path, and every path off Windows, is accepted.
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
    let Some(Component::Prefix(pre)) = p.components().next() else {
        return false;
    };
    match pre.kind() {
        Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
        // `\\.\UNC\server\share`
        Prefix::DeviceNS(n) => n.eq_ignore_ascii_case("UNC"),
        // a drive letter mapped to a share
        Prefix::Disk(l) | Prefix::VerbatimDisk(l) => drive_is_remote(l),
        Prefix::Verbatim(_) => false,
    }
}

#[cfg(windows)]
fn drive_is_remote(letter: u8) -> bool {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    const DRIVE_REMOTE: u32 = 4;
    let root: Vec<u16> = [letter as u16, b':' as u16, b'\\' as u16, 0].to_vec();
    // SAFETY: `root` is a NUL-terminated UTF-16 string that outlives the call.
    unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_REMOTE }
}

#[cfg(not(windows))]
fn is_network(_p: &Path) -> bool {
    false
}
