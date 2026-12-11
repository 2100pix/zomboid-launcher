use serde::{Deserialize, Serialize};
use std::fmt;

pub const CURRENT_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_MAX_HEAP_MB: u32 = 5072;

/// Configuration persisted at `%LOCALAPPDATA%\ZomboidLauncher\config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    pub schema_version: u32,
    pub game: GameConfig,
    pub memory: MemoryConfig,
    pub launch: LaunchConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            game: GameConfig::default(),
            memory: MemoryConfig::default(),
            launch: LaunchConfig::default(),
        }
    }
}

impl AppConfig {
    /// Validate cross-field rules that deserialization alone cannot enforce.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.schema_version != CURRENT_SCHEMA_VERSION {
            return Err(ConfigError::UnsupportedSchemaVersion {
                found: self.schema_version,
                expected: CURRENT_SCHEMA_VERSION,
            });
        }
        self.memory.validate()
    }

    /// Reset memory and launch settings to defaults, preserving the game
    /// installation directory.
    pub fn reset_preserving_install_dir(&self) -> AppConfig {
        AppConfig {
            game: self.game.clone(),
            ..AppConfig::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameConfig {
    pub install_dir: Option<String>,
}

impl Default for GameConfig {
    fn default() -> Self {
        Self { install_dir: None }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryConfig {
    pub max_heap_mb: u32,
}

impl Default for MemoryConfig {
    fn default() -> Self {
        Self {
            max_heap_mb: DEFAULT_MAX_HEAP_MB,
        }
    }
}

impl MemoryConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.max_heap_mb == 0 {
            return Err(ConfigError::InvalidMemory(
                "Memory must be greater than 0 MB.".to_string(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchConfig {
    pub hide_console: bool,
    pub minimize_on_launch: bool,
}

impl Default for LaunchConfig {
    fn default() -> Self {
        Self {
            hide_console: true,
            minimize_on_launch: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    InvalidMemory(String),
    UnsupportedSchemaVersion { found: u32, expected: u32 },
    DirectoryUnavailable(String),
    Parse(String),
    Serialize(String),
    Io(String),
    NotLoaded(String),
    LockPoisoned,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::InvalidMemory(message) => write!(f, "{message}"),
            ConfigError::UnsupportedSchemaVersion { found, expected } => write!(
                f,
                "Unsupported configuration schema version {found}; expected {expected}. \
                 The existing configuration file was preserved unchanged."
            ),
            ConfigError::DirectoryUnavailable(message) => write!(f, "{message}"),
            ConfigError::Parse(message) => write!(f, "{message}"),
            ConfigError::Serialize(message) => write!(f, "{message}"),
            ConfigError::Io(message) => write!(f, "{message}"),
            ConfigError::NotLoaded(message) => write!(f, "{message}"),
            ConfigError::LockPoisoned => {
                write!(f, "Configuration state is unavailable. Please restart the launcher.")
            }
        }
    }
}

impl std::error::Error for ConfigError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_configuration_values() {
        let config = AppConfig::default();
        assert_eq!(config.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(config.game.install_dir, None);
        assert_eq!(config.memory.max_heap_mb, DEFAULT_MAX_HEAP_MB);
        assert!(config.launch.hide_console);
        assert!(config.launch.minimize_on_launch);
    }

    #[test]
    fn serialization_matches_expected_schema() {
        let value = serde_json::to_value(AppConfig::default()).expect("serialize");
        assert_eq!(value["schema_version"], 1);
        assert!(value["game"]["install_dir"].is_null());
        assert_eq!(value["memory"]["max_heap_mb"], 5072);
        assert_eq!(value["launch"]["hide_console"], true);
        assert_eq!(value["launch"]["minimize_on_launch"], true);
    }

    #[test]
    fn deserialization_round_trip() {
        let json = r#"{
            "schema_version": 1,
            "game": { "install_dir": "C:\\Games\\ProjectZomboid" },
            "memory": { "max_heap_mb": 8192 },
            "launch": { "hide_console": false, "minimize_on_launch": false }
        }"#;
        let config: AppConfig = serde_json::from_str(json).expect("deserialize");
        assert_eq!(config.game.install_dir.as_deref(), Some(r"C:\Games\ProjectZomboid"));
        assert_eq!(config.memory.max_heap_mb, 8192);
        assert!(!config.launch.hide_console);
        assert!(!config.launch.minimize_on_launch);
        assert!(config.validate().is_ok());
    }

    #[test]
    fn zero_memory_is_invalid() {
        let config = AppConfig {
            memory: MemoryConfig { max_heap_mb: 0 },
            ..AppConfig::default()
        };
        assert!(matches!(
            config.validate(),
            Err(ConfigError::InvalidMemory(_))
        ));
    }

    #[test]
    fn negative_memory_is_rejected_by_deserialization() {
        let json = r#"{
            "schema_version": 1,
            "game": { "install_dir": null },
            "memory": { "max_heap_mb": -5 },
            "launch": { "hide_console": true, "minimize_on_launch": true }
        }"#;
        assert!(serde_json::from_str::<AppConfig>(json).is_err());
    }

    #[test]
    fn fractional_memory_is_rejected_by_deserialization() {
        let json = r#"{
            "schema_version": 1,
            "game": { "install_dir": null },
            "memory": { "max_heap_mb": 4096.5 },
            "launch": { "hide_console": true, "minimize_on_launch": true }
        }"#;
        assert!(serde_json::from_str::<AppConfig>(json).is_err());
    }

    #[test]
    fn unsupported_schema_version_is_rejected() {
        let config = AppConfig {
            schema_version: 99,
            ..AppConfig::default()
        };
        assert!(matches!(
            config.validate(),
            Err(ConfigError::UnsupportedSchemaVersion { found: 99, expected: 1 })
        ));
    }

    #[test]
    fn reset_preserves_install_dir() {
        let config = AppConfig {
            game: GameConfig {
                install_dir: Some(r"C:\Games\ProjectZomboid".to_string()),
            },
            memory: MemoryConfig { max_heap_mb: 8192 },
            launch: LaunchConfig {
                hide_console: false,
                minimize_on_launch: false,
            },
            ..AppConfig::default()
        };
        let reset = config.reset_preserving_install_dir();
        assert_eq!(reset.game.install_dir, config.game.install_dir);
        assert_eq!(reset.memory.max_heap_mb, DEFAULT_MAX_HEAP_MB);
        assert!(reset.launch.hide_console);
        assert!(reset.launch.minimize_on_launch);
    }
}
