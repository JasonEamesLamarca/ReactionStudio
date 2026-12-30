//! End-to-end tests of the `reactionstudio` binary.
use rs_testkit::fixtures::{AudioFixture, FixtureSpec, source_video};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
// only the SIGINT tests (Linux) drive a child process by hand
#[cfg(target_os = "linux")]
use std::{
    process::Stdio,
    time::{Duration, Instant},
};

fn bin(home: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_reactionstudio"));
    // keep the project index out of the real data dir; the model cache stays shared
    c.env("XDG_DATA_HOME", home.join("data"));
    c
}

fn run(home: &Path, args: &[&str]) -> Output {
    let o = bin(home).args(args).output().unwrap();
    eprintln!(
        "$ reactionstudio {}\n-> {:?}\nstdout: {}\nstderr: {}",
        args.join(" "),
        o.status.code(),
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    o
}

fn ok_json(home: &Path, args: &[&str]) -> Value {
    let o = run(home, args);
    assert_eq!(o.status.code(), Some(0), "{args:?} failed");
    serde_json::from_slice(&o.stdout).expect("stdout is JSON")
}

fn source(dir: &Path, secs: f64) -> PathBuf {
    let p = dir.join("source video.mp4");
    source_video(
        &p,
        &FixtureSpec {
            duration_s: secs,
            fps: (30, 1),
            width: 640,
            height: 360,
            audio: Some(AudioFixture {
                sample_rate: 44_100,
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

fn sim_spec(dir: &Path, end_s: f64, speech: Option<&Path>) -> PathBuf {
    let mut v = serde_json::json!({
        "script": {"end": (end_s * 1e9) as i64, "events": [{"t": 0, "ev": {"Play": {"src": 0}}}]},
        "camera": {"width": 320, "height": 180, "fps": 30},
        "mic": {"rate": 48000, "beeps": speech.is_none()}
    });
    if let Some(s) = speech {
        v["mic"]["speech"] = Value::from(s.to_str().unwrap());
        v["mic"]["speech_at_s"] = Value::from(1.5);
    }
    let p = dir.join("sim.json");
    std::fs::write(&p, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    p
}

fn ffprobe(path: &Path, extra: &[&str]) -> Value {
    let o = Command::new("ffprobe")
        .args(["-v", "error", "-of", "json", "-show_streams"])
        .args(extra)
        .arg(path)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}

fn title(s: &Value) -> Option<&str> {
    s["tags"]["title"].as_str().or(s["tags"]["name"].as_str())
}

fn streams<'a>(v: &'a Value, kind: &str) -> Vec<&'a Value> {
    v["streams"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["codec_type"] == kind)
        .collect()
}

#[test]
fn end_to_end() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let src = source(h, 12.0);
    let wav = h.join("speech.wav");
    let st = Command::new("espeak-ng")
        .args(["-s", "140", "-w"])
        .arg(&wav)
        .arg("this is a reaction studio test")
        .status()
        .expect("espeak-ng installed");
    assert!(st.success());
    let spec = sim_spec(h, 10.0, Some(&wav));
    let proj = h.join("proj");
    let p = proj.to_str().unwrap();

    let c = ok_json(
        h,
        &[
            "project",
            "create",
            p,
            "--source",
            src.to_str().unwrap(),
            "--name",
            "E2E",
            "--json",
        ],
    );
    assert_eq!(c["name"], "E2E");
    let r = ok_json(
        h,
        &[
            "session",
            "record",
            p,
            "--simulate",
            spec.to_str().unwrap(),
            "--json",
        ],
    );
    let sid = r["session"].as_str().unwrap().to_string();
    let t = ok_json(
        h,
        &["transcribe", p, "--model", "base", "--download-model", "--json"],
    );
    let text = t["text"].as_str().unwrap().to_lowercase();
    assert!(text.contains("test"), "transcript: {text}");
    assert!(proj.join("transcripts").join(format!("{sid}.json")).is_file());

    // edited cues survive a second transcription (retranscribe_keeps_edited_cues)
    let mut doc = ok_json(h, &["subtitles", "show", p, "--json"]);
    doc["cues"][0]["text"] = Value::from("my own words");
    let f = h.join("edited.json");
    std::fs::write(&f, serde_json::to_vec(&doc).unwrap()).unwrap();
    ok_json(h, &["subtitles", "set", p, f.to_str().unwrap(), "--json"]);
    let cues_json = proj.join("subtitles").join(format!("{sid}.cues.json"));
    let before = std::fs::read(&cues_json).unwrap();
    let t2 = ok_json(h, &["transcribe", p, "--model", "base", "--json"]);
    assert_eq!(t2["cues_kept"], true, "{t2}");
    assert_eq!(t2["model"], "base", "{t2}");
    // `auto` picks among the installed models (at least `base` is there now) and says which
    let t3 = ok_json(h, &["transcribe", p, "--model", "auto", "--json"]);
    let used = t3["model"].as_str().unwrap();
    assert!(["tiny", "base", "small"].contains(&used), "{t3}");
    assert!(
        t3["text"].as_str().unwrap().to_lowercase().contains("test"),
        "{t3}"
    );
    assert_eq!(std::fs::read(&cues_json).unwrap(), before, "cues.json changed");

    let out = ok_json(h, &["render", p, "--preset", "veryfast", "--json"]);
    let combined = proj.join("exports/combined.mp4");
    let reaction = proj.join("exports/reaction.mp4");
    assert!(combined.is_file() && reaction.is_file(), "{out}");
    assert_eq!(out["subtitles"].as_bool(), Some(true), "{out}");

    // the ffprobe check from Task 8, plus the subtitle stream
    let v = ffprobe(&combined, &[]);
    assert_eq!(streams(&v, "video").len(), 1);
    assert_eq!(streams(&v, "video")[0]["codec_name"], "h264");
    let a = streams(&v, "audio");
    let titles: Vec<_> = a.iter().map(|s| title(s)).collect();
    assert_eq!(
        titles,
        [
            Some("Commentary + Original"),
            Some("Original Audio"),
            Some("Commentary")
        ]
    );
    let defaults: Vec<_> = a.iter().map(|s| s["disposition"]["default"].as_i64()).collect();
    assert_eq!(defaults, [Some(1), Some(0), Some(0)]);
    assert!(a.iter().all(|s| s["codec_name"] == "aac"));
    let s = streams(&v, "subtitle");
    assert_eq!(s.len(), 1, "combined.mp4 subtitle streams");
    assert_eq!(s[0]["codec_name"], "mov_text");
    let pk = ffprobe(&combined, &["-select_streams", "s", "-show_packets"]);
    assert!(
        !pk["packets"].as_array().unwrap().is_empty(),
        "no subtitle packets"
    );
    let rv = ffprobe(&reaction, &[]);
    assert_eq!(streams(&rv, "audio").len(), 1);
    assert_eq!(streams(&rv, "subtitle").len(), 1, "reaction.mp4 subtitle streams");

    let vtt = h.join("out.vtt");
    ok_json(
        h,
        &[
            "subtitles",
            "export",
            p,
            "--format",
            "vtt",
            "--timeline",
            "combined",
            "-o",
            vtt.to_str().unwrap(),
            "--json",
        ],
    );
    let vt = std::fs::read_to_string(&vtt).unwrap();
    assert!(vt.starts_with("WEBVTT") && vt.contains("-->"), "{vt}");

    let mix = h.join("mix");
    ok_json(h, &["audio", "mix", p, "-o", mix.to_str().unwrap(), "--json"]);
    for f in ["original.m4a", "commentary.m4a", "commentary_original.m4a"] {
        assert_eq!(streams(&ffprobe(&mix.join(f), &[]), "audio").len(), 1, "{f}");
    }

    let tl = h.join("timeline.json");
    ok_json(
        h,
        &[
            "export",
            p,
            "--asset",
            "timeline",
            "-o",
            tl.to_str().unwrap(),
            "--json",
        ],
    );
    let tv: Value = serde_json::from_slice(&std::fs::read(&tl).unwrap()).unwrap();
    assert!(!tv["segments"].as_array().unwrap().is_empty());

    let val = ok_json(h, &["project", "validate", p, "--json"]);
    assert_eq!(val["valid"], true, "{val}");
    let list = ok_json(h, &["project", "list", "--json"]);
    assert_eq!(list["projects"].as_array().unwrap().len(), 1, "{list}");
}

#[test]
fn json_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let p = h.join("proj");
    let o = run(
        h,
        &[
            "project",
            "create",
            p.to_str().unwrap(),
            "--source",
            "/nonexistent/x.mp4",
            "--name",
            "x",
            "--json",
        ],
    );
    assert_eq!(o.status.code(), Some(3));
    assert!(o.stdout.is_empty());
    let e: Value = serde_json::from_slice(&o.stderr).expect("stderr is JSON");
    assert_eq!(e["error"]["code"], "invalid_input");
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("/nonexistent/x.mp4")
    );
    assert!(!p.join("project.json").exists());

    // usage errors: exit 2, JSON too
    let o = run(h, &["render", "--json", "--corner", "middle"]);
    assert_eq!(o.status.code(), Some(2));
    let e: Value = serde_json::from_slice(&o.stderr).expect("stderr is JSON");
    assert_eq!(e["error"]["code"], "usage");

    // a project dir that does not exist
    let o = run(h, &["render", h.join("nope").to_str().unwrap(), "--json"]);
    assert_eq!(o.status.code(), Some(3));
    serde_json::from_slice::<Value>(&o.stderr).expect("stderr is JSON");
}

#[cfg(unix)]
#[test]
fn sigint_render() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let src = source(h, 40.0);
    let spec = sim_spec(h, 40.0, None);
    let proj = h.join("proj");
    let p = proj.to_str().unwrap();
    ok_json(
        h,
        &[
            "project",
            "create",
            p,
            "--source",
            src.to_str().unwrap(),
            "--name",
            "S",
            "--json",
        ],
    );
    ok_json(
        h,
        &[
            "session",
            "record",
            p,
            "--simulate",
            spec.to_str().unwrap(),
            "--json",
        ],
    );

    let exports = proj.join("exports");
    let mut child = bin(h)
        .args(["render", p, "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let staged = |d: &Path| {
        std::fs::read_dir(d)
            .map(|it| {
                it.filter_map(|e| e.ok())
                    .any(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            })
            .unwrap_or(false)
    };
    let t0 = Instant::now();
    while !staged(&exports) {
        assert!(t0.elapsed() < Duration::from_secs(60), "render never started");
        assert!(
            child.try_wait().unwrap().is_none(),
            "render finished before SIGINT"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(300));
    let st = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(st.success());
    let o = child.wait_with_output().unwrap();
    eprintln!("stderr: {}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(o.status.code(), Some(5));
    let e: Value = serde_json::from_slice(&o.stderr).expect("stderr is JSON");
    assert_eq!(e["error"]["code"], "cancelled");
    assert!(!exports.join("combined.mp4").exists());
    assert!(!staged(&exports), "temp files left in exports/");
}

#[test]
fn diagnostics_reports_gpl_x264() {
    let tmp = tempfile::tempdir().unwrap();
    let v = ok_json(tmp.path(), &["diagnostics", "--json"]);
    let lic = v["ffmpeg"]["license"].as_str().unwrap();
    let conf = v["ffmpeg"]["configuration"].as_str().unwrap();
    assert!(lic.contains("GPL"), "{lic}");
    assert!(
        conf.contains("--enable-libx264") && conf.contains("--enable-gpl"),
        "{conf}"
    );
    assert!(!conf.contains("--enable-nonfree"), "{conf}");
    for e in ["libx264", "aac", "mov_text", "subrip"] {
        assert_eq!(v["encoders"][e], true, "encoder {e}");
    }
    assert_eq!(v["ffmpeg"]["abi_check"], "ok", "{v}");
    assert!(v["cpu"]["logical"].as_u64().unwrap() >= 1);
    assert!(v["disk"]["free_bytes"].as_u64().is_some(), "{v}");
}

/// The FFmpeg build carries the platform's hardware H.264 encoders (ADR-0008). Compiled in only:
/// whether this machine can use them is `hw_encoders` (probed).
#[test]
fn diagnostics_lists_hw_encoders_compiled() {
    let tmp = tempfile::tempdir().unwrap();
    let v = ok_json(tmp.path(), &["diagnostics", "--json"]);
    let mut want = vec!["h264_nvenc"];
    if cfg!(target_os = "linux") {
        want.push("h264_vaapi");
    }
    if cfg!(windows) {
        want.extend(["h264_amf", "h264_mf"]);
    }
    for e in want {
        assert_eq!(
            v["encoders"][e], true,
            "encoder {e} not compiled in: {}",
            v["encoders"]
        );
    }
}

#[test]
fn render_encoder_flag() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let src = source(h, 4.0);
    let spec = sim_spec(h, 3.0, None);
    let proj = h.join("proj");
    let p = proj.to_str().unwrap();
    ok_json(
        h,
        &[
            "project",
            "create",
            p,
            "--source",
            src.to_str().unwrap(),
            "--name",
            "Enc",
            "--json",
        ],
    );
    ok_json(
        h,
        &[
            "session",
            "record",
            p,
            "--simulate",
            spec.to_str().unwrap(),
            "--json",
        ],
    );
    let out = ok_json(
        h,
        &[
            "render",
            p,
            "--preset",
            "ultrafast",
            "--encoder",
            "software",
            "--json",
        ],
    );
    assert_eq!(out["encoder"], "libx264", "{out}");
    let pj: Value = serde_json::from_slice(&std::fs::read(proj.join("project.json")).unwrap()).unwrap();
    assert_eq!(pj["export"]["encoder"], "Software", "{pj}");
    let bad = run(h, &["render", p, "--encoder", "h264_bogus", "--json"]);
    assert_ne!(bad.status.code(), Some(0));
}

/// The file's full contents: comparing them proves the file is unchanged, on every platform.
fn sha(p: &Path) -> Vec<u8> {
    std::fs::read(p).unwrap()
}

/// `-o` must never replace the original video or a session's captures (spec §14).
#[test]
fn outputs_never_overwrite_originals() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let src = source(h, 4.0);
    let spec = sim_spec(h, 3.0, None);
    let proj = h.join("proj");
    let p = proj.to_str().unwrap();
    ok_json(
        h,
        &[
            "project",
            "create",
            p,
            "--source",
            src.to_str().unwrap(),
            "--name",
            "G",
            "--json",
        ],
    );
    let r = ok_json(
        h,
        &[
            "session",
            "record",
            p,
            "--simulate",
            spec.to_str().unwrap(),
            "--json",
        ],
    );
    let mic = proj
        .join("sessions")
        .join(r["session"].as_str().unwrap())
        .join("mic.mkv");
    let (src_sum, mic_sum) = (sha(&src), sha(&mic));
    // the same file through a different spelling of the path
    let src_alias = proj.join("..").join(src.file_name().unwrap());
    for out in [&src, &src_alias, &mic] {
        let o = run(
            h,
            &[
                "export",
                p,
                "--asset",
                "timeline",
                "-o",
                out.to_str().unwrap(),
                "--json",
            ],
        );
        assert_eq!(o.status.code(), Some(3), "export -o {}", out.display());
        let o = run(
            h,
            &[
                "export",
                p,
                "--asset",
                "camera",
                "-o",
                out.to_str().unwrap(),
                "--json",
            ],
        );
        assert_eq!(o.status.code(), Some(3), "export camera -o {}", out.display());
    }
    let o = run(
        h,
        &[
            "audio",
            "mix",
            p,
            "-o",
            mic.parent().unwrap().to_str().unwrap(),
            "--json",
        ],
    );
    assert_eq!(o.status.code(), Some(3), "audio mix into the session directory");
    assert_eq!(sha(&src), src_sum, "source changed");
    assert_eq!(sha(&mic), mic_sum, "mic.mkv changed");
}

#[test]
fn devices_list_json() {
    let tmp = tempfile::tempdir().unwrap();
    let v = ok_json(tmp.path(), &["devices", "list", "--json"]);
    assert!(v["cameras"].is_array(), "{v}");
    assert!(v["mics"].is_array(), "{v}");
}

fn live_project(h: &Path) -> PathBuf {
    let src = source(h, 20.0);
    let proj = h.join("proj");
    ok_json(
        h,
        &[
            "project",
            "create",
            proj.to_str().unwrap(),
            "--source",
            src.to_str().unwrap(),
            "--name",
            "Live",
            "--json",
        ],
    );
    proj
}

fn journal(proj: &Path, session: &Value) -> Vec<Value> {
    let p = proj
        .join("sessions")
        .join(session.as_str().unwrap())
        .join("journal.jsonl");
    std::fs::read_to_string(p)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn live_record_test_devices() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    // Linux records the virtual ALSA mic (real cpal path); elsewhere the software test mic
    #[cfg(target_os = "linux")]
    let mic = rs_testkit::mic::TestMic::start().unwrap();
    #[cfg(target_os = "linux")]
    let mic_id = "rs_test";
    #[cfg(not(target_os = "linux"))]
    let mic_id = rs_capture::TEST_MIC;
    let proj = live_project(h);
    let p = proj.to_str().unwrap();
    let script = h.join("events.json");
    let s = |x: f64| (x * 1e9) as i64;
    let v = serde_json::json!({"end": s(3.0), "events": [
        {"t": 0, "ev": {"Play": {"src": 0}}},
        {"t": s(1.5), "ev": {"Pause": {"src": s(1.5)}}},
        {"t": s(2.0), "ev": {"Play": {"src": s(5.0)}}}
    ]});
    std::fs::write(&script, v.to_string()).unwrap();
    let args = [
        "session",
        "record",
        p,
        "--live",
        "--duration",
        "3",
        "--camera",
        "test",
        "--mic",
        mic_id,
        "--script",
        script.to_str().unwrap(),
        "--json",
    ];
    let mut cmd = bin(h);
    #[cfg(target_os = "linux")]
    cmd.env("ALSA_CONFIG_PATH", mic.alsa_config());
    let o = cmd.args(args).output().unwrap();
    eprintln!(
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert_eq!(o.status.code(), Some(0));
    let r: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(r["live"], true);
    let d = r["duration_s"].as_f64().unwrap();
    assert!((d - 3.0).abs() <= 0.5, "recorded {d} s");
    assert!(r["camera_frames"].as_u64().unwrap() >= 75, "{r}");

    // the player drove the journal: play, pause, seek to 5 s, play
    let j = journal(&proj, &r["session"]);
    let kinds: Vec<String> = j
        .iter()
        .filter_map(|e| {
            e["ev"]
                .as_object()
                .map(|o| o.keys().next().unwrap().clone())
                .or(e["ev"].as_str().map(String::from))
        })
        .collect();
    assert_eq!(
        kinds.first().map(String::as_str),
        Some("SessionStart"),
        "{kinds:?}"
    );
    assert_eq!(kinds.last().map(String::as_str), Some("Stop"), "{kinds:?}");
    for k in ["Play", "Pause", "Seek"] {
        assert!(kinds.iter().any(|x| x == k), "no {k} in {kinds:?}");
    }
    let seek_to = j.iter().find_map(|e| e["ev"]["Seek"]["to"].as_i64()).unwrap() as f64 / 1e9;
    assert!((seek_to - 5.0).abs() <= 0.1, "seek to {seek_to}");

    ok_json(h, &["render", p, "--json"]);
    let exports = proj.join("exports");
    assert!(exports.join("reaction.mp4").is_file());
    let c = ffprobe(&exports.join("combined.mp4"), &[]);
    assert_eq!(streams(&c, "audio").len(), 3);
}

/// The barcode test camera (`test-barcode`): every camera frame in the reaction export carries its
/// session frame index, so `rs-sync-check` can check sync after a CLI recording (soak test).
#[test]
fn live_record_barcode_camera() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let proj = live_project(h);
    let p = proj.to_str().unwrap();
    let script = h.join("events.json");
    let s = |x: f64| (x * 1e9) as i64;
    let v = serde_json::json!({"end": s(4.0), "events": [
        {"t": 0, "ev": {"Play": {"src": 0}}},
        {"t": s(1.5), "ev": {"Pause": {"src": s(1.5)}}},
        {"t": s(2.5), "ev": {"Play": {"src": s(1.5)}}}
    ]});
    std::fs::write(&script, v.to_string()).unwrap();
    let r = ok_json(
        h,
        &[
            "session",
            "record",
            p,
            "--live",
            "--duration",
            "4",
            "--camera",
            "test-barcode",
            "--mic",
            rs_capture::TEST_MIC,
            "--script",
            script.to_str().unwrap(),
            "--json",
        ],
    );
    assert!(r["camera_frames"].as_u64().unwrap() >= 100, "{r}");
    assert_eq!(r["dropped_frames"], 0, "{r}");
    ok_json(h, &["render", p, "--json"]);
    let reaction = proj.join("exports").join("reaction.mp4");
    let codes =
        rs_testkit::analyze::frame_indices(&reaction, rs_testkit::analyze::Rect::full(640, 360)).unwrap();
    assert!(codes.len() >= 100, "{} readable camera barcodes", codes.len());
    assert!(
        codes.windows(2).all(|w| w[1].1 > w[0].1),
        "camera barcodes not increasing"
    );
}

// SIGINT and the PulseAudio test mic are Linux-only
#[cfg(target_os = "linux")]
#[test]
fn live_record_sigint_stops() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let mic = rs_testkit::mic::TestMic::start().unwrap();
    let proj = live_project(h);
    let p = proj.to_str().unwrap();
    let child = bin(h)
        .env("ALSA_CONFIG_PATH", mic.alsa_config())
        .args([
            "session",
            "record",
            p,
            "--live",
            "--duration",
            "60",
            "--camera",
            "test",
            "--mic",
            "rs_test",
            "--json",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let sessions = proj.join("sessions");
    let t0 = Instant::now();
    let started = || {
        std::fs::read_dir(&sessions)
            .map(|it| {
                it.filter_map(|e| e.ok())
                    .any(|e| e.path().join("journal.jsonl").exists())
            })
            .unwrap_or(false)
    };
    while !started() {
        assert!(t0.elapsed() < Duration::from_secs(20), "recording never started");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_secs(2));
    let st = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(st.success());
    let o = child.wait_with_output().unwrap();
    eprintln!("stderr: {}", String::from_utf8_lossy(&o.stderr));
    // Ctrl-C ends a live recording normally: the session is kept
    assert_eq!(o.status.code(), Some(0));
    let r: Value = serde_json::from_slice(&o.stdout).unwrap();
    let d = r["duration_s"].as_f64().unwrap();
    assert!((1.5..10.0).contains(&d), "recorded {d} s");
    let j = journal(&proj, &r["session"]);
    assert_eq!(j.last().unwrap()["ev"], "Stop");
    // the stopped session is registered and the project is valid
    let v = ok_json(h, &["project", "validate", p, "--json"]);
    assert_eq!(v["valid"], true, "{v}");
    let pj: Value = serde_json::from_slice(&std::fs::read(proj.join("project.json")).unwrap()).unwrap();
    assert!(pj.to_string().contains(r["session"].as_str().unwrap()), "{pj}");
}

#[test]
fn benchmark_small() {
    let tmp = tempfile::tempdir().unwrap();
    let v = ok_json(tmp.path(), &["benchmark", "render", "--minutes", "0.1", "--json"]);
    assert!(v["realtime_factor"].as_f64().unwrap() > 0.0, "{v}");
    if cfg!(target_os = "linux") {
        assert!(v["peak_rss_mib"].as_f64().unwrap() > 0.0, "{v}");
    }
}

/// Review finding I2: `-o` outputs get the same network-path refusal as sources and projects.
#[cfg(windows)]
#[test]
fn network_output_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let proj = live_project(h);
    let p = proj.to_str().unwrap();
    ok_json(
        h,
        &[
            "session",
            "record",
            p,
            "--live",
            "--duration",
            "1",
            "--camera",
            "test",
            "--mic",
            rs_capture::TEST_MIC,
            "--json",
        ],
    );
    let o = run(
        h,
        &[
            "export",
            p,
            "--asset",
            "timeline",
            "-o",
            r"\\server\share\timeline.json",
            "--json",
        ],
    );
    assert_ne!(o.status.code(), Some(0));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains(rs_core::paths::NETWORK_PATH_MESSAGE),
        "stderr: {err}"
    );
}

/// The encoder probe runs on every `diagnostics`/`render`: an encoder that cannot open here (no
/// NVIDIA driver, no render node) is reported in `hw_encoders`, not as FFmpeg noise on stderr.
#[test]
fn encoder_probe_keeps_stderr_quiet() {
    let tmp = tempfile::tempdir().unwrap();
    let o = run(tmp.path(), &["diagnostics", "--json"]);
    assert_eq!(o.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(v["hw_encoders"].as_array().is_some_and(|a| !a.is_empty()));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!err.contains("h264_"), "probe noise on stderr: {err}");
}

// ---- Plan 4 Task 3: subtitle editing ---------------------------------------------------------

/// A project with one simulated 4 s session and a hand-written transcript (no Whisper).
fn project_with_transcript(h: &Path) -> (PathBuf, String) {
    let src = source(h, 6.0);
    let spec = sim_spec(h, 4.0, None);
    let proj = h.join("proj");
    let p = proj.to_str().unwrap();
    ok_json(
        h,
        &[
            "project",
            "create",
            p,
            "--source",
            src.to_str().unwrap(),
            "--name",
            "Subs",
            "--json",
        ],
    );
    let r = ok_json(
        h,
        &[
            "session",
            "record",
            p,
            "--simulate",
            spec.to_str().unwrap(),
            "--json",
        ],
    );
    let sid = r["session"].as_str().unwrap().to_string();
    let t = serde_json::json!({"language": "en", "segments": [
        {"start": 500_000_000i64, "end": 1_500_000_000i64, "text": "first line", "confidence": 0.9, "words": []},
        {"start": 2_000_000_000i64, "end": 3_000_000_000i64, "text": "second line", "confidence": 0.9, "words": []}
    ]});
    std::fs::create_dir_all(proj.join("transcripts")).unwrap();
    std::fs::write(
        proj.join("transcripts").join(format!("{sid}.json")),
        t.to_string(),
    )
    .unwrap();
    (proj, sid)
}

fn set_doc(h: &Path, proj: &Path, doc: &Value) -> Output {
    let f = h.join("doc.json");
    std::fs::write(&f, serde_json::to_vec_pretty(doc).unwrap()).unwrap();
    run(
        h,
        &[
            "subtitles",
            "set",
            proj.to_str().unwrap(),
            f.to_str().unwrap(),
            "--json",
        ],
    )
}

#[test]
fn subtitles_show_set_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let (proj, sid) = project_with_transcript(h);
    let p = proj.to_str().unwrap();
    let mut doc = ok_json(h, &["subtitles", "show", p, "--json"]);
    assert_eq!(doc["cues"].as_array().unwrap().len(), 2, "{doc}");
    assert_eq!(doc["edited"], false);
    doc["cues"][0]["text"] = Value::from("changed text");
    assert_eq!(set_doc(h, &proj, &doc).status.code(), Some(0));
    let back = ok_json(h, &["subtitles", "show", p, "--json"]);
    assert_eq!(back["cues"][0]["text"], "changed text");
    assert_eq!(back["edited"], true);
    assert!(proj.join("subtitles").join(format!("{sid}.cues.json")).is_file());
}

#[test]
fn subtitles_set_rejects_overlap() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let (proj, _) = project_with_transcript(h);
    let mut doc = ok_json(h, &["subtitles", "show", proj.to_str().unwrap(), "--json"]);
    doc["cues"][1]["start"] = doc["cues"][0]["start"].clone();
    let o = set_doc(h, &proj, &doc);
    assert_ne!(o.status.code(), Some(0));
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(all.contains("overlaps"), "{all}");
    // nothing was saved
    let back = ok_json(h, &["subtitles", "show", proj.to_str().unwrap(), "--json"]);
    assert_eq!(back["edited"], false);
}

#[test]
fn subtitles_export_ass() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let (proj, _) = project_with_transcript(h);
    let out = h.join("subs.ass");
    ok_json(
        h,
        &[
            "subtitles",
            "export",
            proj.to_str().unwrap(),
            "--format",
            "ass",
            "-o",
            out.to_str().unwrap(),
            "--json",
        ],
    );
    let a = std::fs::read_to_string(&out).unwrap();
    assert!(a.starts_with("[Script Info]"), "{a}");
    assert!(a.contains("Dialogue: 0,") && a.contains("first line"), "{a}");
}

#[test]
fn export_uses_edited_cues() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let (proj, _) = project_with_transcript(h);
    let p = proj.to_str().unwrap();
    let mut doc = ok_json(h, &["subtitles", "show", p, "--json"]);
    doc["cues"][0]["text"] = Value::from("EDITED TEXT");
    doc["language"] = Value::from("ca");
    assert_eq!(set_doc(h, &proj, &doc).status.code(), Some(0));
    ok_json(
        h,
        &[
            "render",
            p,
            "--preset",
            "ultrafast",
            "--encoder",
            "software",
            "--json",
        ],
    );
    let combined = proj.join("exports/combined.mp4");
    let o = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&combined)
        .args(["-map", "0:s:0", "-f", "srt", "-"])
        .output()
        .unwrap();
    let srt = String::from_utf8_lossy(&o.stdout);
    assert!(srt.contains("EDITED TEXT"), "{srt}");
    assert!(!srt.contains("first line"), "{srt}");
    let s = streams(&ffprobe(&combined, &[]), "subtitle")[0].clone();
    assert_eq!(s["tags"]["language"], "cat", "{s}");
}

// ---- Plan 4 Task 4: duplicate, archive, restore ----------------------------------------------

#[test]
fn project_duplicate_archive_restore_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let (proj, sid) = project_with_transcript(h);
    let p = proj.to_str().unwrap();
    let orig = ok_json(h, &["project", "validate", p, "--json"]);
    assert_eq!(orig["valid"], true, "{orig}");
    let original_id = std::fs::read_to_string(proj.join("project.json")).unwrap();
    let original_id: Value = serde_json::from_str(&original_id).unwrap();

    let copy = h.join("copy");
    let d = ok_json(
        h,
        &[
            "project",
            "duplicate",
            p,
            copy.to_str().unwrap(),
            "--name",
            "Copy",
            "--json",
        ],
    );
    assert_eq!(d["name"], "Copy");
    assert_ne!(d["id"], original_id["id"]);
    assert!(copy.join("sessions").join(&sid).is_dir());

    let zip = h.join("archives").join("subs project.zip");
    let a = ok_json(
        h,
        &[
            "project",
            "archive",
            p,
            "-o",
            zip.to_str().unwrap(),
            "--include-source",
            "--json",
        ],
    );
    assert!(a["files"].as_u64().unwrap() >= 4, "{a}");
    assert_eq!(
        a["bytes"].as_u64().unwrap(),
        std::fs::metadata(&zip).unwrap().len()
    );

    let restored = h.join("restored");
    let r = ok_json(
        h,
        &[
            "project",
            "restore",
            zip.to_str().unwrap(),
            restored.to_str().unwrap(),
            "--json",
        ],
    );
    // the original is in the index, so the restored copy gets a new id
    assert_ne!(r["id"], original_id["id"]);
    let v = ok_json(h, &["project", "validate", restored.to_str().unwrap(), "--json"]);
    assert_eq!(v["valid"], true, "{v}");
    let list = ok_json(h, &["project", "list", "--json"]);
    let ids: Vec<&Value> = list["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["id"])
        .collect();
    for id in [&original_id["id"], &d["id"], &r["id"]] {
        assert!(ids.contains(&id), "{id} not in {list}");
    }
    // restoring into a non-empty folder is refused with exit 3
    let o = run(
        h,
        &[
            "project",
            "restore",
            zip.to_str().unwrap(),
            restored.to_str().unwrap(),
            "--json",
        ],
    );
    assert_eq!(o.status.code(), Some(3));
}

fn model<'a>(v: &'a Value, name: &str) -> &'a Value {
    v["models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == name)
        .unwrap()
}

#[test]
fn models_list_json() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let dir = h.join("models");
    let d = dir.to_str().unwrap();
    let v = ok_json(h, &["models", "list", "--models-dir", d, "--json"]);
    assert_eq!(v["dir"], d);
    let names: Vec<&str> = v["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["tiny", "tiny.en", "base", "base.en", "small", "small.en"]);
    assert!(
        v["models"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["installed"] == false)
    );
    assert!(!dir.exists(), "listing creates nothing");
    // nothing installed: the recommendation is the smallest model, marked as not measured
    let r = ok_json(h, &["models", "recommend", "--models-dir", d, "--json"]);
    assert_eq!(r["recommended"], "tiny", "{r}");
    assert!(model(&r, "tiny")["speed"].is_null() && model(&r, "tiny")["measured"] == false);
    // usage and input errors
    assert_eq!(
        run(h, &["models", "install", "--models-dir", d]).status.code(),
        Some(2)
    );
    assert_eq!(
        run(h, &["models", "install", "tiny", "--recommended"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        run(h, &["models", "remove", "tiny", "--models-dir", d])
            .status
            .code(),
        Some(3)
    );
    assert_eq!(
        run(h, &["models", "install", "nope", "--models-dir", d])
            .status
            .code(),
        Some(3)
    );
    assert_eq!(
        run(h, &["models", "recommend", "--min-speed", "0", "--models-dir", d])
            .status
            .code(),
        Some(3)
    );
}

#[test]
fn models_install_from_recommend_and_remove() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    // the shared cache gets `tiny` once (78 MB download, verified)
    ok_json(h, &["models", "install", "tiny", "--json"]);
    let cache = ok_json(h, &["diagnostics", "--json"])["whisper_models"]["dir"]
        .as_str()
        .unwrap()
        .to_string();
    let dir = h.join("models");
    let d = dir.to_str().unwrap();
    // a file that is not the model is refused and nothing is installed
    let junk = h.join("ggml-base.bin");
    std::fs::write(&junk, b"junk").unwrap();
    let o = run(
        h,
        &[
            "models",
            "install",
            "base",
            "--from",
            junk.to_str().unwrap(),
            "--models-dir",
            d,
            "--json",
        ],
    );
    assert_eq!(o.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&o.stderr).contains("checksum mismatch"));
    assert_eq!(std::fs::read(&junk).unwrap(), b"junk");
    // a folder with only `tiny`: the recommended model is installed from it, offline
    let usb = h.join("usb");
    std::fs::create_dir_all(&usb).unwrap();
    std::fs::copy(Path::new(&cache).join("ggml-tiny.bin"), usb.join("ggml-tiny.bin")).unwrap();
    let r = ok_json(
        h,
        &[
            "models",
            "install",
            "--recommended",
            "--from",
            usb.to_str().unwrap(),
            "--models-dir",
            d,
            "--json",
        ],
    );
    assert_eq!(r["recommended"], "tiny", "{r}");
    assert!(dir.join("ggml-tiny.bin").is_file());
    let t = model(&r, "tiny");
    assert!(t["installed"] == true && t["measured"] == true, "{t}");
    assert!(
        t["speed"].as_f64().unwrap() > 0.2 && t["encode_s"].as_f64().unwrap() > 0.0,
        "{t}"
    );
    for n in ["base", "small"] {
        let m = model(&r, n);
        assert!(m["installed"] == false && m["measured"] == false, "{m}");
        assert!(m["speed"].as_f64().unwrap() < t["speed"].as_f64().unwrap(), "{m}");
        assert!(m["encode_s"].is_null(), "{m}");
    }
    // the measurement is saved and reused; the list shows it
    assert!(dir.join("speed.json").is_file());
    let r2 = ok_json(h, &["models", "recommend", "--models-dir", d, "--json"]);
    assert_eq!(
        model(&r2, "tiny")["speed"],
        t["speed"],
        "the saved measurement is reused"
    );
    let l = ok_json(h, &["models", "list", "--models-dir", d, "--json"]);
    assert_eq!(model(&l, "tiny")["installed"], true);
    assert_eq!(model(&l, "tiny")["speed"], t["speed"]);
    // installing by name again keeps the file
    let i = ok_json(
        h,
        &[
            "models",
            "install",
            "tiny",
            "--from",
            usb.to_str().unwrap(),
            "--models-dir",
            d,
            "--json",
        ],
    );
    assert_eq!(i["installed"][0]["already_installed"], true, "{i}");
    // remove
    let rm = ok_json(h, &["models", "remove", "tiny", "--models-dir", d, "--json"]);
    assert_eq!(rm["removed"][0], "tiny");
    assert!(!dir.join("ggml-tiny.bin").exists());
    assert_eq!(
        run(h, &["models", "remove", "tiny", "--models-dir", d])
            .status
            .code(),
        Some(3)
    );
    // an empty folder has nothing to install
    let empty = h.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let o = run(
        h,
        &[
            "models",
            "install",
            "--recommended",
            "--from",
            empty.to_str().unwrap(),
            "--models-dir",
            d,
        ],
    );
    assert_eq!(o.status.code(), Some(3));
}

#[test]
fn auto_without_models_explains() {
    let tmp = tempfile::tempdir().unwrap();
    let h = tmp.path();
    let src = source(h, 4.0);
    let spec = sim_spec(h, 3.0, None);
    let proj = h.join("proj");
    let p = proj.to_str().unwrap();
    ok_json(
        h,
        &[
            "project",
            "create",
            p,
            "--source",
            src.to_str().unwrap(),
            "--name",
            "A",
            "--json",
        ],
    );
    ok_json(
        h,
        &[
            "session",
            "record",
            p,
            "--simulate",
            spec.to_str().unwrap(),
            "--json",
        ],
    );
    let dir = h.join("models");
    let o = run(
        h,
        &[
            "transcribe",
            p,
            "--model",
            "auto",
            "--models-dir",
            dir.to_str().unwrap(),
            "--json",
        ],
    );
    assert_eq!(o.status.code(), Some(3));
    let e: Value = serde_json::from_slice(&o.stderr).unwrap();
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("models install --recommended"),
        "{e}"
    );
    // a named model that is missing is still the old error
    let o = run(
        h,
        &[
            "transcribe",
            p,
            "--model",
            "tiny",
            "--models-dir",
            dir.to_str().unwrap(),
        ],
    );
    assert_eq!(o.status.code(), Some(3));
}
