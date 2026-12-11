use std::path::{Path, PathBuf};

use crate::config::models::ConfigError;

use super::models::{ComponentCheck, InstallationReport, InstallationStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComponentKind {
    File,
    Directory,
}

struct ComponentSpec {
    name: &'static str,
    relative_path: &'static str,
    kind: ComponentKind,
}

/// Components required by the Java launch method (based on the reference
/// `ProjectZomboid64.bat`). `ProjectZomboid64.exe`, ZombieBuddy, zbNative,
/// PZ_Optimization and Steam are intentionally NOT required.
const REQUIRED_COMPONENTS: &[ComponentSpec] = &[
    ComponentSpec {
        name: "Java Runtime",
        relative_path: "jre64/bin/java.exe",
        kind: ComponentKind::File,
    },
    ComponentSpec {
        name: "Game JAR",
        relative_path: "projectzomboid.jar",
        kind: ComponentKind::File,
    },
    ComponentSpec {
        name: "Native Libraries",
        relative_path: "win64",
        kind: ComponentKind::Directory,
    },
];

fn missing_component(spec: &ComponentSpec, message: String) -> ComponentCheck {
    ComponentCheck {
        name: spec.name.to_string(),
        relative_path: spec.relative_path.to_string(),
        required: true,
        found: false,
        message,
    }
}

fn check_component(root: &Path, spec: &ComponentSpec) -> ComponentCheck {
    let candidate = root.join(spec.relative_path);
    let found = match spec.kind {
        ComponentKind::File => candidate.is_file(),
        ComponentKind::Directory => candidate.is_dir(),
    };
    let message = if found {
        format!("{} found at {}.", spec.name, spec.relative_path)
    } else if candidate.exists() {
        let expected = match spec.kind {
            ComponentKind::File => "file",
            ComponentKind::Directory => "directory",
        };
        format!(
            "{} exists at {} but is not a {}.",
            spec.name, spec.relative_path, expected
        )
    } else {
        format!(
            "{} is missing: expected {} inside the selected folder.",
            spec.name, spec.relative_path
        )
    };
    ComponentCheck {
        name: spec.name.to_string(),
        relative_path: spec.relative_path.to_string(),
        required: true,
        found,
        message,
    }
}

/// Validate the exact selected directory against the required components.
/// Pure filesystem inspection: never modifies configuration or game files,
/// and never searches nested directories beyond the expected layout.
pub fn validate_installation(install_dir: Option<&str>) -> InstallationReport {
    let raw = match install_dir {
        Some(value) if !value.trim().is_empty() => value,
        _ => {
            return InstallationReport {
                status: InstallationStatus::NotConfigured,
                install_dir: None,
                components: REQUIRED_COMPONENTS
                    .iter()
                    .map(|spec| {
                        missing_component(
                            spec,
                            format!(
                                "{} was not checked because no installation directory is configured.",
                                spec.name
                            ),
                        )
                    })
                    .collect(),
                message:
                    "No installation directory configured. Browse for your Project Zomboid folder to get started."
                        .to_string(),
            };
        }
    };

    let root = Path::new(raw);
    if !root.exists() {
        return InstallationReport {
            status: InstallationStatus::NotReady,
            install_dir: Some(raw.to_string()),
            components: REQUIRED_COMPONENTS
                .iter()
                .map(|spec| {
                    missing_component(
                        spec,
                        format!(
                            "{} could not be checked because the selected directory does not exist or is inaccessible.",
                            spec.name
                        ),
                    )
                })
                .collect(),
            message: format!(
                "Selected installation directory does not exist or is inaccessible: {raw}"
            ),
        };
    }
    if !root.is_dir() {
        return InstallationReport {
            status: InstallationStatus::NotReady,
            install_dir: Some(raw.to_string()),
            components: REQUIRED_COMPONENTS
                .iter()
                .map(|spec| {
                    missing_component(
                        spec,
                        format!(
                            "{} could not be checked because the selected path is not a directory.",
                            spec.name
                        ),
                    )
                })
                .collect(),
            message: format!("Selected path is not a directory: {raw}"),
        };
    }

    let components: Vec<ComponentCheck> = REQUIRED_COMPONENTS
        .iter()
        .map(|spec| check_component(root, spec))
        .collect();
    let missing: Vec<&str> = components
        .iter()
        .filter(|check| check.required && !check.found)
        .map(|check| check.name.as_str())
        .collect();

    if missing.is_empty() {
        InstallationReport {
            status: InstallationStatus::Ready,
            install_dir: Some(raw.to_string()),
            components,
            message:
                "All required components for the Java launch method were found.".to_string(),
        }
    } else {
        InstallationReport {
            status: InstallationStatus::NotReady,
            install_dir: Some(raw.to_string()),
            message: format!(
                "Installation is not ready. Missing required component(s): {}.",
                missing.join(", ")
            ),
            components,
        }
    }
}

/// Validate that a user-selected path is an existing directory and return it
/// as an absolute path. Project Zomboid contents are intentionally not
/// inspected here: an existing but incomplete folder must still be saved so
/// the user can see its validation report.
pub fn normalize_and_check_existing_dir(raw: &str) -> Result<PathBuf, ConfigError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ConfigError::DirectoryUnavailable(
            "Selected installation path is empty.".to_string(),
        ));
    }
    let path = Path::new(trimmed);
    if !path.exists() {
        return Err(ConfigError::DirectoryUnavailable(format!(
            "Selected directory does not exist or is inaccessible: {trimmed}"
        )));
    }
    if !path.is_dir() {
        return Err(ConfigError::DirectoryUnavailable(format!(
            "Selected path is not a directory: {trimmed}"
        )));
    }
    std::path::absolute(path).map_err(|error| {
        ConfigError::Io(format!("Failed to resolve selected directory {trimmed}: {error}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn create_root(name: &str) -> PathBuf {
        let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "zomboid-launcher-install-test-{}-{unique}-{name}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create fixture root");
        dir
    }

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create fixture parent");
        }
        fs::write(path, b"").expect("create fixture file");
    }

    fn make_complete(root: &Path) {
        touch(&root.join("jre64/bin/java.exe"));
        touch(&root.join("projectzomboid.jar"));
        fs::create_dir_all(root.join("win64")).expect("create win64");
    }

    fn find<'a>(report: &'a InstallationReport, name: &str) -> &'a ComponentCheck {
        report
            .components
            .iter()
            .find(|check| check.name == name)
            .expect("component present")
    }

    fn cleanup(dir: &Path) {
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn no_directory_configured() {
        let report = validate_installation(None);
        assert_eq!(report.status, InstallationStatus::NotConfigured);
        assert_eq!(report.install_dir, None);
        assert_eq!(report.components.len(), 3);
        assert!(report.components.iter().all(|check| !check.found));
        assert!(report.components.iter().all(|check| check.required));
    }

    #[test]
    fn nonexistent_directory() {
        let root = create_root("nonexistent");
        let missing = root.join("does-not-exist");
        let report = validate_installation(missing.to_str());
        assert_eq!(report.status, InstallationStatus::NotReady);
        assert!(report.message.contains("does not exist"));
        assert!(report.components.iter().all(|check| !check.found));
        cleanup(&root);
    }

    #[test]
    fn selected_path_is_a_file() {
        let root = create_root("is-file");
        let file = root.join("some-file.txt");
        touch(&file);
        let report = validate_installation(file.to_str());
        assert_eq!(report.status, InstallationStatus::NotReady);
        assert!(report.message.contains("not a directory"));
        cleanup(&root);
    }

    #[test]
    fn missing_java_runtime() {
        let root = create_root("missing-java");
        touch(&root.join("projectzomboid.jar"));
        fs::create_dir_all(root.join("win64")).expect("win64");
        let report = validate_installation(root.to_str());
        assert_eq!(report.status, InstallationStatus::NotReady);
        assert!(!find(&report, "Java Runtime").found);
        assert!(find(&report, "Game JAR").found);
        assert!(find(&report, "Native Libraries").found);
        assert!(report.message.contains("Java Runtime"));
        cleanup(&root);
    }

    #[test]
    fn missing_game_jar() {
        let root = create_root("missing-jar");
        touch(&root.join("jre64/bin/java.exe"));
        fs::create_dir_all(root.join("win64")).expect("win64");
        let report = validate_installation(root.to_str());
        assert_eq!(report.status, InstallationStatus::NotReady);
        assert!(find(&report, "Java Runtime").found);
        assert!(!find(&report, "Game JAR").found);
        assert!(find(&report, "Native Libraries").found);
        assert!(report.message.contains("Game JAR"));
        cleanup(&root);
    }

    #[test]
    fn missing_native_libraries() {
        let root = create_root("missing-win64");
        touch(&root.join("jre64/bin/java.exe"));
        touch(&root.join("projectzomboid.jar"));
        let report = validate_installation(root.to_str());
        assert_eq!(report.status, InstallationStatus::NotReady);
        assert!(find(&report, "Java Runtime").found);
        assert!(find(&report, "Game JAR").found);
        assert!(!find(&report, "Native Libraries").found);
        assert!(report.message.contains("Native Libraries"));
        cleanup(&root);
    }

    #[test]
    fn complete_installation_is_ready() {
        let root = create_root("complete");
        make_complete(&root);
        let report = validate_installation(root.to_str());
        assert_eq!(report.status, InstallationStatus::Ready);
        assert!(report.components.iter().all(|check| check.found));
        assert_eq!(report.install_dir, root.to_str().map(str::to_string));
        cleanup(&root);
    }

    #[test]
    fn empty_directory_is_not_ready() {
        let root = create_root("empty");
        let report = validate_installation(root.to_str());
        assert_eq!(report.status, InstallationStatus::NotReady);
        assert!(report.components.iter().all(|check| !check.found));
        cleanup(&root);
    }

    #[test]
    fn normalize_rejects_missing_and_file_paths() {
        let root = create_root("normalize");
        assert!(normalize_and_check_existing_dir("").is_err());
        assert!(normalize_and_check_existing_dir(root.join("nope").to_str().unwrap()).is_err());
        let file = root.join("afile");
        touch(&file);
        assert!(normalize_and_check_existing_dir(file.to_str().unwrap()).is_err());
        let normalized = normalize_and_check_existing_dir(root.to_str().unwrap()).expect("dir ok");
        assert!(normalized.is_dir());
        assert_eq!(
            normalized.file_name().map(|name| name.to_string_lossy().into_owned()),
            root.file_name().map(|name| name.to_string_lossy().into_owned())
        );
        cleanup(&root);
    }
}
