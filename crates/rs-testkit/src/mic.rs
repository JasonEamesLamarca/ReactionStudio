//! A paced virtual microphone for tests.
//!
//! A private PulseAudio server (own socket, own state directory) runs a null sink `rs_sink`. Its
//! monitor is exposed to ALSA, and so to cpal, as the pcm `rs_test` through a generated ALSA
//! config. Tests point `ALSA_CONFIG_PATH` at that config before the first ALSA call in the
//! process. Audio played into the sink (`play`) comes back from `rs_test` paced in real time.
//!
//! Needs the `pulseaudio`, `pulseaudio-utils` (pacat, pactl) and `libasound2-plugins` (ALSA pulse
//! plugin) packages. The ALSA `file` plugin cannot stand in: it is not paced and its `infile` is
//! mostly not read on capture (measured 2026-12-16).
use rs_core::{Error, Result};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// The sink's sample rate; the monitor delivers mono s16 at this rate.
pub const RATE: u32 = 48_000;

pub struct TestMic {
    dir: PathBuf,
    server: String,
    conf: PathBuf,
    daemon: Child,
}

fn io(msg: String) -> Error {
    Error::Io(std::io::Error::other(msg))
}

impl TestMic {
    /// Start the private server and write the ALSA config. The server exits on its own 30 s after
    /// its last client disconnects, so a test binary that never drops this does not leak it.
    pub fn start() -> Result<TestMic> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rs-testmic-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir)?;
        let sock = dir.join("native");
        let server = format!("unix:{}", sock.display());
        let daemon = Command::new("pulseaudio")
            .args([
                "-n",
                "--daemonize=no",
                "--exit-idle-time=30",
                "--use-pid-file=no",
                "--disallow-exit=no",
                "--log-target=stderr",
                "-L",
                &format!(
                    "module-native-protocol-unix socket={} auth-anonymous=1",
                    sock.display()
                ),
                "-L",
                "module-null-sink sink_name=rs_sink rate=48000 channels=1 format=s16le",
            ])
            .env("PULSE_RUNTIME_PATH", &dir)
            .env("PULSE_STATE_PATH", &dir)
            .env("HOME", &dir)
            // no D-Bus: a second private server (another test binary) would fail on the bus name
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}", dir.join("no-bus").display()),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| io(format!("cannot start pulseaudio (install pulseaudio): {e}")))?;
        let mut mic = TestMic {
            conf: dir.join("asound-test.conf"),
            dir,
            server,
            daemon,
        };
        let t0 = Instant::now();
        loop {
            let ok = Command::new("pactl")
                .args(["-s", &mic.server, "info"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok {
                break;
            }
            if let Ok(Some(st)) = mic.daemon.try_wait() {
                return Err(io(format!("pulseaudio exited at start: {st}")));
            }
            if t0.elapsed() > Duration::from_secs(10) {
                return Err(io("pulseaudio did not come up within 10 s".into()));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let system = Path::new("/usr/share/alsa/alsa.conf");
        if !system.exists() {
            return Err(io("no /usr/share/alsa/alsa.conf".into()));
        }
        std::fs::write(
            &mic.conf,
            format!(
                "<{}>\npcm.rs_test {{\n  type pulse\n  server \"{}\"\n  device \"rs_sink.monitor\"\n  \
                 hint {{ show on description \"ReactionStudio test mic\" }}\n}}\n",
                system.display(),
                mic.server
            ),
        )?;
        mic.daemon_check()?;
        Ok(mic)
    }

    fn daemon_check(&mut self) -> Result<()> {
        match self.daemon.try_wait() {
            Ok(None) => Ok(()),
            Ok(Some(st)) => Err(io(format!("pulseaudio exited: {st}"))),
            Err(e) => Err(e.into()),
        }
    }

    /// The ALSA config to put in `ALSA_CONFIG_PATH`: the system config plus `pcm.rs_test`.
    pub fn alsa_config(&self) -> &Path {
        &self.conf
    }

    /// The server address (`unix:<socket>`).
    pub fn server(&self) -> &str {
        &self.server
    }

    /// Play mono s16 samples at `RATE` into the sink (in real time, through pacat). Kill or wait
    /// on the returned child.
    pub fn play(&self, samples: &[i16]) -> Result<Child> {
        let mut child = Command::new("pacat")
            .args([
                "--playback",
                &format!("--server={}", self.server),
                "--device=rs_sink",
                "--format=s16le",
                &format!("--rate={RATE}"),
                "--channels=1",
                "--raw",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| io(format!("cannot start pacat (install pulseaudio-utils): {e}")))?;
        let mut stdin = child.stdin.take().expect("piped stdin");
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&bytes);
        });
        Ok(child)
    }
}

impl Drop for TestMic {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A sine tone as mono s16 (`amp` is linear, 1.0 = full scale).
pub fn tone_s16(hz: f32, amp: f32, rate: u32, secs: f32) -> Vec<i16> {
    let n = (secs * rate as f32) as usize;
    (0..n)
        .map(|i| {
            let x = amp * (2.0 * std::f32::consts::PI * hz * i as f32 / rate as f32).sin();
            (x * 32767.0).round().clamp(-32768.0, 32767.0) as i16
        })
        .collect()
}
