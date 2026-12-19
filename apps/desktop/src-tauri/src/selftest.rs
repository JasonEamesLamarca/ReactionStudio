//! Stage selftest (feature `selftest`): pushes moving colour bars at 60 Hz for 3 s, then writes a JSON
//! report to the path in `RS_STAGE_SELFTEST` and exits. Used by tests/stage_paints.rs.
use crate::stage::Stage;
use rs_core::time::Ns;
use rs_media::slot::BgraFrame;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const BARS: [[u8; 3]; 7] = [
    [255, 255, 255],
    [255, 255, 0],
    [0, 255, 255],
    [0, 255, 0],
    [255, 0, 255],
    [255, 0, 0],
    [0, 0, 255],
];

fn bars(w: u32, h: u32, shift: u32, pts: Ns) -> BgraFrame {
    let mut f = BgraFrame::new(w, h, pts);
    for y in 0..h as usize {
        for x in 0..w as usize {
            let [r, g, b] = BARS[((x as u32 + shift) * 7 / w) as usize % 7];
            let o = y * f.stride + x * 4;
            f.data[o..o + 4].copy_from_slice(&[b, g, r, 255]);
        }
    }
    f
}

pub fn start(app: AppHandle, stage: Stage, ui_ready: Arc<AtomicBool>, out: std::path::PathBuf) {
    std::thread::spawn(move || {
        let t_launch = Instant::now();
        let slot = stage.slot();
        // Pre-render the frames so the producer runs at 60 Hz even in debug builds.
        let frames: Vec<BgraFrame> = (0..16).map(|k| bars(640, 360, k * 40, Ns::ZERO)).collect();
        let period = Duration::from_micros(16_667);
        // The UI shows the stage only in Studio with a project open (stage_show); the selftest
        // stands in for that user, so it keeps the stage shown while it pushes frames.
        let show = || stage.visible.store(true, Ordering::Relaxed);
        // Wait until the window is up and has painted once (startup time is reported, not counted).
        while stage.painted.load(Ordering::Relaxed) == 0 {
            if t_launch.elapsed() > Duration::from_secs(20) {
                break;
            }
            show();
            slot.put(frames[0].clone());
            std::thread::sleep(period);
        }
        let first_ms = t_launch.elapsed().as_millis() as u64;
        let painted0 = stage.painted.load(Ordering::Relaxed);
        // Measure: 3 s at 60 Hz, paced on absolute deadlines.
        let t0 = Instant::now();
        let mut i = 0u32;
        while t0.elapsed() < Duration::from_secs(3) {
            let mut f = frames[i as usize % frames.len()].clone();
            f.pts = Ns(i as i64 * 16_666_667);
            show();
            slot.put(f);
            i += 1;
            if let Some(d) = (t0 + period * i).checked_duration_since(Instant::now()) {
                std::thread::sleep(d);
            }
        }
        std::thread::sleep(Duration::from_millis(600));
        let area_height = stage.area_height.load(Ordering::Relaxed);
        let webview_y = *stage.webview_y.lock().unwrap();
        // Resize the window (review finding I1): the stage and the webview must be laid out again,
        // the webview still below the stage. The measurements are taken afresh.
        *stage.webview_y.lock().unwrap() = None;
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.set_size(tauri::LogicalSize::new(900.0, 640.0));
        }
        std::thread::sleep(Duration::from_millis(1500));
        let resized_area_height = stage.area_height.load(Ordering::Relaxed);
        let resized_webview_y = *stage.webview_y.lock().unwrap();
        // Layout A: the page asks for a 120 CSS px bar (stage_panel); the stage takes the rest
        *stage.webview_y.lock().unwrap() = None;
        let scale = app
            .get_webview_window("main")
            .and_then(|w| w.scale_factor().ok())
            .unwrap_or(1.0);
        stage
            .scale_milli
            .store((scale * 1000.0).round() as i32, Ordering::Relaxed);
        stage.panel_css.store(120, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(1500));
        let report = serde_json::json!({
            "pushed": i,
            "painted": stage.painted.load(Ordering::Relaxed) - painted0,
            "first_ms": first_ms,
            "webview_visible": ui_ready.load(Ordering::Relaxed),
            "area_height": area_height,
            "center_rgb": *stage.center_rgb.lock().unwrap(),
            "webview_y": webview_y,
            "resized_area_height": resized_area_height,
            "resized_webview_y": resized_webview_y,
            "panel_area_height": stage.area_height.load(Ordering::Relaxed),
            "panel_webview_y": *stage.webview_y.lock().unwrap(),
        });
        std::fs::write(&out, report.to_string()).expect("write selftest report");
        app.exit(0);
    });
}
