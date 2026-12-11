mod commands;
mod config;
mod installation;
mod launch;
mod process;

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let config_store = config::ConfigStore::load();
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(config_store)
        .manage(launch::LaunchScriptGenerator::default())
        .manage(process::ProcessManager::default())
        .invoke_handler(tauri::generate_handler![
            greet,
            commands::settings::get_app_config,
            commands::settings::set_memory_allocation,
            commands::settings::set_launch_settings,
            commands::settings::reset_app_settings,
            commands::installation::set_game_install_dir,
            commands::installation::validate_game_installation,
            commands::installation::rescan_game_installation,
            commands::launch::generate_launch_script,
            commands::process::launch_game,
            commands::process::get_game_process_status,
            commands::process::get_game_log_path
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
