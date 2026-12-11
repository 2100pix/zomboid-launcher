use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::config::ConfigStore;
use crate::launch::LaunchScriptGenerator;
use crate::process::{LaunchEffects, ProcessInfo, ProcessManager};

#[tauri::command]
pub fn launch_game(
    app: AppHandle,
    state: State<'_, ConfigStore>,
    generator: State<'_, LaunchScriptGenerator>,
    process: State<'_, ProcessManager>,
) -> Result<ProcessInfo, String> {
    // Never trust frontend-cached paths or memory values: always launch from
    // the configuration currently held by Rust.
    let config = state.get_config().map_err(|error| error.to_string())?;
    let app_dir = state
        .config_dir()
        .ok_or_else(|| "Configuration directory is unavailable.".to_string())?;

    let emit_app = app.clone();
    let emit_log = Arc::new(move |payload| {
        let _ = emit_app.emit("game-log", payload);
    });
    let status_app = app.clone();
    let emit_status = Arc::new(move |info| {
        let _ = status_app.emit("game-process-status", info);
    });
    let minimize_app = app.clone();
    let minimize_window = Arc::new(move || -> Result<(), String> {
        let window = minimize_app
            .get_webview_window("main")
            .ok_or_else(|| "Main window not found.".to_string())?;
        window.minimize().map_err(|error| error.to_string())
    });
    let restore_app = app.clone();
    let restore_window = Arc::new(move || {
        if let Some(window) = restore_app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
    });

    let effects = LaunchEffects {
        app_dir,
        emit_log,
        emit_status,
        minimize_window,
        restore_window,
    };
    process.launch(&config, &generator, &effects)
}

#[tauri::command]
pub fn get_game_process_status(
    process: State<'_, ProcessManager>,
) -> Result<ProcessInfo, String> {
    Ok(process.status())
}

#[tauri::command]
pub fn get_game_log_path(
    process: State<'_, ProcessManager>,
) -> Result<Option<String>, String> {
    Ok(process.log_path())
}
