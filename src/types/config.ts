// Mirrors the Rust schema in src-tauri/src/config/models.rs exactly
// (snake_case field names are serialized as-is by serde).

export interface GameConfig {
  install_dir: string | null;
}

export interface MemoryConfig {
  max_heap_mb: number;
}

export interface LaunchConfig {
  hide_console: boolean;
  minimize_on_launch: boolean;
}

export interface AppConfig {
  schema_version: number;
  game: GameConfig;
  memory: MemoryConfig;
  launch: LaunchConfig;
}
