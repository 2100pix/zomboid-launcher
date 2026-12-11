use tauri::State;

use crate::config::{AppConfig, ConfigStore};
use crate::installation::validator;
use crate::installation::InstallationReport;

fn run_validation(state: &ConfigStore) -> Result<InstallationReport, String> {
    let config = state.get_config().map_err(|error| error.to_string())?;
    Ok(validator::validate_installation(
        config.game.install_dir.as_deref(),
    ))
}

#[tauri::command]
pub fn set_game_install_dir(
    state: State<'_, ConfigStore>,
    install_dir: String,
) -> Result<AppConfig, String> {
    // The folder must exist and be a directory, but need not contain Project
    // Zomboid yet — incomplete folders are saved so their validation report
    // can explain what is missing.
    let normalized = validator::normalize_and_check_existing_dir(&install_dir)
        .map_err(|error| error.to_string())?;
    state
        .set_install_dir(normalized.to_string_lossy().into_owned())
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn validate_game_installation(
    state: State<'_, ConfigStore>,
) -> Result<InstallationReport, String> {
    run_validation(&state)
}

#[tauri::command]
pub fn rescan_game_installation(
    state: State<'_, ConfigStore>,
) -> Result<InstallationReport, String> {
    run_validation(&state)
}
