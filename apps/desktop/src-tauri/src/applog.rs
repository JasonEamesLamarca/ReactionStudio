//! The app's log file, `<data_dir>/logs/reactionstudio.log`: errors returned to the window and
//! failed jobs, one line each (`<UTC time> <level> <message>`). Above [`LIMIT`] bytes the file
//! moves to `reactionstudio.log.1` (replacing the older one) and a new file starts.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Size at which the log file is rotated.
pub const LIMIT: u64 = 5 * 1024 * 1024;

pub struct Log {
    path: PathBuf,
    limit: u64,
    lock: Mutex<()>,
}

impl Log {
    /// The log in `dir` (created if missing), rotated at [`LIMIT`].
    pub fn open(dir: &Path) -> std::io::Result<Log> {
        Log::with_limit(dir, LIMIT)
    }

    pub fn with_limit(dir: &Path, limit: u64) -> std::io::Result<Log> {
        std::fs::create_dir_all(dir)?;
        Ok(Log {
            path: dir.join("reactionstudio.log"),
            limit,
            lock: Mutex::new(()),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Append one line. A log that cannot be written must never break the app: errors are ignored.
    pub fn write(&self, level: &str, msg: &str) {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        // one entry, one line
        let line = format!("{} {level} {}\n", utc_stamp(secs), msg.replace(['\r', '\n'], " "));
        let len = std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        if len > 0 && len + line.len() as u64 > self.limit {
            let mut old = self.path.clone().into_os_string();
            old.push(".1");
            let _ = std::fs::rename(&self.path, PathBuf::from(old));
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&self.path) {
            let _ = f.write_all(line.as_bytes());
        }
    }
}

/// `secs` since 1970 as `YYYY-MM-DDTHH:MM:SSZ` (UTC).
pub fn utc_stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // days to civil date (H. Hinnant, "chrono-Compatible Low-Level Date Algorithms")
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        rem / 60 % 60,
        rem % 60
    )
}
