//! Subtitles painted into the picture (`rs_export::burn`).
use rs_core::CancelToken;
use rs_core::time::Ns;
use rs_export::burn::{BurnAlign, BurnStyle, blend, load_font, render, text_at};
use rs_export::subs::SubCue;
use rs_export::{ExportSettings, export_reaction};
use rs_media::cursor::VideoCursor;
use rs_media::{MediaSource, StreamKind, probe};
use rs_session::journal::read_journal;
use rs_session::record::{Script, record};
use rs_session::sim::{SimCamera, SimMic};
use rs_session::timeline::reconstruct;
use rs_testkit::fixtures::{FixtureSpec, source_video};
use std::path::Path;

fn font() -> fontdue::Font {
    load_font("DejaVu Sans").expect("a system font")
}

fn covered(m: &[u8]) -> usize {
    m.iter().filter(|v| **v > 127).count()
}

#[test]
fn a_missing_font_family_falls_back_to_one_the_system_has() {
    load_font("No Such Font Family 12345").expect("a fallback font");
}

#[test]
fn a_cue_is_drawn_centred_at_the_bottom_with_an_outline() {
    let o = render(&font(), &BurnStyle::default(), "Hola, món!", (1280, 720)).unwrap();
    assert!(o.x + o.w <= 1280 && o.y + o.h <= 720);
    // centred (within a pixel), in the bottom fifth, above the margin (10/288 of the height)
    assert!(((o.x * 2 + o.w) as i64 - 1280).abs() <= 2, "x {} w {}", o.x, o.w);
    assert!(o.y > 720 * 4 / 5, "y {}", o.y);
    assert_eq!(o.y + o.h, 720 - 25);
    // the text has ink, and the outline covers the text and more
    assert!(covered(&o.text) > 200, "ink {}", covered(&o.text));
    assert!(o.text.iter().zip(&o.back).all(|(t, b)| b >= t));
    assert!(covered(&o.back) > covered(&o.text) * 3 / 2);
    // line height 16/288 of 720 = 40 px: the block is one line tall, not the whole frame
    assert!(o.h >= 40 && o.h < 80, "h {}", o.h);
}

#[test]
fn position_and_box_follow_the_style() {
    let f = font();
    let top = BurnStyle {
        align: BurnAlign::Top,
        ..BurnStyle::default()
    };
    assert_eq!(render(&f, &top, "A", (1280, 720)).unwrap().y, 25);
    let mid = BurnStyle {
        align: BurnAlign::Middle,
        ..BurnStyle::default()
    };
    let m = render(&f, &mid, "A", (1280, 720)).unwrap();
    assert!((m.y * 2 + m.h).abs_diff(720) <= 1);
    let boxed = BurnStyle {
        background: Some([0, 0, 255]),
        ..BurnStyle::default()
    };
    let b = render(&f, &boxed, "A", (1280, 720)).unwrap();
    assert!(b.back.iter().all(|v| *v == 255));
    // twice the size, twice the height (to a pixel or two)
    let big = BurnStyle {
        size: 32,
        outline: 0,
        ..BurnStyle::default()
    };
    let small = BurnStyle {
        outline: 0,
        ..BurnStyle::default()
    };
    let (hb, hs) = (
        render(&f, &big, "A", (1280, 720)).unwrap().h,
        render(&f, &small, "A", (1280, 720)).unwrap().h,
    );
    assert!((hb as i64 - 2 * hs as i64).abs() <= 4, "{hb} vs {hs}");
    assert!(covered(&render(&f, &small, "A", (1280, 720)).unwrap().back) == 0);
}

#[test]
fn long_text_wraps_inside_the_frame_and_line_breaks_are_kept() {
    let f = font();
    let one = render(&f, &BurnStyle::default(), "un", (640, 360)).unwrap();
    let long = "aquesta és una línia de subtítols molt llarga que no hi cap de cap manera en una sola línia de la imatge";
    let o = render(&f, &BurnStyle::default(), long, (640, 360)).unwrap();
    assert!(o.w <= 640 && o.x + o.w <= 640);
    assert!(o.h > one.h * 3 / 2, "wrapped: {} vs {}", o.h, one.h);
    let two = render(&f, &BurnStyle::default(), "un\ndos", (640, 360)).unwrap();
    assert!(two.h > one.h * 3 / 2);
    assert!(render(&f, &BurnStyle::default(), "  \n ", (640, 360)).is_none());
}

#[test]
fn text_is_blended_white_on_a_black_outline_and_nothing_else_changes() {
    // 720 lines: the text is 40 px tall, so strokes reach full coverage
    let (w, h) = (1280usize, 720usize);
    let o = render(&font(), &BurnStyle::default(), "Hola", (w as u32, h as u32)).unwrap();
    let (mut y, mut u, mut v) = (vec![128u8; w * h], vec![100u8; w * h / 4], vec![200u8; w * h / 4]);
    blend(
        &o,
        &BurnStyle::default(),
        &mut y,
        w,
        &mut u,
        &mut v,
        w / 2,
        (w, h),
    );
    let inside = |x: usize, yy: usize| x >= o.x && x < o.x + o.w && yy >= o.y && yy < o.y + o.h;
    let (mut white, mut black) = (0, 0);
    for yy in 0..h {
        for x in 0..w {
            let p = y[yy * w + x];
            if inside(x, yy) {
                white += (p > 220) as usize;
                black += (p < 40) as usize;
            } else {
                assert_eq!(p, 128, "luma changed outside the overlay at {x},{yy}");
            }
        }
    }
    assert!(white > 20 && black > 20, "white {white} black {black}");
    // chroma under the text goes to neutral (white and black are both 128)
    assert!(u.iter().any(|c| (*c as i32 - 128).abs() < 8));
    assert_eq!(u[0], 100);
    assert_eq!(v[0], 200);
    // half opacity changes the picture half as much
    let half = BurnStyle {
        opacity: 0.5,
        ..BurnStyle::default()
    };
    let mut y2 = vec![128u8; w * h];
    blend(
        &o,
        &half,
        &mut y2,
        w,
        &mut u.clone(),
        &mut v.clone(),
        w / 2,
        (w, h),
    );
    assert!(y2.iter().all(|p| (60..=196).contains(p)));
}

#[test]
fn the_cue_on_screen_is_found_by_time() {
    let cues = vec![
        SubCue {
            start_ms: 1000,
            end_ms: 2000,
            text: "a".into(),
        },
        SubCue {
            start_ms: 1500,
            end_ms: 2500,
            text: "b".into(),
        },
    ];
    assert_eq!(text_at(&cues, 999), None);
    assert_eq!(text_at(&cues, 1000).as_deref(), Some("a"));
    assert_eq!(text_at(&cues, 1700).as_deref(), Some("a\nb"));
    assert_eq!(text_at(&cues, 2000).as_deref(), Some("b"));
    assert_eq!(text_at(&cues, 2500), None);
}

/// Mean luma of the bottom band of the frame shown at `t` seconds.
fn bottom_luma(p: &Path, t: f64) -> f64 {
    let mut c = VideoCursor::open(&MediaSource::File(p.to_path_buf())).unwrap();
    let f = c.frame_at(t).unwrap().unwrap();
    let (w, h, stride) = (f.width() as usize, f.height() as usize, f.stride(0));
    let d = f.data(0);
    let (mut sum, mut n) = (0u64, 0u64);
    for y in h * 4 / 5..h {
        for x in w / 4..w * 3 / 4 {
            sum += d[y * stride + x] as u64;
            n += 1;
        }
    }
    sum as f64 / n as f64
}

/// An export with the option on has the text in its picture during the cue and only then, and
/// no subtitle track; with the option off it has the track and an untouched picture.
#[test]
fn export_paints_the_subtitles_instead_of_adding_a_track() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let src = dir.join("source.mp4");
    source_video(
        &src,
        &FixtureSpec {
            duration_s: 10.0,
            fps: (30, 1),
            width: 640,
            height: 360,
            audio: None,
        },
    )
    .unwrap();
    let script =
        Script::from_json(r#"{"end":4000000000,"events":[{"t":0,"ev":{"Play":{"src":0}}}]}"#).unwrap();
    let cam = SimCamera::new(640, 360, (30, 1), Ns::ZERO, script.end);
    let mic = SimMic::new(48_000, 1, 1000.0, Ns::ZERO, script.end);
    let sd = record(
        &script,
        &MediaSource::File(src.clone()),
        &dir.join("session"),
        Box::new(cam),
        Box::new(mic),
    )
    .unwrap();
    let tl = reconstruct(
        &read_journal(&sd.journal()).unwrap(),
        sd.meta().unwrap().source_duration,
    )
    .unwrap();
    let srt = dir.join("subs.srt");
    std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,500\nMMMMMMMM MMMMMMMM\n").unwrap();
    // a big white box: unmistakable in the bottom band whatever the camera picture is
    let mut s = ExportSettings {
        preset: "veryfast".into(),
        ..ExportSettings::default()
    };
    s.subtitles.burn = Some(BurnStyle {
        size: 40,
        rgb: [255, 255, 255],
        background: Some([255, 255, 255]),
        ..BurnStyle::default()
    });
    let has_track = |p: &Path| {
        probe(&MediaSource::File(p.to_path_buf()))
            .unwrap()
            .streams
            .iter()
            .any(|st| st.kind == StreamKind::Subtitle)
    };

    let plain = dir.join("track.mp4");
    export_reaction(&sd, &tl, Some(&srt), &s, &plain, &CancelToken::new()).unwrap();
    assert!(has_track(&plain));

    s.burn_subtitles = true;
    let burned = dir.join("burned.mp4");
    export_reaction(&sd, &tl, Some(&srt), &s, &burned, &CancelToken::new()).unwrap();
    assert!(!has_track(&burned), "painted subtitles must not also be a track");

    // during the cue the bottom band is much brighter than in the export without painting
    let (during_b, during_p) = (bottom_luma(&burned, 1.8), bottom_luma(&plain, 1.8));
    assert!(during_b > during_p + 40.0, "burned {during_b} plain {during_p}");
    // before and after the cue the two pictures are the same
    for t in [0.5, 3.2] {
        let (b, p) = (bottom_luma(&burned, t), bottom_luma(&plain, t));
        assert!((b - p).abs() < 3.0, "t {t}: burned {b} plain {p}");
    }
}

/// The setting is saved with the project and old projects read as "off".
#[test]
fn the_setting_is_stored_and_defaults_to_off() {
    let s = ExportSettings::default();
    assert!(!s.burn_subtitles);
    let mut j = serde_json::to_value(&s).unwrap();
    assert_eq!(j["burn_subtitles"], false);
    j.as_object_mut().unwrap().remove("burn_subtitles");
    let old: ExportSettings = serde_json::from_value(j).unwrap();
    assert!(!old.burn_subtitles);
}
