//! Model download limits and cancellation, against a local slow HTTP server.
use rs_core::{CancelToken, Error};
use rs_transcribe::models::{ModelEntry, body_budget, ensure_entry_with};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

/// The body budget must allow the largest catalogue model over a slow (1 Mbit/s) link.
#[test]
fn body_budget_scales_with_size() {
    let small = 487_601_967u64;
    let need = Duration::from_secs(small * 8 / 1_000_000);
    assert!(
        body_budget(small) >= need,
        "{:?} < {:?}",
        body_budget(small),
        need
    );
    assert!(body_budget(1) >= Duration::from_secs(60));
}

/// Ctrl-C (the cancel token) stops a download in progress and leaves no partial file.
#[test]
fn download_can_be_cancelled() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut req = [0u8; 1024];
            let _ = s.read(&mut req);
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\n");
            // trickle: one byte every 50 ms, far slower than the client reads
            for _ in 0..2000 {
                if s.write_all(b"x").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    });
    let tmp = tempfile::tempdir().unwrap();
    let m = ModelEntry {
        name: "slow".into(),
        url: format!("http://127.0.0.1:{port}/ggml-slow.bin"),
        sha256: "00".repeat(32),
        size_bytes: 1_000_000,
        licence: "MIT".into(),
        multilingual: false,
        rank: 1,
        ram_bytes: 0,
        relative_cost: 1.0,
    };
    let cancel = CancelToken::new();
    let c = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(800));
        c.cancel();
    });
    let t0 = Instant::now();
    let r = ensure_entry_with(&m, tmp.path(), true, &cancel);
    assert!(matches!(r, Err(Error::Cancelled)), "{r:?}");
    assert!(
        t0.elapsed() < Duration::from_secs(10),
        "cancel took {:?}",
        t0.elapsed()
    );
    let left: Vec<_> = std::fs::read_dir(tmp.path()).unwrap().collect();
    assert!(left.is_empty(), "files left: {left:?}");
}
