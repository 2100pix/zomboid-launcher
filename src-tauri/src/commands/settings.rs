use tauri::State;

use crate::config::{AppConfig, ConfigStore};

#[tauri::command]
pub fn get_app_config(state: State<'_, ConfigStore>) -> Result<AppConfig, String> {
    state.get_config().map_err(|error| error.to_string())
}

#[tauri::command]
pub fn set_memory_allocation(
    state: State<'_, ConfigStore>,
    memory_mb: u32,
) -> Result<AppConfig, String> {
    state
        .set_memory(memory_mb)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn set_launch_settings(
    state: State<'_, ConfigStore>,
    hide_console: bool,
    minimize_on_launch: bool,
) -> Result<AppConfig, String> {
    state
        .set_launch_settings(hide_console, minimize_on_launch)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn reset_app_settings(state: State<'_, ConfigStore>) -> Result<AppConfig, String> {
    state.reset_settings().map_err(|error| error.to_string())
}
