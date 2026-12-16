//! ReactionStudio desktop app.
#[cfg(feature = "selftest")]
mod selftest;
pub mod stage;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Manager;

/// Set once the web UI has loaded and can call into Rust.
#[derive(Default)]
struct UiReady(Arc<AtomicBool>);

#[tauri::command]
fn ui_ready(state: tauri::State<'_, UiReady>) {
    state.0.store(true, Ordering::Relaxed);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(UiReady::default())
        .invoke_handler(tauri::generate_handler![ui_ready])
        .setup(|app| {
            let win = app.get_webview_window("main").ok_or("main window missing")?;
            let stage = stage::Stage::attach(&win)?;
            #[cfg(feature = "selftest")]
            if let Some(out) = std::env::var_os("RS_STAGE_SELFTEST") {
                let ready = app.state::<UiReady>().0.clone();
                selftest::start(app.handle().clone(), stage.clone(), ready, out.into());
            }
            app.manage(stage);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
