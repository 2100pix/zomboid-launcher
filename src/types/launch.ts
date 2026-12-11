// Mirrors src-tauri/src/launch/models.rs (LaunchScriptInfo).
export interface LaunchScriptInfo {
  generated: boolean;
  script_path: string;
  install_dir: string;
  max_heap_mb: number;
}
