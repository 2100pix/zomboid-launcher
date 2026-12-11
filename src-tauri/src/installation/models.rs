use serde::Serialize;

/// Overall installation readiness, serialized in SCREAMING_SNAKE_CASE to
/// match the frontend status display values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InstallationStatus {
    /// Directory exists and every required component was found.
    Ready,
    /// Required components exist, but an explicitly optional component is
    /// missing or has a non-blocking issue. (No optional checks are defined
    /// for the Java launch method yet, so complete installs are simply READY.
    /// Reserved as part of the stable status API shared with the frontend.)
    #[allow(dead_code)]
    Warning,
    /// No usable installation: not configured, inaccessible, not a directory,
    /// or a required component is missing.
    NotReady,
    /// No installation directory has been selected yet.
    NotConfigured,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ComponentCheck {
    pub name: String,
    pub relative_path: String,
    pub required: bool,
    pub found: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstallationReport {
    pub status: InstallationStatus,
    pub install_dir: Option<String>,
    pub components: Vec<ComponentCheck>,
    pub message: String,
}
