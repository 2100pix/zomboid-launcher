use serde::Serialize;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LaunchScriptInfo {
    pub generated: bool,
    pub script_path: String,
    pub install_dir: String,
    pub max_heap_mb: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchScriptError {
    /// Installation validation did not return READY, so no script was made.
    InstallationNotReady(String),
    Io(String),
    LockPoisoned,
}

impl LaunchScriptError {
    pub fn io(message: String) -> Self {
        LaunchScriptError::Io(message)
    }
}

impl fmt::Display for LaunchScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LaunchScriptError::InstallationNotReady(message) => write!(
                f,
                "Launch script not generated because the installation is not ready: {message}"
            ),
            LaunchScriptError::Io(message) => write!(f, "{message}"),
            LaunchScriptError::LockPoisoned => write!(
                f,
                "Launch script generation state is unavailable. Please restart the launcher."
            ),
        }
    }
}

impl std::error::Error for LaunchScriptError {}
