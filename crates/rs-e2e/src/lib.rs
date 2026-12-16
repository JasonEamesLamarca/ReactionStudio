//! End-to-end checks of a recorded session against its exports (used by `rs-sync-check`).
use rs_core::time::Ns;
use rs_core::{Error, Result};
use rs_session::journal::read_journal;
use rs_session::record::SessionDir;
use rs_session::timeline::{CompositeTimeline, SegKind, reconstruct};

/// Where an output instant comes from: the session time, and the source position shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct At {
    pub session: Ns,
    pub src: Ns,
}

/// The session time and source position at output time `out`, or None outside the timeline.
pub fn at(tl: &CompositeTimeline, out: Ns) -> Option<At> {
    let s = tl
        .segments
        .iter()
        .find(|s| s.out_start <= out && out < s.out_end)?;
    let d = out - s.out_start;
    let src = match s.kind {
        SegKind::Play { src_start, rate } => src_start + Ns((d.0 as f64 * rate).round() as i64),
        SegKind::Freeze { src_pos } => src_pos,
    };
    Some(At {
        session: s.session_start + d,
        src,
    })
}

pub fn timeline(sd: &SessionDir) -> Result<CompositeTimeline> {
    reconstruct(&read_journal(&sd.journal())?, sd.meta()?.source_duration)
}

/// Output instants to check: the middle of each of up to `n` segments of at least 0.6 s (in a
/// freeze the source frame stays put while the camera keeps moving; both are checked).
pub fn check_points(tl: &CompositeTimeline, n: usize) -> Vec<Ns> {
    tl.segments
        .iter()
        .filter(|s| s.out_end - s.out_start >= Ns::from_millis(600))
        .take(n)
        .map(|s| s.out_start + Ns((s.out_end - s.out_start).0 / 2))
        .collect()
}

/// The decoded (pts, index) nearest to `t` seconds, if within half a frame at `fps`.
pub fn nearest(frames: &[(f64, u32)], t: f64, fps: f64) -> Result<(f64, u32)> {
    frames
        .iter()
        .copied()
        .min_by(|a, b| (a.0 - t).abs().total_cmp(&(b.0 - t).abs()))
        .filter(|f| (f.0 - t).abs() <= 0.5 / fps + 1e-6)
        .ok_or_else(|| Error::Media(format!("no readable barcode frame at {t:.3} s")))
}

/// Standard deviation of the grey levels of a BGRA (or BGRX) image, 0..1: the end-to-end test's
/// "does the stage show a picture" measure (ImageMagick's `-colorspace Gray` +
/// `%[fx:standard_deviation]` on Linux). Grey is Rec. 709 luma.
pub fn grey_stddev(bgra: &[u8]) -> f64 {
    let (px, _) = bgra.as_chunks::<4>();
    let Some(first) = px.first() else {
        return 0.0;
    };
    let grey = |p: &[u8; 4]| (0.0722 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.2126 * p[2] as f64) / 255.0;
    // shifted by the first pixel: exact for a flat image, and no loss from a large mean
    let g0 = grey(first);
    let n = px.len() as f64;
    let (sum, sq) = px.iter().fold((0.0, 0.0), |(s, q), p| {
        let d = grey(p) - g0;
        (s + d, q + d * d)
    });
    (sq / n - (sum / n).powi(2)).max(0.0).sqrt()
}
