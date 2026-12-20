use rs_core::time::Ns;
use rs_session::journal::{Entry, Event, JournalWriter, read_journal};
use rs_session::timeline::{CompositeTimeline, SegKind, Segment, reconstruct, session_to_output};

fn ms(v: i64) -> Ns {
    Ns::from_millis(v)
}
fn e(t: i64, ev: Event) -> Entry {
    Entry { t: ms(t), ev }
}
const DUR: i64 = 600_000; // 10-minute source

fn kinds(entries: &[Entry]) -> Vec<(i64, i64, SegKind)> {
    let tl = reconstruct(entries, ms(DUR)).unwrap();
    tl.segments
        .iter()
        .map(|s| (s.out_start.as_millis(), s.out_end.as_millis(), s.kind))
        .collect()
}

#[test]
fn continuous() {
    let j = [
        e(0, Event::SessionStart),
        e(0, Event::Play { src: ms(0) }),
        e(10_000, Event::Stop),
    ];
    assert_eq!(
        kinds(&j),
        vec![(
            0,
            10_000,
            SegKind::Play {
                src_start: ms(0),
                rate: 1.0
            }
        )]
    );
    assert_eq!(reconstruct(&j, ms(DUR)).unwrap().duration, ms(10_000));
}

#[test]
fn pause_for_commentary() {
    let j = [
        e(0, Event::SessionStart),
        e(0, Event::Play { src: ms(0) }),
        e(4_000, Event::Pause { src: ms(4_000) }),
        e(7_000, Event::Play { src: ms(4_000) }),
        e(10_000, Event::Stop),
    ];
    assert_eq!(
        kinds(&j),
        vec![
            (
                0,
                4_000,
                SegKind::Play {
                    src_start: ms(0),
                    rate: 1.0
                }
            ),
            (4_000, 7_000, SegKind::Freeze { src_pos: ms(4_000) }),
            (
                7_000,
                10_000,
                SegKind::Play {
                    src_start: ms(4_000),
                    rate: 1.0
                }
            ),
        ]
    );
    assert_eq!(reconstruct(&j, ms(DUR)).unwrap().duration, ms(10_000));
}

#[test]
fn seek_back_repeats_scene() {
    let j = [
        e(0, Event::SessionStart),
        e(0, Event::Play { src: ms(0) }),
        e(
            6_000,
            Event::Seek {
                from: ms(6_000),
                to: ms(2_000),
            },
        ),
        e(9_000, Event::Stop),
    ];
    assert_eq!(
        kinds(&j),
        vec![
            (
                0,
                6_000,
                SegKind::Play {
                    src_start: ms(0),
                    rate: 1.0
                }
            ),
            (
                6_000,
                9_000,
                SegKind::Play {
                    src_start: ms(2_000),
                    rate: 1.0
                }
            ),
        ]
    );
}

#[test]
fn rate_change() {
    let j = [
        e(0, Event::SessionStart),
        e(0, Event::Play { src: ms(0) }),
        e(3_000, Event::Rate { rate: 2.0 }),
        e(8_000, Event::Stop),
    ];
    let tl = reconstruct(&j, ms(DUR)).unwrap();
    assert_eq!(
        tl.segments[1].kind,
        SegKind::Play {
            src_start: ms(3_000),
            rate: 2.0
        }
    );
    assert_eq!(tl.source_position(ms(5_000)), Some(ms(7_000)));
}

#[test]
fn session_pause_removed() {
    let j = [
        e(0, Event::SessionStart),
        e(0, Event::Play { src: ms(0) }),
        e(3_000, Event::SessionPause),
        e(5_000, Event::SessionResume),
        e(8_000, Event::Stop),
    ];
    let tl = reconstruct(&j, ms(DUR)).unwrap();
    assert_eq!(tl.duration, ms(6_000));
    assert_eq!(session_to_output(&tl, ms(4_000)), None);
    assert_eq!(session_to_output(&tl, ms(6_000)), Some(ms(4_000)));
    // playback resumes where it was when the session paused
    assert_eq!(
        tl.segments.last().unwrap().kind,
        SegKind::Play {
            src_start: ms(3_000),
            rate: 1.0
        }
    );
}

#[test]
fn seek_past_end_clamped() {
    let j = [
        e(0, Event::SessionStart),
        e(0, Event::Play { src: ms(0) }),
        e(
            1_000,
            Event::Seek {
                from: ms(1_000),
                to: ms(DUR + 50_000),
            },
        ),
        e(2_000, Event::Stop),
    ];
    let tl = reconstruct(&j, ms(DUR)).unwrap();
    assert_eq!(
        tl.segments.last().unwrap().kind,
        SegKind::Freeze {
            src_pos: ms(DUR) - Ns(1)
        }
    );
}

#[test]
fn playback_reaching_end_freezes_last_frame() {
    let j = [
        e(0, Event::SessionStart),
        e(0, Event::Play { src: ms(DUR - 1_000) }),
        e(3_000, Event::Stop),
    ];
    assert_eq!(
        kinds(&j),
        vec![
            (
                0,
                1_000,
                SegKind::Play {
                    src_start: ms(DUR - 1_000),
                    rate: 1.0
                }
            ),
            (
                1_000,
                3_000,
                SegKind::Freeze {
                    src_pos: ms(DUR) - Ns(1)
                }
            ),
        ]
    );
}

#[test]
fn play_never_pressed() {
    let j = [e(0, Event::SessionStart), e(5_000, Event::Stop)];
    assert_eq!(kinds(&j), vec![(0, 5_000, SegKind::Freeze { src_pos: ms(0) })]);
}

#[test]
fn invalid_journals_rejected() {
    let not_first = [e(0, Event::Play { src: ms(0) }), e(1, Event::Stop)];
    assert!(reconstruct(&not_first, ms(DUR)).is_err());
    let bad_rate = [
        e(0, Event::SessionStart),
        e(1, Event::Rate { rate: 0.0 }),
        e(2, Event::Stop),
    ];
    assert!(reconstruct(&bad_rate, ms(DUR)).is_err());
    let backwards = [
        e(0, Event::SessionStart),
        e(5, Event::Play { src: ms(0) }),
        e(3, Event::Stop),
    ];
    assert!(reconstruct(&backwards, ms(DUR)).is_err());
}

#[test]
fn journal_roundtrip_and_truncated_line_ignored() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("journal.jsonl");
    let mut w = JournalWriter::create(&p).unwrap();
    w.append(&e(0, Event::SessionStart)).unwrap();
    w.append(&e(10, Event::Play { src: ms(0) })).unwrap();
    drop(w);
    let text = std::fs::read_to_string(&p).unwrap();
    assert_eq!(
        text.lines().nth(1).unwrap(),
        r#"{"t":10000000,"ev":{"Play":{"src":0}}}"#
    );
    // simulate a crash mid-write
    std::fs::write(&p, format!("{text}{{\"t\":20000000,\"ev\":{{\"Pa")).unwrap();
    assert_eq!(read_journal(&p).unwrap().len(), 2);
}

#[test]
fn nonmonotonic_journal_rejected() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("journal.jsonl");
    std::fs::write(
        &p,
        "{\"t\":5,\"ev\":\"SessionStart\"}\n{\"t\":4,\"ev\":\"Stop\"}\n",
    )
    .unwrap();
    assert!(read_journal(&p).is_err());
}

/// Play 0–10 s, freeze 10–15 s, play at 1.5× 15–25 s (session time = output time + 3 s).
fn three_segments() -> CompositeTimeline {
    let seg = |a: i64, b: i64, kind| Segment {
        out_start: ms(a),
        out_end: ms(b),
        session_start: ms(a + 3000),
        kind,
    };
    CompositeTimeline {
        segments: vec![
            seg(
                0,
                10_000,
                SegKind::Play {
                    src_start: ms(0),
                    rate: 1.0,
                },
            ),
            seg(10_000, 15_000, SegKind::Freeze { src_pos: ms(10_000) }),
            seg(
                15_000,
                25_000,
                SegKind::Play {
                    src_start: ms(10_000),
                    rate: 1.5,
                },
            ),
        ],
        duration: ms(25_000),
    }
}

#[test]
fn slice_keeps_segments() {
    let tl = three_segments();
    let s = tl.slice(ms(5_000), ms(20_000));
    assert_eq!(s.duration, ms(15_000));
    let got: Vec<_> = s
        .segments
        .iter()
        .map(|g| (g.out_start, g.out_end, g.session_start, g.kind))
        .collect();
    assert_eq!(
        got,
        vec![
            (
                ms(0),
                ms(5_000),
                ms(8_000),
                SegKind::Play {
                    src_start: ms(5_000),
                    rate: 1.0
                }
            ),
            (
                ms(5_000),
                ms(10_000),
                ms(13_000),
                SegKind::Freeze { src_pos: ms(10_000) }
            ),
            (
                ms(10_000),
                ms(15_000),
                ms(18_000),
                SegKind::Play {
                    src_start: ms(10_000),
                    rate: 1.5
                }
            ),
        ]
    );
    // a cut inside a 1.5x segment advances the source by 1.5x the cut; the end is clamped
    let s = tl.slice(ms(18_000), ms(40_000));
    assert_eq!(s.duration, ms(7_000));
    assert_eq!(s.segments.len(), 1);
    assert_eq!(
        s.segments[0].kind,
        SegKind::Play {
            src_start: ms(14_500),
            rate: 1.5
        }
    );
    assert_eq!(s.segments[0].session_start, ms(21_000));
    assert!(tl.slice(ms(30_000), ms(40_000)).segments.is_empty());
}
