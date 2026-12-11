use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProcessStatus {
    Idle,
    Starting,
    Running,
    Exited,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProcessInfo {
    pub session_id: u64,
    pub status: ProcessStatus,
    pub pid: Option<u32>,
    pub exit_code: Option<i32>,
    pub message: String,
}

impl ProcessInfo {
    pub fn new(
        session_id: u64,
        status: ProcessStatus,
        pid: Option<u32>,
        exit_code: Option<i32>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            session_id,
            status,
            pid,
            exit_code,
            message: message.into(),
        }
    }

    pub fn idle() -> Self {
        Self::new(
            0,
            ProcessStatus::Idle,
            None,
            None,
            "No game process has been launched this session.",
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LogStream {
    System,
    Stdout,
    Stderr,
}

impl LogStream {
    pub fn as_str(&self) -> &'static str {
        match self {
            LogStream::System => "SYSTEM",
            LogStream::Stdout => "STDOUT",
            LogStream::Stderr => "STDERR",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GameLogPayload {
    pub stream: LogStream,
    pub message: String,
    pub session_id: u64,
}
