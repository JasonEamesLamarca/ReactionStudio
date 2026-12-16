//! `rs-sync-check <session dir> <combined.mp4> <reaction.mp4>`: at the middle of up to three
//! timeline segments (play or freeze), the source barcode in combined.mp4 must be the frame the journal says (± 1 frame),
//! and the camera barcode in reaction.mp4 (the session frame index of the barcode test camera)
//! must match the session time within 40 ms. Prints a JSON report; exit 1 on a mismatch.
use rs_core::time::Ns;
use rs_e2e::{at, check_points, nearest, timeline};
use rs_session::record::SessionDir;
use rs_testkit::analyze::{Rect, frame_indices};
use serde_json::json;
use std::path::PathBuf;

const FPS: f64 = 30.0;

fn run() -> rs_core::Result<bool> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [dir, combined, reaction] = a.as_slice() else {
        return Err(rs_core::Error::InvalidInput(
            "usage: rs-sync-check <session dir> <combined.mp4> <reaction.mp4>".into(),
        ));
    };
    let sd = SessionDir {
        root: PathBuf::from(dir),
    };
    let tl = timeline(&sd)?;
    let meta = sd.meta()?;
    let (sw, sh) = rs_media::probe(&rs_media::MediaSource::File(combined.into()))?
        .streams
        .iter()
        .find(|s| s.kind == rs_media::StreamKind::Video)
        .and_then(|s| Some((s.width?, s.height?)))
        .ok_or_else(|| rs_core::Error::Media("combined has no video".into()))?;
    // the source barcode is in the top quarter; the pip sits in a bottom corner
    let src_frames = frame_indices(combined.as_ref(), Rect::full(sw, sh))?;
    let cam_frames = frame_indices(reaction.as_ref(), Rect::full(meta.camera.0, meta.camera.1))?;
    let mut ok = true;
    let mut points = Vec::new();
    for out in check_points(&tl, 3) {
        let w = at(&tl, out).expect("check point inside the timeline");
        let t = out.as_secs_f64();
        let (spts, sidx) = nearest(&src_frames, t, FPS)?;
        let want_src = (w.src.as_secs_f64() * FPS).round();
        let src_ok = (sidx as f64 - want_src).abs() <= 1.0;
        let (cpts, cidx) = nearest(&cam_frames, t, FPS)?;
        // the camera frame shown at `cpts` was captured at session time ≈ index / fps
        let want_session = at(&tl, Ns::from_secs_f64(cpts))
            .map(|x| x.session.as_secs_f64())
            .unwrap_or(f64::NAN);
        let cam_err_ms = (cidx as f64 / FPS - want_session) * 1000.0;
        let cam_ok = cam_err_ms.abs() <= 40.0;
        ok &= src_ok && cam_ok;
        points.push(json!({
            "out_s": t, "source": {"pts": spts, "index": sidx, "expected": want_src, "ok": src_ok},
            "camera": {"pts": cpts, "index": cidx, "error_ms": cam_err_ms, "ok": cam_ok},
        }));
    }
    let enough = points.len() >= 3;
    println!(
        "{}",
        json!({"ok": ok && enough, "points": points, "segments": tl.segments.len()})
    );
    Ok(ok && enough)
}

fn main() {
    match run() {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(e) => {
            eprintln!("rs-sync-check: {e}");
            std::process::exit(2);
        }
    }
}
