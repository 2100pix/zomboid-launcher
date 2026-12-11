use tauri::State;

use crate::config::ConfigStore;
use crate::launch::{LaunchScriptGenerator, LaunchScriptInfo};

#[tauri::command]
pub fn generate_launch_script(
    state: State<'_, ConfigStore>,
    generator: State<'_, LaunchScriptGenerator>,
) -> Result<LaunchScriptInfo, String> {
    // Always read the current persisted configuration from Rust state.
    let config = state.get_config().map_err(|error| error.to_string())?;
    generator
        .generate(&config)
        .map_err(|error| error.to_string())
}
