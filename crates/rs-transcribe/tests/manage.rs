//! Installing models from local files, listing and removing them.
use rs_core::Error;
use rs_transcribe::models::{
    ModelEntry, default_threads, install_entry_from, install_from, installed_names, remove, threads_for,
};
use sha2::{Digest, Sha256};
use std::path::Path;

/// A catalogue entry for `bytes`, under a real catalogue name so the file name is the usual one.
fn entry(name: &str, bytes: &[u8]) -> ModelEntry {
    ModelEntry {
        name: name.into(),
        url: "http://127.0.0.1:9/unused".into(),
        sha256: Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect(),
        size_bytes: bytes.len() as u64,
        licence: "MIT".into(),
        multilingual: true,
        rank: 1,
        ram_bytes: 0,
        relative_cost: 1.0,
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|it| {
            it.map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn install_from_file_and_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let (src, dir) = (tmp.path().join("usb"), tmp.path().join("models"));
    std::fs::create_dir_all(&src).unwrap();
    let body = b"not a real model, but the right bytes".to_vec();
    let m = entry("tiny", &body);
    // a single file with any name
    let file = src.join("downloaded.bin");
    std::fs::write(&file, &body).unwrap();
    let p = install_entry_from(&m, &file, &dir).unwrap();
    assert_eq!(p, dir.join("ggml-tiny.bin"));
    assert_eq!(std::fs::read(&p).unwrap(), body);
    assert_eq!(names(&dir), ["ggml-tiny.bin"]);
    // a folder that holds the model under its usual name
    let dir2 = tmp.path().join("models2");
    std::fs::write(src.join("ggml-tiny.bin"), &body).unwrap();
    assert_eq!(
        install_entry_from(&m, &src, &dir2).unwrap(),
        dir2.join("ggml-tiny.bin")
    );
    // installing again keeps the valid file
    assert_eq!(
        install_entry_from(&m, &src, &dir2).unwrap(),
        dir2.join("ggml-tiny.bin")
    );
    assert_eq!(installed_names(&dir2), ["tiny"]);
}

#[test]
fn install_from_rejects_wrong_file() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("models");
    let good = b"the expected model bytes".to_vec();
    let m = entry("base", &good);
    // same size, other content; and a truncated file
    for (i, bad) in [b"the EXPECTED model bytes".to_vec(), good[..10].to_vec()]
        .iter()
        .enumerate()
    {
        let src = tmp.path().join(format!("bad{i}.bin"));
        std::fs::write(&src, bad).unwrap();
        let r = install_entry_from(&m, &src, &dir);
        assert!(
            matches!(&r, Err(Error::Media(e)) if e.contains("checksum mismatch")),
            "{r:?}"
        );
        assert_eq!(&std::fs::read(&src).unwrap(), bad, "the source is untouched");
        assert!(names(&dir).is_empty(), "{:?}", names(&dir));
    }
    // a missing source, and a folder without the file
    let r = install_entry_from(&m, &tmp.path().join("absent.bin"), &dir);
    assert!(matches!(r, Err(Error::InvalidInput(_))), "{r:?}");
    let r = install_entry_from(&m, tmp.path(), &dir);
    assert!(matches!(r, Err(Error::InvalidInput(_))), "{r:?}");
    // the real catalogue refuses a file that is not the model
    let src = tmp.path().join("ggml-tiny.bin");
    std::fs::write(&src, b"junk").unwrap();
    let r = install_from("tiny", &src, &dir);
    assert!(matches!(r, Err(Error::Media(_))), "{r:?}");
    let r = install_from("no-such-model", &src, &dir);
    assert!(matches!(r, Err(Error::InvalidInput(_))), "{r:?}");
}

#[test]
fn remove_deletes_and_errors_when_absent() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("ggml-small.bin"), b"x").unwrap();
    std::fs::write(tmp.path().join("notes.txt"), b"x").unwrap();
    assert_eq!(installed_names(tmp.path()), ["small"]);
    remove("small", tmp.path()).unwrap();
    assert!(installed_names(tmp.path()).is_empty());
    assert_eq!(names(tmp.path()), ["notes.txt"], "only the model file is deleted");
    assert!(matches!(remove("small", tmp.path()), Err(Error::InvalidInput(_))));
    assert!(matches!(remove("nope", tmp.path()), Err(Error::InvalidInput(_))));
    assert!(installed_names(&tmp.path().join("absent")).is_empty());
}

/// One Whisper thread per processor core, not per logical processor: more threads than free
/// cores made a transcription six times slower (see `default_threads`).
#[test]
fn whisper_threads_follow_the_cores() {
    // 4 cores, 8 hyper-threads (the i7-3770 it was measured on)
    assert_eq!(threads_for(8, Some(4), true), 4);
    // no hyper-threading: one core is left for everything else
    assert_eq!(threads_for(8, Some(8), false), 7);
    assert_eq!(threads_for(8, None, false), 7);
    // the core count is unknown on x86: two threads per core are assumed
    assert_eq!(threads_for(8, None, true), 4);
    // a container that sees the host's 12 cores but may use 4 processors
    assert_eq!(threads_for(4, Some(12), true), 2);
    // small machines keep what they have; big ones stop at 8
    assert_eq!(threads_for(1, Some(1), true), 1);
    assert_eq!(threads_for(2, Some(2), true), 2);
    assert_eq!(threads_for(2, None, true), 2);
    assert_eq!(threads_for(32, Some(16), true), 8);
    assert_eq!(threads_for(0, None, true), 1);
    let n = default_threads();
    assert!((1..=8).contains(&n));
}

#[test]
fn allowed_processor_lists_are_read() {
    use rs_transcribe::models::parse_cpu_list;
    assert_eq!(parse_cpu_list("0-3"), vec![0, 1, 2, 3]);
    // a container given four of the host's processors
    assert_eq!(parse_cpu_list("1,4,6,9\n"), vec![1, 4, 6, 9]);
    assert_eq!(parse_cpu_list("\t0-1,8, 10-11"), vec![0, 1, 8, 10, 11]);
    assert_eq!(parse_cpu_list("5"), vec![5]);
    assert!(parse_cpu_list("").is_empty());
    assert!(parse_cpu_list("x,3-1").is_empty());
}
