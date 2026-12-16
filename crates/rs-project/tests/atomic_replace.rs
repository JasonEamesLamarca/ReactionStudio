//! Atomic replace over a file another handle has open (the Windows sharing-violation case).
use rs_project::atomic::atomic_write as write_atomic;

#[test]
fn atomic_replace_over_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("project.json");
    write_atomic(&p, b"old contents").unwrap();
    let reader = std::fs::File::open(&p).unwrap();
    let r = write_atomic(&p, b"new");
    drop(reader);
    let now = std::fs::read(&p).unwrap();
    match r {
        Ok(()) => assert_eq!(now, b"new"),
        Err(_) => assert_eq!(now, b"old contents", "a failed replace must leave the old file"),
    }
    // nothing left behind but the file itself
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 1, "{names:?}");
}
