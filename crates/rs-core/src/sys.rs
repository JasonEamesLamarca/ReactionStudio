//! Platform queries: free disk space and memory (statvfs and /proc on Unix, Win32 on Windows).
use crate::{Error, Result};
use std::path::Path;

/// Physical memory in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    pub total: u64,
    pub available: u64,
}

/// Bytes available to the current user on the volume holding `p`.
#[cfg(unix)]
pub fn free_bytes(p: &Path) -> Result<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes())
        .map_err(|_| Error::InvalidInput("path contains NUL".into()))?;
    // SAFETY: valid C string and a zeroed out-struct of the right type.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return Err(Error::Io(std::io::Error::last_os_error()));
    }
    #[allow(clippy::unnecessary_cast)] // field widths differ between platforms
    Ok(st.f_bavail as u64 * st.f_frsize as u64)
}

/// Bytes available to the current user on the volume holding `p`.
#[cfg(windows)]
pub fn free_bytes(p: &Path) -> Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let w: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
    if w[..w.len() - 1].contains(&0) {
        return Err(Error::InvalidInput("path contains NUL".into()));
    }
    let mut avail = 0u64;
    // SAFETY: NUL-terminated wide path; the out-pointers are valid or null.
    let ok =
        unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, std::ptr::null_mut(), std::ptr::null_mut()) };
    if ok == 0 {
        return Err(Error::Io(std::io::Error::last_os_error()));
    }
    Ok(avail)
}

/// Physical memory, or `None` when the platform does not say.
#[cfg(target_os = "linux")]
pub fn memory() -> Option<Memory> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let get = |key: &str| -> Option<u64> {
        let line = info.lines().find(|l| l.starts_with(key))?;
        Some(
            line[key.len()..]
                .trim()
                .trim_end_matches("kB")
                .trim()
                .parse::<u64>()
                .ok()?
                * 1024,
        )
    };
    Some(Memory {
        total: get("MemTotal:")?,
        available: get("MemAvailable:")?,
    })
}

/// Physical memory, or `None` when the platform does not say.
#[cfg(windows)]
pub fn memory() -> Option<Memory> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: zeroed struct with dwLength set, as the API requires.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return None;
    }
    Some(Memory {
        total: m.ullTotalPhys,
        available: m.ullAvailPhys,
    })
}

/// Physical memory, or `None` when the platform does not say.
#[cfg(not(any(target_os = "linux", windows)))]
pub fn memory() -> Option<Memory> {
    None
}
