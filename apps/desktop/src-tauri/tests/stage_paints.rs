//! Spike (Plan 2 Task 0): Rust paints frames on a native GTK drawing area next to the webview.
//! Needs an X display: `xvfb-run -a cargo test -p rs-app --features selftest,tauri/custom-protocol
//! --test stage_paints -- --ignored` after `npm run build` in apps/desktop.
use std::process::Command;
use std::time::Duration;

#[test]
#[ignore = "needs an X display and the built frontend"]
fn stage_paints() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("stage-selftest.json");
    let mut child = Command::new(env!("CARGO_BIN_EXE_reactionstudio-app"))
        .env("RS_STAGE_SELFTEST", &out)
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if std::time::Instant::now() > deadline {
            child.kill().ok();
            panic!("app did not exit within 60 s");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(status.success(), "app exit: {status:?}");
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    eprintln!("selftest: {v}");
    assert!(v["painted"].as_u64().unwrap() >= 150, "painted {v}");
    assert_eq!(v["webview_visible"], serde_json::Value::Bool(true), "{v}");
    assert!(v["area_height"].as_i64().unwrap() > 100, "{v}");
    // centre pixel of the area read back from the screen is a colour bar, not black
    let c: Vec<u64> = v["center_rgb"]
        .as_array()
        .expect("center_rgb")
        .iter()
        .map(|x| x.as_u64().unwrap())
        .collect();
    assert!(c.iter().any(|&x| x > 200), "centre pixel {c:?}");
    // where the stage moves the webview itself (Windows), the webview starts below the stage
    if let Some(y) = v["webview_y"].as_i64() {
        assert!(
            y >= v["area_height"].as_i64().unwrap(),
            "webview overlaps the stage: {v}"
        );
        // after a window resize the layout follows: a new stage height, the webview still below
        let rh = v["resized_area_height"].as_i64().unwrap();
        assert!(
            rh > 0 && rh != v["area_height"].as_i64().unwrap(),
            "stage not laid out again: {v}"
        );
        let ry = v["resized_webview_y"]
            .as_i64()
            .expect("webview measured after the resize");
        assert!(ry >= rh, "webview overlaps the stage after a resize: {v}");
    }
    // Layout A: with the webview asking for 120 CSS px (the slim bar), the stage takes the rest
    // of the window: more than the half it gets before the page reports a height
    let ph = v["panel_area_height"].as_i64().expect("panel_area_height");
    let half = v["resized_area_height"].as_i64().unwrap();
    assert!(
        ph > half,
        "the stage did not grow when the page asked for 120 px: {v}"
    );
    if let Some(py) = v["panel_webview_y"].as_i64() {
        assert!(py >= ph, "webview overlaps the stage in Layout A: {v}");
    }
}
