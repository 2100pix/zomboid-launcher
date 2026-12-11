use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use super::models::{AppConfig, ConfigError};

const APP_DIR_NAME: &str = "ZomboidLauncher";
const CONFIG_FILE_NAME: &str = "config.json";
const TEMP_FILE_NAME: &str = "config.json.tmp";

struct ConfigState {
    config: Option<AppConfig>,
    load_error: Option<String>,
}

/// Managed configuration state. Rust is the source of truth: the in-memory
/// copy is only updated after a candidate configuration has been persisted
/// successfully, and all updates are serialized behind a single mutex so
/// concurrent writes cannot overwrite newer settings.
pub struct ConfigStore {
    path: Option<PathBuf>,
    state: Mutex<ConfigState>,
}

impl ConfigStore {
    /// Resolve `%LOCALAPPDATA%\ZomboidLauncher`, create it if needed, then
    /// load `config.json` (creating a default file on first launch).
    ///
    /// On failure the returned store keeps the (possibly unresolved) path and
    /// the error message, and every command returns that error instead of
    /// touching the file — an existing malformed file is never overwritten.
    pub fn load() -> Self {
        let dir = match resolve_config_dir() {
            Ok(dir) => dir,
            Err(error) => {
                eprintln!("Failed to load configuration: {error}");
                return Self::failed(None, error);
            }
        };
        let path = dir.join(CONFIG_FILE_NAME);
        if let Err(error) = fs::create_dir_all(&dir) {
            let error = ConfigError::Io(format!(
                "Failed to create configuration directory {}: {error}",
                dir.display()
            ));
            eprintln!("Failed to load configuration: {error}");
            return Self::failed(Some(path), error);
        }
        match load_from_path(&path) {
            Ok(config) => Self {
                path: Some(path),
                state: Mutex::new(ConfigState {
                    config: Some(config),
                    load_error: None,
                }),
            },
            Err(error) => {
                eprintln!("Failed to load configuration: {error}");
                Self::failed(Some(path), error)
            }
        }
    }

    fn failed(path: Option<PathBuf>, error: ConfigError) -> Self {
        Self {
            path,
            state: Mutex::new(ConfigState {
                config: None,
                load_error: Some(error.to_string()),
            }),
        }
    }

    pub fn config_dir(&self) -> Option<PathBuf> {
        self.path
            .as_ref()
            .and_then(|path| path.parent().map(Path::to_path_buf))
    }

    pub fn get_config(&self) -> Result<AppConfig, ConfigError> {
        let state = self.lock_state()?;
        match &state.config {
            Some(config) => Ok(config.clone()),
            None => Err(self.not_loaded_error(&state)),
        }
    }

    pub fn set_memory(&self, max_heap_mb: u32) -> Result<AppConfig, ConfigError> {
        self.update(|config| {
            config.memory.max_heap_mb = max_heap_mb;
            Ok(())
        })
    }

    pub fn set_install_dir(&self, install_dir: String) -> Result<AppConfig, ConfigError> {
        self.update(|config| {
            config.game.install_dir = Some(install_dir);
            Ok(())
        })
    }

    pub fn set_launch_settings(
        &self,
        hide_console: bool,
        minimize_on_launch: bool,
    ) -> Result<AppConfig, ConfigError> {
        self.update(|config| {
            config.launch.hide_console = hide_console;
            config.launch.minimize_on_launch = minimize_on_launch;
            Ok(())
        })
    }

    pub fn reset_settings(&self) -> Result<AppConfig, ConfigError> {
        self.update(|config| {
            *config = config.reset_preserving_install_dir();
            Ok(())
        })
    }

    fn update<F>(&self, mutate: F) -> Result<AppConfig, ConfigError>
    where
        F: FnOnce(&mut AppConfig) -> Result<(), ConfigError>,
    {
        // Hold the lock across validation, persistence, and the in-memory
        // commit so writes are serialized and state never diverges from disk.
        let mut state = self.lock_state()?;
        let current = match &state.config {
            Some(config) => config.clone(),
            None => return Err(self.not_loaded_error(&state)),
        };
        let mut candidate = current;
        mutate(&mut candidate)?;
        candidate.validate()?;
        let path = self.path.as_ref().ok_or_else(|| {
            ConfigError::DirectoryUnavailable(
                "Configuration directory is unavailable; settings cannot be saved.".to_string(),
            )
        })?;
        persist_to(path, &candidate)?;
        state.config = Some(candidate.clone());
        Ok(candidate)
    }

    fn lock_state(&self) -> Result<MutexGuard<'_, ConfigState>, ConfigError> {
        self.state.lock().map_err(|_| ConfigError::LockPoisoned)
    }

    fn not_loaded_error(&self, state: &ConfigState) -> ConfigError {
        match &state.load_error {
            Some(message) => ConfigError::NotLoaded(message.clone()),
            None => ConfigError::NotLoaded(
                "Configuration has not been loaded yet. Please restart the launcher.".to_string(),
            ),
        }
    }
}

pub(crate) fn resolve_config_dir() -> Result<PathBuf, ConfigError> {
    resolve_config_dir_from(std::env::var_os("LOCALAPPDATA").as_deref())
}

fn resolve_config_dir_from(local_app_data: Option<&OsStr>) -> Result<PathBuf, ConfigError> {
    match local_app_data {
        Some(value) if !value.is_empty() => Ok(PathBuf::from(value).join(APP_DIR_NAME)),
        _ => Err(ConfigError::DirectoryUnavailable(
            "The LOCALAPPDATA environment variable is not set, so the configuration \
             directory cannot be located."
                .to_string(),
        )),
    }
}

/// Load a configuration file, initializing (and persisting) defaults when the
/// file does not exist yet. An existing file is only read and validated —
/// never overwritten on failure.
fn load_from_path(path: &Path) -> Result<AppConfig, ConfigError> {
    if !path.exists() {
        let config = AppConfig::default();
        persist_to(path, &config)?;
        return Ok(config);
    }
    let content = fs::read_to_string(path).map_err(|error| {
        ConfigError::Io(format!(
            "Failed to read configuration file {}: {error}",
            path.display()
        ))
    })?;
    let config: AppConfig = serde_json::from_str(&content).map_err(|error| {
        ConfigError::Parse(format!(
            "Configuration file {} contains invalid JSON and was preserved unchanged: {error}",
            path.display()
        ))
    })?;
    config.validate()?;
    Ok(config)
}

/// Atomically persist a configuration: write a temporary file in the same
/// directory, flush it to disk, then replace `config.json`.
fn persist_to(path: &Path, config: &AppConfig) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|error| {
                ConfigError::Io(format!(
                    "Failed to create configuration directory {}: {error}",
                    parent.display()
                ))
            })?;
        }
    }
    let mut content = serde_json::to_string_pretty(config)
        .map_err(|error| ConfigError::Serialize(format!("Failed to serialize configuration: {error}")))?;
    content.push('\n');
    let temp_path = path.with_file_name(TEMP_FILE_NAME);
    {
        let mut file = File::create(&temp_path).map_err(|error| {
            ConfigError::Io(format!(
                "Failed to write configuration file {}: {error}",
                temp_path.display()
            ))
        })?;
        file.write_all(content.as_bytes()).map_err(|error| {
            ConfigError::Io(format!(
                "Failed to write configuration file {}: {error}",
                temp_path.display()
            ))
        })?;
        file.sync_all().map_err(|error| {
            ConfigError::Io(format!(
                "Failed to write configuration file {}: {error}",
                temp_path.display()
            ))
        })?;
    }
    fs::rename(&temp_path, path).map_err(|error| {
        let _ = fs::remove_file(&temp_path);
        ConfigError::Io(format!(
            "Failed to replace configuration file {}: {error}",
            path.display()
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn test_dir(name: &str) -> PathBuf {
        let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!(
            "zomboid-launcher-config-test-{}-{unique}-{name}",
            std::process::id()
        ))
    }

    fn store_at(path: &Path) -> ConfigStore {
        ConfigStore {
            path: Some(path.to_path_buf()),
            state: Mutex::new(ConfigState {
                config: Some(load_from_path(path).expect("load test config")),
                load_error: None,
            }),
        }
    }

    fn cleanup(dir: &Path) {
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn resolve_dir_appends_app_name() {
        let base = PathBuf::from("localappdata-base");
        let resolved = resolve_config_dir_from(Some(base.as_os_str())).expect("resolve");
        assert_eq!(resolved, base.join(APP_DIR_NAME));
    }

    #[test]
    fn resolve_dir_requires_localappdata() {
        assert!(resolve_config_dir_from(None).is_err());
        assert!(resolve_config_dir_from(Some(OsStr::new(""))).is_err());
    }

    #[test]
    fn missing_file_creates_default_config() {
        let dir = test_dir("missing");
        let path = dir.join(CONFIG_FILE_NAME);
        let config = load_from_path(&path).expect("defaults");
        assert_eq!(config, AppConfig::default());
        assert!(path.exists());
        let reloaded = load_from_path(&path).expect("reload");
        assert_eq!(reloaded, config);
        cleanup(&dir);
    }

    #[test]
    fn existing_file_loads_values() {
        let dir = test_dir("existing");
        let path = dir.join(CONFIG_FILE_NAME);
        let expected = AppConfig {
            game: super::super::models::GameConfig {
                install_dir: Some(r"C:\Games\ProjectZomboid".to_string()),
            },
            memory: super::super::models::MemoryConfig { max_heap_mb: 6144 },
            launch: super::super::models::LaunchConfig {
                hide_console: false,
                minimize_on_launch: false,
            },
            ..AppConfig::default()
        };
        persist_to(&path, &expected).expect("persist");
        let loaded = load_from_path(&path).expect("load");
        assert_eq!(loaded, expected);
        cleanup(&dir);
    }

    #[test]
    fn malformed_json_is_preserved_and_errors() {
        let dir = test_dir("malformed");
        let path = dir.join(CONFIG_FILE_NAME);
        fs::create_dir_all(&dir).expect("mkdir");
        let original = "{ this is not json";
        fs::write(&path, original).expect("seed");
        assert!(load_from_path(&path).is_err());
        assert_eq!(fs::read_to_string(&path).expect("read back"), original);
        cleanup(&dir);
    }

    #[test]
    fn unsupported_schema_is_preserved_and_errors() {
        let dir = test_dir("schema");
        let path = dir.join(CONFIG_FILE_NAME);
        fs::create_dir_all(&dir).expect("mkdir");
        let original = r#"{"schema_version":99,"game":{"install_dir":null},"memory":{"max_heap_mb":4096},"launch":{"hide_console":true,"minimize_on_launch":true}}"#;
        fs::write(&path, original).expect("seed");
        assert!(matches!(
            load_from_path(&path),
            Err(ConfigError::UnsupportedSchemaVersion { .. })
        ));
        assert_eq!(fs::read_to_string(&path).expect("read back"), original);
        cleanup(&dir);
    }

    #[test]
    fn set_memory_persists_valid_value() {
        let dir = test_dir("set-memory");
        let path = dir.join(CONFIG_FILE_NAME);
        let store = store_at(&path);
        let saved = store.set_memory(8192).expect("save");
        assert_eq!(saved.memory.max_heap_mb, 8192);
        assert_eq!(store.get_config().expect("get").memory.max_heap_mb, 8192);
        assert_eq!(load_from_path(&path).expect("reload").memory.max_heap_mb, 8192);
        cleanup(&dir);
    }

    #[test]
    fn set_memory_zero_is_rejected_without_touching_file() {
        let dir = test_dir("zero-memory");
        let path = dir.join(CONFIG_FILE_NAME);
        let store = store_at(&path);
        let before = fs::read_to_string(&path).expect("read before");
        assert!(store.set_memory(0).is_err());
        assert_eq!(
            store.get_config().expect("get").memory.max_heap_mb,
            AppConfig::default().memory.max_heap_mb
        );
        assert_eq!(fs::read_to_string(&path).expect("read after"), before);
        cleanup(&dir);
    }

    #[test]
    fn set_launch_settings_persists() {
        let dir = test_dir("launch");
        let path = dir.join(CONFIG_FILE_NAME);
        let store = store_at(&path);
        let saved = store.set_launch_settings(false, false).expect("save");
        assert!(!saved.launch.hide_console);
        assert!(!saved.launch.minimize_on_launch);
        let reloaded = load_from_path(&path).expect("reload");
        assert!(!reloaded.launch.hide_console);
        assert!(!reloaded.launch.minimize_on_launch);
        cleanup(&dir);
    }

    #[test]
    fn reset_preserves_install_dir_and_persists() {
        let dir = test_dir("reset");
        let path = dir.join(CONFIG_FILE_NAME);
        let seeded = AppConfig {
            game: super::super::models::GameConfig {
                install_dir: Some(r"D:\Games\PZ".to_string()),
            },
            memory: super::super::models::MemoryConfig { max_heap_mb: 8192 },
            launch: super::super::models::LaunchConfig {
                hide_console: false,
                minimize_on_launch: false,
            },
            ..AppConfig::default()
        };
        persist_to(&path, &seeded).expect("seed store");
        let store = store_at(&path);
        let saved = store.reset_settings().expect("reset");
        assert_eq!(saved.game.install_dir.as_deref(), Some(r"D:\Games\PZ"));
        assert_eq!(saved.memory.max_heap_mb, AppConfig::default().memory.max_heap_mb);
        assert!(saved.launch.hide_console);
        assert!(saved.launch.minimize_on_launch);
        let reloaded = load_from_path(&path).expect("reload");
        assert_eq!(reloaded, saved);
        cleanup(&dir);
    }

    #[test]
    fn set_install_dir_preserves_memory_and_launch() {
        let dir = test_dir("set-install-dir");
        let path = dir.join(CONFIG_FILE_NAME);
        let seeded = AppConfig {
            game: super::super::models::GameConfig { install_dir: None },
            memory: super::super::models::MemoryConfig { max_heap_mb: 8192 },
            launch: super::super::models::LaunchConfig {
                hide_console: false,
                minimize_on_launch: false,
            },
            ..AppConfig::default()
        };
        persist_to(&path, &seeded).expect("seed store");
        let store = store_at(&path);
        let saved = store
            .set_install_dir(r"C:\Games\ProjectZomboid".to_string())
            .expect("save install dir");
        assert_eq!(saved.game.install_dir.as_deref(), Some(r"C:\Games\ProjectZomboid"));
        assert_eq!(saved.memory.max_heap_mb, 8192);
        assert!(!saved.launch.hide_console);
        assert!(!saved.launch.minimize_on_launch);
        let reloaded = load_from_path(&path).expect("reload");
        assert_eq!(reloaded, saved);
        cleanup(&dir);
    }

    #[test]
    fn validation_does_not_modify_configuration() {
        let dir = test_dir("rescan-no-modify");
        let path = dir.join(CONFIG_FILE_NAME);
        let seeded = AppConfig {
            game: super::super::models::GameConfig {
                install_dir: Some(dir.to_string_lossy().into_owned()),
            },
            memory: super::super::models::MemoryConfig { max_heap_mb: 4096 },
            ..AppConfig::default()
        };
        persist_to(&path, &seeded).expect("seed store");
        let store = store_at(&path);
        let before = fs::read_to_string(&path).expect("read before");
        let config = store.get_config().expect("get");
        let report =
            crate::installation::validator::validate_installation(config.game.install_dir.as_deref());
        assert_eq!(report.install_dir, seeded.game.install_dir);
        assert_eq!(fs::read_to_string(&path).expect("read after"), before);
        assert_eq!(store.get_config().expect("get after"), seeded);
        cleanup(&dir);
    }

    #[test]
    fn generation_does_not_modify_configuration_file() {
        let dir = test_dir("generation-no-modify");
        let path = dir.join(CONFIG_FILE_NAME);
        let seeded = AppConfig {
            game: super::super::models::GameConfig {
                // `dir` doubles as a complete-enough fixture root below.
                install_dir: Some(dir.to_string_lossy().into_owned()),
            },
            ..AppConfig::default()
        };
        persist_to(&path, &seeded).expect("seed store");
        let before = fs::read_to_string(&path).expect("read before");
        // Make the seeded install dir a complete valid installation.
        let java = dir.join("jre64/bin/java.exe");
        fs::create_dir_all(java.parent().expect("java parent")).expect("jre dirs");
        fs::write(&java, b"").expect("java.exe");
        fs::write(dir.join("projectzomboid.jar"), b"").expect("jar");
        fs::create_dir_all(dir.join("win64")).expect("win64");
        let generator = crate::launch::LaunchScriptGenerator::default();
        let info = generator.generate_at(&seeded, &dir).expect("generate");
        assert!(info.generated);
        assert_eq!(fs::read_to_string(&path).expect("read after"), before);
        cleanup(&dir);
    }
}
