use rs_core::time::Ns;
use rs_core::{CancelToken, Error};
use rs_export::layout::{Corner, Layout, PipPos, pip_rect};
use rs_export::{ExportSettings, export_combined};
use rs_media::{MediaSource, StreamKind, probe};
use rs_project::atomic::{atomic_write, atomic_write_with};
use rs_project::format::{Project, SourceRef};
use rs_project::store::{Index, IssueKind, load, save, validate};
use rs_session::journal::read_journal;
use rs_session::record::{Script, record, sha256_file};
use rs_session::sim::{SimCamera, SimMic};
use rs_session::timeline::reconstruct;
use rs_testkit::analyze::{Rect, frame_indices};
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, source_video};
use std::path::{Path, PathBuf};

fn source(dir: &Path) -> PathBuf {
    let p = dir.join("my source.mp4");
    source_video(
        &p,
        &FixtureSpec {
            duration_s: 8.0,
            fps: (30, 1),
            width: 640,
            height: 360,
            audio: Some(AudioFixture {
                sample_rate: 48_000,
                channels: 2,
                tone_hz: 440.0,
                beep_every_s: 1.0,
                beep_len_ms: 1000,
            }),
        },
    )
    .unwrap();
    p
}

/// A project dir with one recorded (simulated) 4 s session.
fn project_with_session(root: &Path) -> (PathBuf, Project, PathBuf) {
    let src = source(root);
    let dir = root.join("proj");
    let mut p = Project::new("Test", SourceRef::from_file(&src).unwrap());
    let id = uuid::Uuid::new_v4();
    let script =
        Script::from_json(r#"{"end":4000000000,"events":[{"t":0,"ev":{"Play":{"src":0}}}]}"#).unwrap();
    let cam = SimCamera::new(320, 180, (30, 1), Ns::ZERO, script.end);
    let mic = SimMic::new(48_000, 1, 1000.0, Ns::ZERO, script.end);
    std::fs::create_dir_all(dir.join("sessions")).unwrap();
    record(
        &script,
        &MediaSource::File(src.clone()),
        &p.session_path(&dir, id),
        Box::new(cam),
        Box::new(mic),
    )
    .unwrap();
    p.sessions.push(id);
    save(&dir, &p).unwrap();
    (dir, p, src)
}

#[test]
fn roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, p, _) = project_with_session(tmp.path());
    let q = load(&dir).unwrap();
    assert_eq!(p, q);
    assert_eq!(q.version, 1);
    assert!(validate(&dir).unwrap().is_empty(), "{:?}", validate(&dir));
    // saving again is byte-stable
    let a = std::fs::read(dir.join("project.json")).unwrap();
    save(&dir, &q).unwrap();
    assert_eq!(a, std::fs::read(dir.join("project.json")).unwrap());
}

#[test]
fn atomic_write_survives_crash() {
    let tmp = tempfile::tempdir().unwrap();
    let f = tmp.path().join("project.json");
    atomic_write(&f, b"old").unwrap();
    let r = atomic_write_with(&f, b"new contents", || {
        Err(Error::Io(std::io::Error::other("simulated crash")))
    });
    assert!(r.is_err());
    assert_eq!(std::fs::read(&f).unwrap(), b"old");
    let names: Vec<String> = std::fs::read_dir(tmp.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["project.json"], "temp files left");
    atomic_write(&f, b"new").unwrap();
    assert_eq!(std::fs::read(&f).unwrap(), b"new");
}

#[test]
fn rejects_traversal() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, _, _) = project_with_session(tmp.path());
    let pj = dir.join("project.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&pj).unwrap()).unwrap();
    v["sessions"] = serde_json::json!(["../../etc", "/etc/passwd"]);
    std::fs::write(&pj, serde_json::to_vec(&v).unwrap()).unwrap();
    let issues = validate(&dir).unwrap();
    let escapes = issues.iter().filter(|i| i.kind == IssueKind::PathEscapes).count();
    assert_eq!(escapes, 2, "{issues:?}");
    assert!(load(&dir).is_err());
    // a relative source location that escapes the project dir is also rejected
    v["sessions"] = serde_json::json!([]);
    v["source"]["location"] = serde_json::json!("../../secret.mp4");
    std::fs::write(&pj, serde_json::to_vec(&v).unwrap()).unwrap();
    assert!(
        validate(&dir)
            .unwrap()
            .iter()
            .any(|i| i.kind == IssueKind::PathEscapes)
    );
}

#[test]
fn rerender_with_new_layout() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, mut p, _) = project_with_session(tmp.path());
    let sess = dir.join("sessions").join(p.sessions[0].to_string());
    let snapshot = || {
        let mut v: Vec<(String, String)> = std::fs::read_dir(&sess)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                (
                    e.file_name().to_string_lossy().into_owned(),
                    sha256_file(&e.path()).unwrap(),
                )
            })
            .collect();
        v.sort();
        v
    };
    let before = snapshot();
    p.export.layout = Layout::Pip {
        pos: PipPos::Corner(Corner::TopLeft),
        width_frac: 0.25,
        margin_px: 24,
        opacity: 1.0,
        shape: Default::default(),
        border: None,
        shadow: false,
        crop: Default::default(),
    };
    save(&dir, &p).unwrap();
    let p = load(&dir).unwrap();
    let sd = p.session(&dir, p.sessions[0]).unwrap();
    let tl = reconstruct(
        &read_journal(&sd.journal()).unwrap(),
        sd.meta().unwrap().source_duration,
    )
    .unwrap();
    let out = p.exports_dir(&dir).join("combined.mp4");
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    let s = ExportSettings {
        preset: "veryfast".into(),
        ..p.export.clone()
    };
    export_combined(
        &sd,
        &tl,
        &p.source_media(&dir).unwrap(),
        None,
        &s,
        &out,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(snapshot(), before, "sessions/ changed");
    let info = probe(&MediaSource::File(out.clone())).unwrap();
    let v = info.streams.iter().find(|s| s.kind == StreamKind::Video).unwrap();
    let (w, h) = (v.width.unwrap(), v.height.unwrap());
    let (x, y, pw, ph) = pip_rect(w, h, 320, 180, &s.layout).unwrap();
    assert_eq!((x, y), (24, 24));
    let f = frame_indices(&out, Rect { x, y, w: pw, h: ph }).unwrap();
    assert!(f.len() > 100, "PiP barcode found in {} frames", f.len());
}

#[test]
fn unknown_future_version_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, _, _) = project_with_session(tmp.path());
    let pj = dir.join("project.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&pj).unwrap()).unwrap();
    v["version"] = serde_json::json!(2);
    std::fs::write(&pj, serde_json::to_vec(&v).unwrap()).unwrap();
    match load(&dir) {
        Err(Error::InvalidInput(m)) => assert!(m.contains("version 2"), "{m}"),
        other => panic!("expected a version error, got {other:?}"),
    }
}

#[test]
fn index_lists_saved_projects() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, p, _) = project_with_session(tmp.path());
    let idx = Index::open(&tmp.path().join("index.sqlite")).unwrap();
    idx.upsert(&p, &dir).unwrap();
    idx.upsert(&p, &dir).unwrap();
    let all = idx.list().unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(
        (all[0].id, all[0].name.as_str(), all[0].path.as_path()),
        (p.id, "Test", dir.as_path())
    );
}

/// A `project.json` written by the CLI at b894b97 (Plan 3, before PiP styles) still loads, renders
/// with the default layout, and is saved back with the new layout fields at their defaults.
#[test]
fn plan3_project_json_still_loads() {
    let old = include_str!("fixtures/plan3-project.json");
    let p3: Project = serde_json::from_str(old).expect("Plan 3 project.json parses");
    assert_eq!(p3.export.layout, Layout::default());
    assert_eq!((p3.export.crf, p3.export.preset.as_str()), (20, "medium"));

    // its export settings in a project with a session: loads, renders, saves with defaults
    let tmp = tempfile::tempdir().unwrap();
    let (dir, mut p, _) = project_with_session(tmp.path());
    p.export = p3.export.clone();
    save(&dir, &p).unwrap();
    let p = load(&dir).unwrap();
    assert_eq!(p.export, p3.export);
    let sd = p.session(&dir, p.sessions[0]).unwrap();
    let tl = reconstruct(
        &read_journal(&sd.journal()).unwrap(),
        sd.meta().unwrap().source_duration,
    )
    .unwrap();
    let out = tmp.path().join("p3.mp4");
    let s = ExportSettings {
        preset: "veryfast".into(),
        ..p.export.clone()
    };
    export_combined(
        &sd,
        &tl,
        &p.source_media(&dir).unwrap(),
        None,
        &s,
        &out,
        &CancelToken::new(),
    )
    .unwrap();
    assert!(probe(&MediaSource::File(out)).is_ok());
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("project.json")).unwrap()).unwrap();
    let pip = &v["export"]["layout"]["Pip"];
    assert_eq!(pip["shape"], "Rect", "{pip}");
    assert_eq!(pip["border"], serde_json::Value::Null, "{pip}");
    assert_eq!(pip["shadow"], false, "{pip}");
    assert_eq!(
        pip["crop"],
        serde_json::json!({"zoom": 1.0, "cx": 0.5, "cy": 0.5}),
        "{pip}"
    );
}
