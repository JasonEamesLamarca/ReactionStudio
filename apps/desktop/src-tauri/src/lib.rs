//! ReactionStudio desktop app.
pub mod applog;
pub mod commands;
pub mod jobs;
pub mod menu;
#[cfg(feature = "selftest")]
mod selftest;
pub mod stage;
pub mod state;

use commands::export::ExportKind;
use commands::player::PlayerCmd;
use commands::record::{DeviceArgs, RecordArgs};
use commands::settings::Settings;
use commands::{devices, export, mixpreview, models, player, project, record, settings, subtitles};
use rs_export::ExportSettings;
use state::{ApiResult, AppConfig, AppState, AudioFactory, EventSink};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Emitter, Manager, State};

/// Set once the web UI has loaded and can call into Rust.
#[derive(Default)]
struct UiReady(Arc<AtomicBool>);

#[tauri::command]
fn ui_ready(state: tauri::State<'_, UiReady>) {
    state.0.store(true, Ordering::Relaxed);
}

/// Show or hide the video stage (the UI hides it without a project and while a dialog is open).
#[tauri::command]
fn stage_show(stage: tauri::State<'_, stage::Stage>, visible: bool) {
    stage.visible.store(visible, Ordering::Relaxed);
}

/// The height (CSS pixels) the webview needs under the stage: the control bar and the open
/// drawer (Layout A). The stage takes the rest of the window, at least `geometry::MIN_STAGE`.
#[tauri::command]
fn stage_panel(window: tauri::WebviewWindow, stage: tauri::State<'_, stage::Stage>, height: f64) {
    let scale = window.scale_factor().unwrap_or(1.0);
    stage
        .scale_milli
        .store((scale * 1000.0).round() as i32, Ordering::Relaxed);
    stage
        .panel_css
        .store(height.max(0.0).ceil() as i32, Ordering::Relaxed);
}

/// New menu labels (the UI's language) and enabled / checked states.
#[tauri::command]
fn menu_update(menu: tauri::State<'_, menu::AppMenu<tauri::Wry>>, update: menu::MenuUpdate) -> ApiResult<()> {
    menu.update(&update)
}

/// Events go to every window of the app.
struct TauriEvents(tauri::AppHandle);

impl EventSink for TauriEvents {
    fn emit(&self, name: &str, payload: serde_json::Value) {
        // a closed window cannot receive events; nothing else to do with the error
        let _ = self.0.emit(name, payload);
    }
}

/// The system's default output, or silence (with the picture still playing) when there is no
/// usable output device.
fn system_audio() -> AudioFactory {
    Arc::new(|clock| match rs_player::CpalOutput::open_default() {
        Ok(o) => Ok(Box::new(o) as Box<dyn rs_player::AudioOutput>),
        Err(_) => {
            Ok(Box::new(rs_player::NullOutput::new(48_000, 2, clock)) as Box<dyn rs_player::AudioOutput>)
        }
    })
}

// Tauri commands: thin wrappers, run off the UI thread (`async`).
macro_rules! commands {
    ($( $name:ident ( $( $arg:ident : $ty:ty ),* ) -> $ret:ty = $path:path ;)*) => {
        $(
            #[tauri::command(async)]
            fn $name(st: State<'_, AppState> $(, $arg: $ty)*) -> ApiResult<$ret> {
                state::logged(&st, stringify!($name), $path(&st $(, $arg)*))
            }
        )*
    };
}

commands! {
    project_list() -> Vec<project::ProjectEntry> = project::project_list;
    project_create(source_path: PathBuf, name: String) -> project::ProjectDto = project::project_create;
    project_open(path: PathBuf) -> project::ProjectDto = project::project_open;
    project_last() -> Option<PathBuf> = project::project_last;
    project_close() -> () = project::project_close;
    project_duplicate(path: PathBuf, name: String) -> Vec<project::ProjectEntry> = project::project_duplicate;
    project_archive(path: PathBuf, out: PathBuf, include_source: bool) -> project::ArchiveDto = project::project_archive;
    project_restore(zip: PathBuf) -> Vec<project::ProjectEntry> = project::project_restore;
    project_settings_set(export: ExportSettings) -> project::ProjectDto = project::project_settings_set;
    mix_preview(session: String, at_ms: f64, part: mixpreview::PreviewPart) -> mixpreview::MixPreviewDto = mixpreview::mix_preview;
    mix_preview_stop() -> () = mixpreview::mix_preview_stop;
    media_inspect(path: PathBuf) -> project::MediaInfoDto = project::media_inspect;
    player_open(project: PathBuf) -> player::PlayerInfo = player::player_open;
    player_cmd(cmd: PlayerCmd) -> player::PlayerStateDto = player::player_cmd;
    player_state() -> player::PlayerStateDto = player::player_state;
    devices_list() -> devices::DevicesDto = devices::devices_list;
    encoders_list() -> Vec<rs_media::hwenc::EncoderInfo> = export::encoders_list;
    preview_start(args: DeviceArgs) -> () = record::preview_start;
    preview_stop() -> () = record::preview_stop;
    record_start(args: RecordArgs) -> String = record::record_start;
    record_pause() -> () = record::record_pause;
    record_resume() -> () = record::record_resume;
    record_stop() -> String = record::record_stop;
    record_cancel() -> () = record::record_cancel;
    export_start(kind: ExportKind, session: String, out_dir: PathBuf, subtitles: Option<bool>) -> String = export::export_start;
    transcribe_start(session: String, model: String, language: String) -> String = export::transcribe_start;
    job_cancel(id: String) -> () = export::job_cancel;
    subtitles_get(session: String) -> rs_subtitles::CueDoc = subtitles::subtitles_get;
    subtitles_edit(session: String, op: rs_subtitles::EditOp) -> rs_subtitles::CueDoc = subtitles::subtitles_edit;
    subtitles_style_set(session: String, style: rs_subtitles::style::SubtitleStyle) -> rs_subtitles::CueDoc = subtitles::subtitles_style_set;
    settings_get() -> Settings = settings::settings_get;
    settings_set(settings: Settings) -> Settings = settings::settings_set;
    app_log_path() -> PathBuf = settings::app_log_path;
    models_status() -> models::ModelsStatus = models::models_status;
    models_measure() -> String = models::models_measure;
    model_install(name: String) -> String = models::model_install;
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(UiReady::default())
        .invoke_handler(tauri::generate_handler![
            ui_ready,
            stage_show,
            stage_panel,
            menu_update,
            project_list,
            project_create,
            project_open,
            project_last,
            project_close,
            project_duplicate,
            project_archive,
            project_restore,
            project_settings_set,
            mix_preview,
            mix_preview_stop,
            media_inspect,
            player_open,
            player_cmd,
            player_state,
            devices_list,
            encoders_list,
            preview_start,
            preview_stop,
            record_start,
            record_pause,
            record_resume,
            record_stop,
            record_cancel,
            export_start,
            transcribe_start,
            job_cancel,
            subtitles_get,
            subtitles_edit,
            subtitles_style_set,
            settings_get,
            settings_set,
            models_status,
            models_measure,
            model_install,
            app_log_path
        ])
        .setup(|app| {
            let win = app.get_webview_window("main").ok_or("main window missing")?;
            // the menu bar goes in before the stage, which is packed below it (ADR-0010)
            let (bar, app_menu) = menu::build(app.handle())?;
            win.set_menu(bar)?;
            app.manage(app_menu);
            menu::forward_clicks(app.handle());
            let stage = stage::Stage::attach(&win)?;
            #[cfg(feature = "selftest")]
            if let Some(out) = std::env::var_os("RS_STAGE_SELFTEST") {
                let ready = app.state::<UiReady>().0.clone();
                selftest::start(app.handle().clone(), stage.clone(), ready, out.into());
            }
            let paths = app.path();
            // the CLI's project index, so projects made there show up here
            let data_dir = rs_project::store::Index::default_path()?
                .parent()
                .map(PathBuf::from)
                .ok_or("no data directory")?;
            let projects_dir = paths
                .video_dir()
                .or_else(|_| paths.home_dir())?
                .join("ReactionStudio");
            let st = AppState::new(AppConfig {
                config_dir: paths.app_config_dir()?,
                data_dir,
                projects_dir,
                events: Arc::new(TauriEvents(app.handle().clone())),
                audio: system_audio(),
                stage: stage.slot(),
                // end-to-end tests only; adds the test pattern, never replaces real devices
                test_devices: std::env::var_os("RS_TEST_DEVICES").is_some_and(|v| v == "1"),
            })?;
            app.manage(st);
            app.manage(stage);
            Ok(())
        })
        .on_window_event(|window, event| {
            // closing the window while recording stops and saves the session first (it blocks
            // until the files are closed)
            if let tauri::WindowEvent::CloseRequested { .. } = event
                && let Some(st) = window.try_state::<AppState>()
            {
                commands::record::stop_for_exit(&st);
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
