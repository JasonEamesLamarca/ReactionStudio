//! The app log file (owner, 2026-12-17: there was no log to read when winarm-laptop failed).
use rs_app::applog::{Log, utc_stamp};

#[test]
fn utc_stamp_formats_dates() {
    assert_eq!(utc_stamp(0), "1970-01-01T00:00:00Z");
    assert_eq!(utc_stamp(951_782_400), "2000-02-29T00:00:00Z");
    assert_eq!(utc_stamp(1_797_552_000 + 3_723), "2026-12-18T01:02:03Z");
}

#[test]
fn log_appends_with_timestamp() {
    let tmp = tempfile::tempdir().unwrap();
    let log = Log::open(&tmp.path().join("logs")).unwrap();
    log.write("error", "first");
    log.write("info", "second");
    let text = std::fs::read_to_string(tmp.path().join("logs/reactionstudio.log")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    let (stamp, rest) = lines[0].split_once(' ').unwrap();
    assert_eq!(stamp.len(), 20, "{stamp}");
    assert!(stamp.starts_with("20") && stamp.ends_with('Z'), "{stamp}");
    assert_eq!(rest, "error first");
    assert!(lines[1].ends_with(" info second"), "{text}");
}

#[test]
fn log_rotates_at_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("logs");
    let log = Log::with_limit(&dir, 200).unwrap();
    for i in 0..20 {
        log.write("info", &format!("line {i:02}"));
    }
    let cur = std::fs::read_to_string(dir.join("reactionstudio.log")).unwrap();
    let old = std::fs::read_to_string(dir.join("reactionstudio.log.1")).unwrap();
    assert!(cur.len() <= 200, "{}", cur.len());
    assert!(old.len() <= 200, "{}", old.len());
    assert!(cur.ends_with("info line 19\n"), "{cur}");
    assert!(!cur.is_empty() && !old.is_empty());
}

#[test]
fn the_default_limit_is_5_mib() {
    assert_eq!(rs_app::applog::LIMIT, 5 * 1024 * 1024);
}
