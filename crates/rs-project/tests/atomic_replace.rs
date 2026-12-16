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

/// Review finding I4: another program (an antivirus scanner, the search indexer) briefly holds
/// the file open without delete sharing. The replace waits for it, up to 1 s, instead of failing
/// the save.
#[cfg(windows)]
#[test]
fn replace_waits_for_a_brief_sharing_lock() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("project.json");
    write_atomic(&p, b"old contents").unwrap();
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&p)
        .unwrap();
    let t = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        drop(lock);
    });
    let r = write_atomic(&p, b"new");
    t.join().unwrap();
    r.expect("replace under a 300 ms sharing lock");
    assert_eq!(std::fs::read(&p).unwrap(), b"new");
}
