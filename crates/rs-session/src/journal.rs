//! Append-only JSONL journal of what the user did during a session, on the session clock.
use rs_core::time::Ns;
use rs_core::{Error, Result};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;

/// A user or session action. `src` values are positions in the original media.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Event {
    SessionStart,
    Play { src: Ns },
    Pause { src: Ns },
    Seek { from: Ns, to: Ns },
    Rate { rate: f64 },
    SessionPause,
    SessionResume,
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Session monotonic clock.
    pub t: Ns,
    pub ev: Event,
}

/// Writes one JSON line per entry and syncs it to disk before returning.
pub struct JournalWriter {
    file: File,
    last: Option<Ns>,
}

impl JournalWriter {
    pub fn create(path: &Path) -> Result<Self> {
        let file = OpenOptions::new().create_new(true).append(true).open(path)?;
        Ok(JournalWriter { file, last: None })
    }

    /// Continue an existing journal (after a crash). A final line without its newline is cut off
    /// first, so the next entry starts on a line of its own.
    pub fn reopen(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        if !text.is_empty() && !text.ends_with('\n') {
            let keep = text.rfind('\n').map(|i| i + 1).unwrap_or(0);
            OpenOptions::new().write(true).open(path)?.set_len(keep as u64)?;
        }
        let last = read_journal(path)?.last().map(|e| e.t);
        let file = OpenOptions::new().append(true).open(path)?;
        Ok(JournalWriter { file, last })
    }

    pub fn append(&mut self, e: &Entry) -> Result<()> {
        if self.last.is_some_and(|l| e.t < l) {
            return Err(Error::InvalidInput("journal time went backwards".into()));
        }
        let mut line = serde_json::to_string(e).map_err(|x| Error::InvalidInput(x.to_string()))?;
        line.push('\n');
        self.file.write_all(line.as_bytes())?;
        self.file.sync_data()?;
        self.last = Some(e.t);
        Ok(())
    }
}

/// Read a journal. A final line without its newline (crash mid-write) is ignored;
/// any other malformed line, or time going backwards, is an error.
pub fn read_journal(path: &Path) -> Result<Vec<Entry>> {
    let text = std::fs::read_to_string(path)?;
    let complete = text.ends_with('\n');
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<Entry> = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Entry>(line) {
            Ok(e) => {
                if out.last().is_some_and(|l| e.t < l.t) {
                    return Err(Error::InvalidInput(format!(
                        "journal line {}: time went backwards",
                        i + 1
                    )));
                }
                out.push(e);
            }
            Err(_) if i == lines.len() - 1 && !complete => break,
            Err(x) => return Err(Error::InvalidInput(format!("journal line {}: {x}", i + 1))),
        }
    }
    Ok(out)
}
