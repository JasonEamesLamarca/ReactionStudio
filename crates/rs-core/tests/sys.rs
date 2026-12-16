//! Platform queries (Plan 3, Task 1).
use rs_core::sys;

#[test]
fn free_bytes_of_temp_dir_is_positive() {
    let n = sys::free_bytes(&std::env::temp_dir()).expect("free space of the temp dir");
    assert!(n > 0, "free bytes {n}");
}

#[test]
fn memory_reports_total_above_available() {
    let m = sys::memory().expect("memory is known on Linux and Windows");
    assert!(m.total > 0 && m.available > 0 && m.total >= m.available, "{m:?}");
}
