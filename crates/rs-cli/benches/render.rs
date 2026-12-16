//! Render benchmark: `cargo bench -p rs-cli --bench render [-- <minutes>...]` (default 2 and 10).
//!
//! For each length: a 1080p30 fixture source with stereo audio, a simulated session of the same
//! length (640x360 camera, beeping mic), then `reactionstudio render` timed in its own process.
//! Peak RSS is the child's `ru_maxrss` from `wait4` (the same counter as VmHWM).
//! Set `BENCH_DIR` to keep the work files somewhere other than the system temp directory.
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, source_video};
use std::path::Path;
use std::process::Command;
use std::time::Instant;

const BIN: &str = env!("CARGO_BIN_EXE_reactionstudio");

fn cli(home: &Path, args: &[&str]) {
    let o = Command::new(BIN)
        .env("XDG_DATA_HOME", home.join("data"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
}

#[cfg(unix)]
fn timed(home: &Path, args: &[&str]) -> (f64, u64) {
    let t0 = Instant::now();
<<<<<<< Updated upstream
    // reaped by libc::wait4 below (std has no way to read the child's own rusage)
    #[allow(clippy::zombie_processes)]
    let child = Command::new(BIN).env("XDG_DATA_HOME", home.join("data")).args(args).spawn().unwrap();
=======
    let child = Command::new(BIN)
        .env("XDG_DATA_HOME", home.join("data"))
        .args(args)
        .spawn()
        .unwrap();
>>>>>>> Stashed changes
    let mut status = 0;
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: waits for our own child; out-params are valid.
    let r = unsafe { libc::wait4(child.id() as libc::pid_t, &mut status, 0, &mut ru) };
    assert_eq!(r, child.id() as libc::pid_t);
    assert!(
        libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0,
        "render failed: {status}"
    );
    #[allow(clippy::unnecessary_cast)]
    (t0.elapsed().as_secs_f64(), ru.ru_maxrss as u64 * 1024) // Linux reports KiB
}

#[cfg(unix)]
fn bench(minutes: f64) {
    let base = std::env::var_os("BENCH_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let tmp = tempfile::tempdir_in(base).unwrap();
    let h = tmp.path();
    let secs = minutes * 60.0;
    let src = h.join("source.mp4");
    let t0 = Instant::now();
    source_video(
        &src,
        &FixtureSpec {
            duration_s: secs,
            fps: (30, 1),
            width: 1920,
            height: 1080,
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
    let gen_s = t0.elapsed().as_secs_f64();
    let spec = h.join("sim.json");
    let v = serde_json::json!({
        "script": {"end": (secs * 1e9) as i64, "events": [{"t": 0, "ev": {"Play": {"src": 0}}}]},
        "camera": {"width": 640, "height": 360, "fps": 30},
        "mic": {"rate": 48000, "beeps": true}
    });
    std::fs::write(&spec, v.to_string()).unwrap();
    let p = h.join("proj");
    let ps = p.to_str().unwrap();
    cli(
        h,
        &[
            "project",
            "create",
            ps,
            "--source",
            src.to_str().unwrap(),
            "--name",
            "bench",
            "--json",
        ],
    );
    let t1 = Instant::now();
    cli(
        h,
        &[
            "session",
            "record",
            ps,
            "--simulate",
            spec.to_str().unwrap(),
            "--json",
        ],
    );
    let rec_s = t1.elapsed().as_secs_f64();
    let (wall, rss) = timed(h, &["render", ps, "--json"]);
    let out = |f: &str| {
        std::fs::metadata(p.join("exports").join(f))
            .map(|m| m.len())
            .unwrap_or(0)
    };
    println!(
        "| {minutes} min | {gen_s:.1} s | {rec_s:.1} s | {wall:.1} s | {:.2}x | {:.0} MiB | {:.1} MiB | {:.1} MiB |",
        secs / wall,
        rss as f64 / 1048576.0,
        out("reaction.mp4") as f64 / 1048576.0,
        out("combined.mp4") as f64 / 1048576.0,
    );
}

fn main() {
    let mut mins: Vec<f64> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    if mins.is_empty() {
        mins = vec![2.0, 10.0];
    }
    #[cfg(unix)]
    {
        println!(
            "| length | fixture gen | sim record | render (reaction + combined) | real-time factor | peak RSS (render) | reaction.mp4 | combined.mp4 |"
        );
        println!("|---|---|---|---|---|---|---|---|");
        for m in mins {
            bench(m);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = mins;
        eprintln!("the render benchmark measures peak RSS with wait4 and runs on Unix only");
    }
}
