//! The cue editor (`CueDoc`), styles and ASS output.
use rs_core::time::Ns;
use rs_subtitles::style::{Align, SubtitleStyle, ass_header};
use rs_subtitles::{Cue, CueDoc, CueRules, cues_from_transcript, to_ass};
use rs_transcribe::run::{TSegment, Transcript};

fn ms(v: i64) -> Ns {
    Ns::from_millis(v)
}

fn cue(a: i64, b: i64, t: &str) -> Cue {
    Cue {
        start: ms(a),
        end: ms(b),
        text: t.into(),
    }
}

fn doc(cues: Vec<Cue>) -> CueDoc {
    CueDoc::new(Some("en".into()), cues)
}

#[test]
fn set_times_rejects_overlap_and_inverted() {
    let mut d = doc(vec![
        cue(0, 1000, "a"),
        cue(2000, 3000, "b"),
        cue(4000, 5000, "c"),
    ]);
    let before = d.clone();
    assert!(d.set_times(1, ms(3500), ms(3000)).is_err(), "inverted");
    assert!(
        d.set_times(1, ms(500), ms(2500)).is_err(),
        "starts before the previous end"
    );
    assert!(
        d.set_times(1, ms(2000), ms(4500)).is_err(),
        "ends after the next start"
    );
    assert!(d.set_times(9, ms(0), ms(1)).is_err(), "no such cue");
    assert_eq!(d, before, "unchanged after errors");
    assert!(!d.edited);
    d.set_times(1, ms(1000), ms(4000)).unwrap();
    assert_eq!((d.cues[1].start, d.cues[1].end), (ms(1000), ms(4000)));
    assert!(d.edited);
    assert!(d.validate().is_ok());
}

#[test]
fn set_text_rejects_empty() {
    let mut d = doc(vec![cue(0, 1000, "a")]);
    assert!(d.set_text(0, "  \n ").is_err());
    assert!(!d.edited);
    d.set_text(0, "new words").unwrap();
    assert_eq!(d.cues[0].text, "new words");
    assert!(d.edited);
}

#[test]
fn split_at_word_boundary() {
    let mut d = doc(vec![cue(0, 3000, "hello big world")]);
    assert!(d.split(0, ms(0)).is_err(), "at the start");
    assert!(d.split(0, ms(3000)).is_err(), "at the end");
    d.split(0, ms(1000)).unwrap();
    assert_eq!(d.cues, vec![cue(0, 1000, "hello"), cue(1000, 3000, "big world")]);
    assert!(d.edited);
    assert!(d.validate().is_ok());
}

#[test]
fn merge_joins_and_rewraps() {
    let a = "the first cue has quite a lot of words";
    let b = "and the second one has more";
    let mut d = doc(vec![cue(0, 1000, a), cue(1200, 2500, b), cue(3000, 4000, "last")]);
    assert!(d.merge(2).is_err(), "no next cue");
    d.merge(0).unwrap();
    assert_eq!(d.cues.len(), 2);
    assert_eq!((d.cues[0].start, d.cues[0].end), (ms(0), ms(2500)));
    let lines: Vec<&str> = d.cues[0].text.lines().collect();
    assert!(lines.len() >= 2, "re-wrapped: {:?}", d.cues[0].text);
    assert!(
        lines
            .iter()
            .all(|l| l.chars().count() <= CueRules::default().max_chars_per_line)
    );
    assert_eq!(lines.join(" "), format!("{a} {b}"));
}

#[test]
fn delete_then_validate_ok() {
    let mut d = doc(vec![cue(0, 1000, "a"), cue(2000, 3000, "b")]);
    d.delete(0).unwrap();
    assert_eq!(d.cues, vec![cue(2000, 3000, "b")]);
    assert!(d.delete(5).is_err());
    assert!(d.validate().is_ok());
    // validate catches overlaps in a doc built by hand
    let bad = doc(vec![cue(0, 2000, "a"), cue(1000, 3000, "b")]);
    assert!(bad.validate().unwrap_err().to_string().contains("overlaps"));
}

#[test]
fn replace_all_counts_case_insensitive() {
    let mut d = doc(vec![cue(0, 1000, "Hello hello"), cue(2000, 3000, "HELLO world")]);
    assert_eq!(d.find("hello", true), vec![0]);
    assert_eq!(d.find("hello", false), vec![0, 1]);
    assert_eq!(d.replace_all("hello", "bye", false), 3);
    assert_eq!(d.cues[0].text, "bye bye");
    assert_eq!(d.cues[1].text, "bye world");
    assert!(d.edited);
    // a replacement that would empty a cue leaves that cue alone
    let mut d = doc(vec![cue(0, 1000, "gone"), cue(2000, 3000, "gone too")]);
    assert_eq!(d.replace_all("gone", "", true), 1);
    assert_eq!(d.cues[0].text, "gone");
    assert_eq!(d.cues[1].text, "too");
}

fn transcript(segs: &[(i64, i64, &str)]) -> Transcript {
    Transcript {
        language: "en".into(),
        segments: segs
            .iter()
            .map(|&(a, b, t)| TSegment {
                start: ms(a),
                end: ms(b),
                text: t.into(),
                confidence: 0.9,
                words: vec![],
            })
            .collect(),
    }
}

#[test]
fn regenerate_range_only_touches_overlapping() {
    let rules = CueRules::default();
    let t1 = transcript(&[
        (0, 2000, "first part"),
        (3000, 5000, "second part"),
        (6000, 8000, "third part"),
    ]);
    let mut d = CueDoc::from_transcript(&t1, &rules);
    assert_eq!(d.cues.len(), 3);
    assert_eq!(d.language.as_deref(), Some("en"));
    d.set_text(0, "EDITED one").unwrap();
    d.set_text(2, "EDITED three").unwrap();
    let t2 = transcript(&[
        (0, 2000, "first part"),
        (3000, 5000, "new middle"),
        (6000, 8000, "third part"),
    ]);
    d.regenerate(&t2, &rules, ms(2500), ms(5500)).unwrap();
    let texts: Vec<&str> = d.cues.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts, ["EDITED one", "new middle", "EDITED three"]);
    assert!(d.cues[1].start >= ms(2500) && d.cues[1].end <= ms(5500));
    assert!(d.validate().is_ok());
}

#[test]
fn load_or_generate_keeps_saved_doc() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("s.cues.json");
    let rules = CueRules::default();
    let t = transcript(&[(0, 2000, "first part")]);
    let mut d = rs_subtitles::load_or_generate(&path, &t, &rules).unwrap();
    assert_eq!(d, CueDoc::from_transcript(&t, &rules));
    d.set_text(0, "mine").unwrap();
    d.save(&path).unwrap();
    let t2 = transcript(&[(0, 2000, "something else")]);
    assert_eq!(rs_subtitles::load_or_generate(&path, &t2, &rules).unwrap(), d);
    assert_eq!(cues_from_transcript(&t2, &rules)[0].text, "something else");
}

/// The Plan 3 constant from rs-export/src/subs.rs.
const PLAN3_ASS_HEADER: &str = "[Script Info]\nScriptType: v4.00+\nPlayResX: 384\nPlayResY: 288\n\n\
[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
Style: Default,Arial,16,&Hffffff,&Hffffff,&H0,&H0,0,0,0,0,100,100,0,0,1,1,0,2,10,10,10,1\n\n\
[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n";

#[test]
fn default_style_header_equals_plan3_header() {
    assert_eq!(ass_header(&SubtitleStyle::default()), PLAN3_ASS_HEADER);
}

#[test]
fn style_header_carries_the_style() {
    let s = SubtitleStyle {
        font: "DejaVu Sans".into(),
        size: 24,
        rgb: [255, 255, 0],
        background: Some([0, 0, 0]),
        opacity: 0.5,
        align: Align::Top,
        outline: 2,
        margin_v: 30,
    };
    let h = ass_header(&s);
    // &HAABBGGRR: yellow at 50 % (alpha 0x80), an opaque box (BorderStyle 3), numpad 8
    assert!(
        h.contains("Style: Default,DejaVu Sans,24,&H8000ffff,&H8000ffff,&H0,&H80000000,0,0,0,0,100,100,0,0,3,2,0,8,10,10,30,1\n"),
        "{h}"
    );
}

#[test]
fn to_ass_golden() {
    let cues = vec![
        cue(1000, 3500, "Hello there."),
        cue(3_723_004, 3_725_000, "Two lines of text\nfor the second cue"),
        cue(4_000_000, 4_001_000, "Braces {like this} stay text"),
    ];
    let want = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/basic.ass"),
    )
    .unwrap();
    assert_eq!(to_ass(&cues, &SubtitleStyle::default()), want);
}
