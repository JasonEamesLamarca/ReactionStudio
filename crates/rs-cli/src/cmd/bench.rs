//! `benchmark render`: a generated 1080p30 source with stereo audio, a simulated session of the
//! same length (640x360 camera, beeping mic), then `render` timed in its own process. Peak RSS is
//! the child's `ru_maxrss` from `wait4` (the same counter as VmHWM), on Unix.
//!
//! Work files go to the system temp directory, or `BENCH_DIR` when set, and are removed after.
use crate::{Ctx, Out};
use rs_core::{Error, Result};
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, source_video};
use serde_json::json;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

fn exe() -> Result<std::path::PathBuf> {
    std::env::current_exe().map_err(Error::Io)
}

fn cli(home: &Path, args: &[&str]) -> Result<()> {
    let o = Command::new(exe()?)
        .env("XDG_DATA_HOME", home.join("data"))
        .args(args)
        .output()?;
    if !o.status.success() {
        return Err(Error::Media(format!(
            "benchmark step {args:?} failed: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        )));
    }
    Ok(())
}

/// Run `render` in a child; (wall seconds, peak RSS bytes if known).
#[cfg(unix)]
fn timed(home: &Path, args: &[&str]) -> Result<(f64, Option<u64>)> {
    let t0 = Instant::now();
    // reaped by libc::wait4 below (std has no way to read the child's own rusage)
    #[allow(clippy::zombie_processes)]
    let child = Command::new(exe()?)
        .env("XDG_DATA_HOME", home.join("data"))
        .args(args)
        .stdout(std::process::Stdio::null())
        .spawn()?;
    let mut status = 0;
    // SAFETY: zeroed rusage is a valid out-parameter.
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: waits for our own child; out-params are valid.
    let r = unsafe { libc::wait4(child.id() as libc::pid_t, &mut status, 0, &mut ru) };
    if r != child.id() as libc::pid_t {
        return Err(Error::Io(std::io::Error::last_os_error()));
    }
    if !(libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0) {
        return Err(Error::Media(format!("benchmark render failed (status {status})")));
    }
    #[allow(clippy::unnecessary_cast)]
    let rss = ru.ru_maxrss as u64 * 1024; // Linux reports KiB
    Ok((t0.elapsed().as_secs_f64(), Some(rss)))
}

/// Run `render` in a child; (wall seconds, peak working set bytes).
#[cfg(windows)]
fn timed(home: &Path, args: &[&str]) -> Result<(f64, Option<u64>)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    let t0 = Instant::now();
    let mut child = Command::new(exe()?)
        .env("XDG_DATA_HOME", home.join("data"))
        .args(args)
        .stdout(std::process::Stdio::null())
        .spawn()?;
    let status = child.wait()?;
    let wall = t0.elapsed().as_secs_f64();
    if !status.success() {
        return Err(Error::Media(format!("benchmark render failed ({status})")));
    }
    // SAFETY: the child's handle stays open until `child` is dropped; zeroed counters with cb set.
    let mut pmc: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let ok = unsafe { GetProcessMemoryInfo(child.as_raw_handle() as _, &mut pmc, pmc.cb) };
    Ok((wall, (ok != 0).then_some(pmc.PeakWorkingSetSize as u64)))
}

#[cfg(not(any(unix, windows)))]
fn timed(home: &Path, args: &[&str]) -> Result<(f64, Option<u64>)> {
    let t0 = Instant::now();
    cli(home, args)?;
    Ok((t0.elapsed().as_secs_f64(), None))
}

pub fn render(minutes: f64, ctx: &Ctx) -> Result<Out> {
    if !(minutes.is_finite() && minutes > 0.0 && minutes <= 120.0) {
        return Err(Error::InvalidInput("--minutes must be between 0 and 120".into()));
    }
    let base = std::env::var_os("BENCH_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let tmp = tempfile::tempdir_in(base)?;
    let h = tmp.path();
    let secs = minutes * 60.0;
    let src = h.join("source.mp4");
    ctx.note(&format!("generating a {minutes} min 1080p30 source…"));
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
    )?;
    let fixture_s = t0.elapsed().as_secs_f64();
    ctx.cancel.check()?;
    let spec = h.join("sim.json");
    let v = json!({
        "script": {"end": (secs * 1e9) as i64, "events": [{"t": 0, "ev": {"Play": {"src": 0}}}]},
        "camera": {"width": 640, "height": 360, "fps": 30},
        "mic": {"rate": 48000, "beeps": true}
    });
    std::fs::write(&spec, v.to_string())?;
    let proj = h.join("proj");
    let ps = proj
        .to_str()
        .ok_or_else(|| Error::InvalidInput("temp path is not UTF-8".into()))?;
    let srcs = src
        .to_str()
        .ok_or_else(|| Error::InvalidInput("temp path is not UTF-8".into()))?;
    let specs = spec
        .to_str()
        .ok_or_else(|| Error::InvalidInput("temp path is not UTF-8".into()))?;
    cli(
        h,
        &[
            "project", "create", ps, "--source", srcs, "--name", "bench", "--json",
        ],
    )?;
    ctx.note("recording a simulated session…");
    let t1 = Instant::now();
    cli(h, &["session", "record", ps, "--simulate", specs, "--json"])?;
    let record_s = t1.elapsed().as_secs_f64();
    ctx.cancel.check()?;
    ctx.note("rendering…");
    let (render_s, rss) = timed(h, &["render", ps, "--json"])?;
    let mib = |f: &str| {
        std::fs::metadata(proj.join("exports").join(f))
            .map(|m| m.len() as f64 / 1048576.0)
            .unwrap_or(0.0)
    };
    let rtf = secs / render_s;
    let peak = rss.map(|b| b as f64 / 1048576.0);
    Ok(Out::ok(
        json!({
            "minutes": minutes, "source": "1920x1080 30 fps, 48 kHz stereo",
            "fixture_s": fixture_s, "record_s": record_s, "render_s": render_s,
            "realtime_factor": rtf, "peak_rss_mib": peak,
            "reaction_mib": mib("reaction.mp4"), "combined_mib": mib("combined.mp4"),
        }),
        format!(
            "render: {render_s:.1} s for {minutes} min ({rtf:.2}x real time), peak RSS {}",
            peak.map(|m| format!("{m:.0} MiB"))
                .unwrap_or_else(|| "n/a".into())
        ),
    ))
}
