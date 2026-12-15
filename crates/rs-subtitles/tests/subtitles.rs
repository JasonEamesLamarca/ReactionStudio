use rs_core::time::Ns;
use rs_session::journal::{Entry, Event};
use rs_session::timeline::reconstruct;
use rs_subtitles::{Cue, CueRules, cues_from_transcript, map_to_output, to_srt, to_vtt};
use rs_transcribe::run::{TSegment, Transcript};

fn golden(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/golden")
            .join(name),
    )
    .unwrap()
}

fn sample() -> Vec<Cue> {
    vec![
        Cue {
            start: Ns::from_millis(1000),
            end: Ns::from_millis(3500),
            text: "Hello there.".into(),
        },
        Cue {
            start: Ns::from_millis(3_723_004),
            end: Ns::from_millis(3_725_000),
            text: "Two lines of text\nfor the second cue".into(),
        },
    ]
}

fn transcript(start_s: f64, end_s: f64, text: &str) -> Transcript {
    Transcript {
        language: "en".into(),
        segments: vec![TSegment {
            start: Ns::from_secs_f64(start_s),
            end: Ns::from_secs_f64(end_s),
            text: text.into(),
            confidence: 0.9,
            words: vec![],
        }],
    }
}

#[test]
fn srt_golden() {
    assert_eq!(to_srt(&sample()), golden("basic.srt"));
}

#[test]
fn vtt_golden() {
    assert_eq!(to_vtt(&sample()), golden("basic.vtt"));
}

#[test]
fn line_wrapping() {
    let text = "The quick brown fox jumps over the lazy dog while the reaction keeps on rolling!";
    assert_eq!(text.len(), 80);
    let cues = cues_from_transcript(&transcript(1.0, 5.0, text), &CueRules::default());
    assert_eq!(cues.len(), 1, "{cues:?}");
    let lines: Vec<&str> = cues[0].text.lines().collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines.iter().all(|l| l.chars().count() <= 42), "{lines:?}");
    assert_eq!(lines.join(" "), text);
    assert_eq!(
        (cues[0].start, cues[0].end),
        (Ns::from_millis(1000), Ns::from_millis(5000))
    );
}

#[test]
fn long_segment_split() {
    let cues = cues_from_transcript(
        &transcript(10.0, 22.0, "a short sentence said very slowly indeed"),
        &CueRules::default(),
    );
    assert_eq!(cues.len(), 2, "{cues:?}");
    for c in &cues {
        assert!(c.end - c.start <= Ns::from_millis(7000), "{c:?}");
        assert!(c.end > c.start);
    }
    assert_eq!(cues[0].start, Ns::from_millis(10_000));
    assert_eq!(cues[1].end, Ns::from_millis(22_000));
    assert!(cues[0].end <= cues[1].start);
    let joined = format!("{} {}", cues[0].text, cues[1].text);
    assert_eq!(joined, "a short sentence said very slowly indeed");
}

#[test]
fn mapping_across_session_pause() {
    let e = |t: i64, ev| Entry {
        t: Ns::from_millis(t),
        ev,
    };
    let journal = [
        e(0, Event::SessionStart),
        e(0, Event::Play { src: Ns::ZERO }),
        e(3000, Event::SessionPause),
        e(5000, Event::SessionResume),
        e(10_000, Event::Stop),
    ];
    let tl = reconstruct(&journal, Ns::from_millis(60_000)).unwrap();
    let cue = |a: i64, b: i64| Cue {
        start: Ns::from_millis(a),
        end: Ns::from_millis(b),
        text: "x".into(),
    };
    let out = map_to_output(
        &[cue(6000, 7000), cue(2000, 4000), cue(3500, 4500), cue(4000, 6000)],
        &tl,
    );
    // session 6 s → output 4 s
    assert_eq!(
        (out[0].start, out[0].end),
        (Ns::from_millis(4000), Ns::from_millis(5000))
    );
    // crossing into the pause: clipped at the pause
    assert_eq!(
        (out[1].start, out[1].end),
        (Ns::from_millis(2000), Ns::from_millis(3000))
    );
    // crossing out of the pause: starts at the resume point
    assert_eq!(
        (out[2].start, out[2].end),
        (Ns::from_millis(3000), Ns::from_millis(4000))
    );
    // entirely inside the pause: dropped
    assert_eq!(out.len(), 3, "{out:?}");
}
