//! Finish a live session that never finalized (crash, power loss, killed process).
use crate::journal::{Entry, Event, JournalWriter, read_journal};
use crate::live::{PARTIAL, Partial};
use crate::record::{SessionDir, sha256_file, write_meta};
use ffmpeg_next as ff;
use rs_core::time::Ns;
use rs_core::{Error, Result};
use std::path::Path;

/// End time of the last packet in a capture file (file time, from 0). A file cut off mid-cluster
/// is read up to the damage.
fn last_packet_end(path: &Path) -> Result<Ns> {
    rs_media::init();
    let mut ictx = ff::format::input(path).map_err(|e| Error::Media(format!("{}: {e}", path.display())))?;
    let mut end = Ns::ZERO;
    let tbs: Vec<ff::Rational> = ictx.streams().map(|s| s.time_base()).collect();
    for (s, p) in ictx.packets() {
        let Some(pts) = p.pts().or(p.dts()) else { continue };
        let tb = tbs[s.index()];
        let ticks = pts + p.duration().max(0);
        let t = Ns(
            (ticks as i128 * tb.numerator() as i128 * 1_000_000_000 / tb.denominator().max(1) as i128) as i64,
        );
        if t > end {
            end = t;
        }
    }
    Ok(end)
}

/// Make an interrupted session usable: append `Stop` at the end of the captured media (when the
/// journal has none) and write `session.json` from `session.partial.json`. A session that is
/// already complete is returned unchanged.
pub fn recover(dir: &Path) -> Result<SessionDir> {
    let sd = SessionDir {
        root: dir.to_path_buf(),
    };
    if !sd.journal().is_file() {
        return Err(Error::InvalidInput(format!(
            "{} holds no session journal",
            dir.display()
        )));
    }
    let entries = read_journal(&sd.journal())?;
    if entries.first().map(|e| e.ev) != Some(Event::SessionStart) {
        return Err(Error::InvalidInput(
            "journal does not begin with SessionStart".into(),
        ));
    }
    let stopped = entries.last().is_some_and(|e| e.ev == Event::Stop);
    if stopped && sd.meta_path().is_file() {
        sd.meta()?;
        return Ok(sd);
    }
    let text = std::fs::read_to_string(sd.root.join(PARTIAL))
        .map_err(|e| Error::InvalidInput(format!("cannot recover {}: no {PARTIAL} ({e})", dir.display())))?;
    let partial: Partial =
        serde_json::from_str(&text).map_err(|e| Error::InvalidInput(format!("{PARTIAL}: {e}")))?;
    let meta = partial.meta(None)?;
    if !stopped {
        let cam_end = meta.camera_start + last_packet_end(&sd.camera())?;
        let mic_end = meta.mic_start + last_packet_end(&sd.mic())?;
        let last = entries.last().map(|e| e.t).unwrap_or(Ns::ZERO);
        let t = cam_end.max(mic_end).max(last);
        let mut jw = JournalWriter::reopen(&sd.journal())?;
        jw.append(&Entry { t, ev: Event::Stop })?;
    }
    let sha = match &partial.source_path {
        Some(p) if p.is_file() => Some(sha256_file(p)?),
        _ => None,
    };
    write_meta(&sd, &partial.meta(sha)?)?;
    let _ = std::fs::remove_file(sd.root.join(PARTIAL));
    Ok(sd)
}
