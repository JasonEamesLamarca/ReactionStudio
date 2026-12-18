//! Duplicate, archive and restore (Plan 4 Task 4).
use rs_core::CancelToken;
use rs_core::time::Ns;
use rs_export::{ExportSettings, export_combined};
use rs_media::MediaSource;
use rs_project::format::{Project, SourceRef};
use rs_project::ops::{ArchiveOptions, archive, duplicate, restore};
use rs_project::store::{Index, load, save, validate};
use rs_session::journal::read_journal;
use rs_session::record::{Script, record, sha256_file};
use rs_session::sim::{SimCamera, SimMic};
use rs_session::timeline::reconstruct;
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, source_video};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

fn source(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    source_video(
        &p,
        &FixtureSpec {
            duration_s: 5.0,
            fps: (30, 1),
            width: 320,
            height: 180,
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

/// A project with one 3 s simulated session, a transcript, edited cues and an export.
fn project(root: &Path, src_name: &str) -> (PathBuf, Project, PathBuf) {
    let src = source(root, src_name);
    let dir = root.join("proj");
    let mut p = Project::new("Ops", SourceRef::from_file(&src).unwrap());
    let id = uuid::Uuid::new_v4();
    let script =
        Script::from_json(r#"{"end":3000000000,"events":[{"t":0,"ev":{"Play":{"src":0}}}]}"#).unwrap();
    let cam = SimCamera::new(160, 90, (30, 1), Ns::ZERO, script.end);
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
    for (rel, body) in [
        (
            format!("transcripts/{id}.json"),
            "{\"language\":\"en\",\"segments\":[]}",
        ),
        (format!("subtitles/{id}.cues.json"), "{\"cues\":[]}"),
        ("exports/combined.mp4".to_string(), "not really a video"),
    ] {
        let f = dir.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, body).unwrap();
    }
    (dir, p, src)
}

fn index(root: &Path) -> Index {
    Index::open(&root.join("index.sqlite")).unwrap()
}

/// Every file under `dir`, relative, with its SHA-256 and mtime.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, (String, std::time::SystemTime)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let m = std::fs::metadata(&p).unwrap().modified().unwrap();
                out.insert(
                    p.strip_prefix(dir).unwrap().to_path_buf(),
                    (sha256_file(&p).unwrap(), m),
                );
            }
        }
    }
    out
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Render the restored project's session, to show it is usable.
fn render(dir: &Path) {
    let p = load(dir).unwrap();
    let sd = p.session(dir, p.sessions[0]).unwrap();
    let tl = reconstruct(
        &read_journal(&sd.journal()).unwrap(),
        sd.meta().unwrap().source_duration,
    )
    .unwrap();
    let out = dir.join("exports").join("check.mp4");
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    let s = ExportSettings {
        preset: "ultrafast".into(),
        encoder: rs_export::EncoderChoice::Software,
        ..ExportSettings::default()
    };
    export_combined(
        &sd,
        &tl,
        &p.source_media(dir).unwrap(),
        None,
        &s,
        &out,
        &CancelToken::new(),
    )
    .unwrap();
    assert!(std::fs::metadata(&out).unwrap().len() > 1000);
}

#[test]
fn duplicate_copies_sessions_not_exports_or_source() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (dir, p, src) = project(root, "my source.mp4");
    let idx = index(root);
    let dst = root.join("copy");
    let q = duplicate(&dir, &dst, "Copy", &idx).unwrap();
    assert_ne!(q.id, p.id);
    assert_eq!(q.name, "Copy");
    assert_eq!(q.sessions, p.sessions);
    assert_eq!(q.export, p.export);
    let id = p.sessions[0];
    assert!(p.session(&dst, id).unwrap().journal().is_file());
    assert!(dst.join(format!("transcripts/{id}.json")).is_file());
    assert!(dst.join(format!("subtitles/{id}.cues.json")).is_file());
    assert!(
        !dst.join("exports/combined.mp4").exists(),
        "exports are not copied"
    );
    // the source is referenced, not copied
    assert_eq!(
        PathBuf::from(&q.source.location),
        std::path::absolute(&src).unwrap()
    );
    assert!(snapshot(&dst).values().all(|(h, _)| *h != p.source.sha256));
    assert_eq!(load(&dst).unwrap(), q);
    assert!(validate(&dst).unwrap().is_empty(), "{:?}", validate(&dst));
    let rows = idx.list().unwrap();
    assert!(
        rows.iter()
            .any(|r| r.id == q.id && r.path == std::path::absolute(&dst).unwrap())
    );
    // the original is untouched and still valid
    assert_eq!(load(&dir).unwrap(), p);
    // never into a non-empty directory
    assert!(duplicate(&dir, &dst, "Again", &idx).is_err());
}

#[test]
fn archive_without_source_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (dir, p, _) = project(root, "my source.mp4");
    let zip = root.join("out").join("a.zip");
    let opts = ArchiveOptions {
        include_source: false,
        include_exports: false,
    };
    let rep = archive(&dir, &zip, &opts).unwrap();
    assert!(rep.files >= 5 && rep.bytes > 0, "{rep:?}");
    assert_eq!(rep.bytes, std::fs::metadata(&zip).unwrap().len());
    let idx = index(root);
    let dst = root.join("restored");
    let q = restore(&zip, &dst, &idx).unwrap();
    assert_eq!(q.id, p.id, "an id that is not in the index is kept");
    assert_eq!(q.sessions, p.sessions);
    assert_eq!(q.source, p.source);
    assert!(!dst.join("exports/combined.mp4").exists());
    assert!(validate(&dst).unwrap().is_empty(), "{:?}", validate(&dst));
    assert!(idx.list().unwrap().iter().any(|r| r.id == q.id));
    render(&dst);
}

#[test]
fn archive_with_source_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (dir, p, src) = project(root, "reacción.mp4");
    let zip = root.join("b.zip");
    let opts = ArchiveOptions {
        include_source: true,
        include_exports: true,
    };
    archive(&dir, &zip, &opts).unwrap();
    // the on-disk project still points at the original
    assert_eq!(load(&dir).unwrap(), p);
    // the restored copy must not depend on the original
    std::fs::rename(&src, root.join("moved.mp4")).unwrap();
    let dst = root.join("restored");
    let q = restore(&zip, &dst, &index(root)).unwrap();
    assert_eq!(q.source.location, "media/reacción.mp4");
    assert_eq!(q.source.sha256, p.source.sha256);
    assert!(dst.join("media").join("reacción.mp4").is_file());
    assert!(dst.join("exports/combined.mp4").is_file(), "exports included");
    assert!(validate(&dst).unwrap().is_empty(), "{:?}", validate(&dst));
    render(&dst);
}

#[test]
fn archive_never_touches_project_or_source() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (dir, _, src) = project(root, "my source.mp4");
    let before = (
        snapshot(&dir),
        sha256_file(&src).unwrap(),
        std::fs::metadata(&src).unwrap().modified().unwrap(),
    );
    let opts = ArchiveOptions {
        include_source: true,
        include_exports: true,
    };
    archive(&dir, &root.join("c.zip"), &opts).unwrap();
    let after = (
        snapshot(&dir),
        sha256_file(&src).unwrap(),
        std::fs::metadata(&src).unwrap().modified().unwrap(),
    );
    assert_eq!(before, after);
    // and an archive is never written over the original or into sessions/
    assert!(archive(&dir, &src, &opts).is_err());
    let id = load(&dir).unwrap().sessions[0];
    assert!(
        archive(
            &dir,
            &dir.join("sessions").join(id.to_string()).join("x.zip"),
            &opts
        )
        .is_err()
    );
    assert_eq!(sha256_file(&src).unwrap(), before.1);
}

/// A zip with a valid project.json from `dir` plus `extra` entries.
fn handmade_zip(dir: &Path, out: &Path, extra: &[(&str, &[u8])]) {
    let f = std::fs::File::create(out).unwrap();
    let mut z = zip::ZipWriter::new(f);
    let o = zip::write::SimpleFileOptions::default();
    z.start_file("project.json", o).unwrap();
    z.write_all(&std::fs::read(dir.join("project.json")).unwrap())
        .unwrap();
    for (name, body) in extra {
        z.start_file(*name, o).unwrap();
        z.write_all(body).unwrap();
    }
    z.finish().unwrap();
}

#[test]
fn restore_refuses_zip_slip() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (dir, _, _) = project(root, "my source.mp4");
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    for (i, bad) in ["../evil", "sessions/../../evil", "/abs/evil"].iter().enumerate() {
        let zip = root.join(format!("slip{i}.zip"));
        handmade_zip(&dir, &zip, &[(bad, b"pwned")]);
        let before = names(&work);
        let dst = work.join("restored");
        let e = restore(&zip, &dst, &index(root)).unwrap_err().to_string();
        assert!(e.contains("outside") || e.contains("unsafe"), "{bad}: {e}");
        assert!(!dst.exists(), "{bad}: dst created");
        assert!(
            !root.join("evil").exists() && !work.join("evil").exists(),
            "{bad}: escaped"
        );
        assert_eq!(names(&work), before, "{bad}: leftovers");
    }
    assert!(index(root).list().unwrap().is_empty());
}

#[test]
fn restore_refuses_truncated_zip() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (dir, _, _) = project(root, "my source.mp4");
    let zip = root.join("t.zip");
    let opts = ArchiveOptions {
        include_source: true,
        include_exports: false,
    };
    archive(&dir, &zip, &opts).unwrap();
    let bytes = std::fs::read(&zip).unwrap();
    std::fs::write(&zip, &bytes[..bytes.len() / 2]).unwrap();
    let dst = root.join("restored");
    assert!(restore(&zip, &dst, &index(root)).is_err());
    assert!(!dst.exists());
    assert!(index(root).list().unwrap().is_empty());
}

#[test]
fn restore_detects_source_mismatch() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (dir, _, _) = project(root, "my source.mp4");
    let good = root.join("g.zip");
    let opts = ArchiveOptions {
        include_source: true,
        include_exports: false,
    };
    archive(&dir, &good, &opts).unwrap();
    // copy every entry, flipping one byte of the media file
    let mut src = zip::ZipArchive::new(std::fs::File::open(&good).unwrap()).unwrap();
    let bad = root.join("bad.zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&bad).unwrap());
    for i in 0..src.len() {
        let mut e = src.by_index(i).unwrap();
        let name = e.enclosed_name().unwrap().to_string_lossy().replace('\\', "/");
        let mut body = Vec::new();
        e.read_to_end(&mut body).unwrap();
        if name.starts_with("media/") {
            let n = body.len() / 2;
            body[n] ^= 0xff;
        }
        z.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(&body).unwrap();
    }
    z.finish().unwrap();
    let dst = root.join("restored");
    let idx = index(root);
    let e = restore(&bad, &dst, &idx).unwrap_err().to_string();
    assert!(e.contains("sha256"), "{e}");
    assert!(!dst.exists());
    assert!(idx.list().unwrap().is_empty());
}

/// Review I-1: a source replaced since the project was made would give an archive that
/// restore refuses forever. The archive is refused up front, while the user can still act.
#[test]
fn archive_refuses_a_changed_source() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (dir, _, src) = project(root, "my source.mp4");
    let mut body = std::fs::read(&src).unwrap();
    let n = body.len() / 2;
    body[n] ^= 0xff;
    std::fs::write(&src, &body).unwrap();
    let out = root.join("a.zip");
    let opts = ArchiveOptions {
        include_source: true,
        include_exports: false,
    };
    let e = archive(&dir, &out, &opts).unwrap_err().to_string();
    assert!(e.contains("changed since"), "{e}");
    assert!(!out.exists());
    // without the source the archive is still possible
    let opts = ArchiveOptions {
        include_source: false,
        include_exports: false,
    };
    archive(&dir, &out, &opts).unwrap();
}

#[test]
fn restore_twice_gets_new_id() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (dir, p, _) = project(root, "my source.mp4");
    let zip = root.join("d.zip");
    let opts = ArchiveOptions {
        include_source: false,
        include_exports: false,
    };
    archive(&dir, &zip, &opts).unwrap();
    let idx = index(root);
    let a = restore(&zip, &root.join("r1"), &idx).unwrap();
    let b = restore(&zip, &root.join("r2"), &idx).unwrap();
    assert_eq!(a.id, p.id);
    assert_ne!(b.id, a.id);
    assert_eq!(load(&root.join("r2")).unwrap().id, b.id);
    assert_eq!(idx.list().unwrap().len(), 2);
    // a non-empty destination is refused
    std::fs::create_dir_all(root.join("full")).unwrap();
    std::fs::write(root.join("full").join("keep.txt"), "x").unwrap();
    assert!(restore(&zip, &root.join("full"), &idx).is_err());
    assert_eq!(names(&root.join("full")), ["keep.txt"]);
}
