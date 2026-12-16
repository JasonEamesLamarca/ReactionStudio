//! Local path checks (Plan 3, Task 1; owner default 2026-12-16: network paths are refused).
use rs_core::paths::{NETWORK_PATH_MESSAGE, check_local};
use std::path::{Path, PathBuf};

#[test]
fn network_path_message_is_the_owner_text() {
    assert_eq!(
        NETWORK_PATH_MESSAGE,
        "network paths are not supported; copy the file to this computer first"
    );
}

#[cfg(windows)]
#[test]
fn unc_paths_are_refused() {
    for p in [
        r"\\server\share\a.mp4",
        r"\\?\UNC\server\share\a.mp4",
        "//server/share/a.mp4",
    ] {
        let e = check_local(Path::new(p)).expect_err(p);
        assert!(e.to_string().contains(NETWORK_PATH_MESSAGE), "{p}: {e}");
    }
    check_local(Path::new(r"C:\x\a.mp4")).expect("drive path");
    check_local(Path::new(r"\\?\C:\x\a.mp4")).expect("verbatim drive path");
}

#[test]
fn long_local_path_is_accepted() {
    let mut p = PathBuf::from(std::env::temp_dir());
    while p.as_os_str().len() < 300 {
        p.push("a-rather-long-folder-name");
    }
    p.push("clip.mp4");
    check_local(&p).expect("long local path");
}

#[test]
fn relative_paths_are_local() {
    check_local(Path::new("clip.mp4")).expect("relative");
}
