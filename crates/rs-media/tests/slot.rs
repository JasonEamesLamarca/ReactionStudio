use rs_core::time::Ns;
use rs_media::slot::{BgraFrame, FrameSlot};
use std::sync::Arc;

fn frame(pts: i64) -> BgraFrame {
    BgraFrame::new(4, 2, Ns(pts))
}

#[test]
fn latest_frame_wins() {
    let s = FrameSlot::new();
    s.put(frame(1));
    s.put(frame(2));
    assert_eq!(s.take_latest().map(|f| f.pts), Some(Ns(2)));
    assert!(s.take_latest().is_none());
    assert_eq!(s.dropped(), 1);
}

/// The stage repaints only while a frame is waiting (an idle window must not keep repainting).
#[test]
fn pending_until_taken() {
    let s = FrameSlot::new();
    assert!(!s.has_pending());
    s.put(frame(1));
    assert!(s.has_pending());
    s.take_latest();
    assert!(!s.has_pending());
}

#[test]
fn frame_layout_is_cairo_compatible() {
    let f = frame(0);
    assert_eq!(f.stride, 16);
    assert_eq!(f.data.len(), 16 * 2);
}

#[test]
fn concurrent_put_take() {
    let s = Arc::new(FrameSlot::new());
    let w = {
        let s = s.clone();
        std::thread::spawn(move || {
            for i in 0..10_000 {
                s.put(frame(i));
            }
        })
    };
    let mut last = -1;
    while !w.is_finished() {
        if let Some(f) = s.take_latest() {
            assert!(f.pts.0 > last, "frames went backwards");
            last = f.pts.0;
        }
    }
    w.join().unwrap();
}
