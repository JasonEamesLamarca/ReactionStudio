use rs_core::time::Ns;
use rs_e2e::{at, check_points, nearest};
use rs_session::timeline::{CompositeTimeline, SegKind, Segment};

fn s(x: f64) -> Ns {
    Ns::from_secs_f64(x)
}

fn tl() -> CompositeTimeline {
    CompositeTimeline {
        duration: s(6.0),
        segments: vec![
            Segment {
                out_start: s(0.0),
                out_end: s(3.0),
                session_start: s(10.0),
                kind: SegKind::Play {
                    src_start: s(0.0),
                    rate: 1.0,
                },
            },
            Segment {
                out_start: s(3.0),
                out_end: s(5.0),
                session_start: s(13.0),
                kind: SegKind::Freeze { src_pos: s(3.0) },
            },
            Segment {
                out_start: s(5.0),
                out_end: s(6.0),
                session_start: s(15.0),
                kind: SegKind::Play {
                    src_start: s(1.0),
                    rate: 2.0,
                },
            },
        ],
    }
}

#[test]
fn maps_output_time_to_session_and_source() {
    let t = tl();
    assert_eq!(at(&t, s(1.0)).unwrap().src, s(1.0));
    assert_eq!(at(&t, s(1.0)).unwrap().session, s(11.0));
    assert_eq!(at(&t, s(4.0)).unwrap().src, s(3.0));
    assert_eq!(at(&t, s(5.5)).unwrap().src, s(2.0));
    assert_eq!(at(&t, s(5.5)).unwrap().session, s(15.5));
    assert!(at(&t, s(6.0)).is_none());
}

#[test]
fn check_points_are_mid_segments_including_freezes() {
    assert_eq!(check_points(&tl(), 3), vec![s(1.5), s(4.0), s(5.5)]);
}

#[test]
fn nearest_frame_within_half_a_frame() {
    let f = [(1.0, 30), (1.0333, 31)];
    assert_eq!(nearest(&f, 1.03, 30.0).unwrap(), (1.0333, 31));
    assert!(nearest(&f, 1.2, 30.0).is_err());
}
