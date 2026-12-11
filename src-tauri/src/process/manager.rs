use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use crate::config::AppConfig;
use crate::installation::models::InstallationStatus;
use crate::installation::validator;
use crate::launch::LaunchScriptGenerator;

use super::models::{GameLogPayload, LogStream, ProcessInfo, ProcessStatus};
use super::output::{spawn_reader, GameLogWriter, LogSink};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub type StatusSink = Arc<dyn Fn(ProcessInfo) + Send + Sync + 'static>;

/// Side-effect hooks supplied by the Tauri command layer (event emission and
/// window minimize/restore), keeping the manager itself Tauri-agnostic and
/// unit-testable.
pub struct LaunchEffects {
    pub app_dir: PathBuf,
    pub emit_log: LogSink,
    pub emit_status: StatusSink,
    pub minimize_window: Arc<dyn Fn() -> Result<(), String> + Send + Sync + 'static>,
    pub restore_window: Arc<dyn Fn() + Send + Sync + 'static>,
}

struct ProcessInner {
    status: ProcessInfo,
    child: Option<Child>,
    minimized_by_us: bool,
    log_writer: Option<Arc<GameLogWriter>>,
    log_path: Option<PathBuf>,
    next_session_id: u64,
}

impl Default for ProcessInner {
    fn default() -> Self {
        Self {
            status: ProcessInfo::idle(),
            child: None,
            minimized_by_us: false,
            log_writer: None,
            log_path: None,
            next_session_id: 0,
        }
    }
}

/// Owns the (single) game process launched by this launcher session.
///
/// Lifecycle notes:
/// - The managed `Child` is the `cmd.exe` wrapper running the generated BAT
///   in the foreground, so it stays alive until Java exits.
/// - If the launcher application itself is closed while the game runs, the
///   `Child` handle is dropped without killing the process (std behavior):
///   the game keeps running, but this launcher can no longer monitor it or
///   discover it after a restart. Process discovery after restart is out of
///   scope for this phase.
#[derive(Default)]
pub struct ProcessManager {
    inner: Arc<Mutex<ProcessInner>>,
}

fn lock_inner(inner: &Mutex<ProcessInner>) -> MutexGuard<'_, ProcessInner> {
    inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl ProcessManager {
    pub fn status(&self) -> ProcessInfo {
        lock_inner(&self.inner).status.clone()
    }

    pub fn log_path(&self) -> Option<String> {
        lock_inner(&self.inner)
            .log_path
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
    }

    /// Full launch flow: revalidate, regenerate the BAT, then start it.
    pub fn launch(
        &self,
        config: &AppConfig,
        generator: &LaunchScriptGenerator,
        effects: &LaunchEffects,
    ) -> Result<ProcessInfo, String> {
        let report = validator::validate_installation(config.game.install_dir.as_deref());
        if report.status != InstallationStatus::Ready {
            let info = self.mark_failed(report.message.clone(), effects);
            let _ = info;
            return Err(report.message);
        }
        let script = generator
            .generate_at(config, &effects.app_dir)
            .map_err(|error| {
                let message = error.to_string();
                self.mark_failed(message.clone(), effects);
                message
            })?;
        self.start_script(
            Path::new(&script.script_path),
            config.launch.hide_console,
            config.launch.minimize_on_launch,
            effects,
        )
    }

    /// Start an arbitrary BAT script through `cmd.exe /D /C` in the
    /// foreground. Split from [`Self::launch`] so tests can drive the exact
    /// spawn/monitor/capture machinery against harmless fixture scripts.
    pub fn start_script(
        &self,
        script_path: &Path,
        hide_console: bool,
        minimize_on_launch: bool,
        effects: &LaunchEffects,
    ) -> Result<ProcessInfo, String> {
        let (session_id, starting) = {
            let mut inner = lock_inner(&self.inner);
            if matches!(
                inner.status.status,
                ProcessStatus::Starting | ProcessStatus::Running
            ) {
                return Err(
                    "Project Zomboid is already starting or running. Duplicate launch rejected."
                        .to_string(),
                );
            }
            inner.next_session_id += 1;
            let session_id = inner.next_session_id;
            let starting = ProcessInfo::new(
                session_id,
                ProcessStatus::Starting,
                None,
                None,
                "Starting Project Zomboid…",
            );
            inner.status = starting.clone();
            inner.minimized_by_us = false;
            (session_id, starting)
        };
        (effects.emit_status)(starting);

        // Fresh log file for this session.
        let log_path = effects.app_dir.join("logs").join("game.log");
        let writer = match GameLogWriter::create(&log_path) {
            Ok(writer) => Arc::new(writer),
            Err(error) => {
                let message = format!(
                    "Failed to create game log file {}: {error}",
                    log_path.display()
                );
                (effects.emit_status)(self.transition_failed(session_id, message.clone()));
                return Err(message);
            }
        };
        {
            let mut inner = lock_inner(&self.inner);
            inner.log_writer = Some(writer.clone());
            inner.log_path = Some(log_path);
        }
        writer.write_system(&format!(
            "Starting Project Zomboid (session {session_id}) using script: {}",
            script_path.display()
        ));
        if hide_console {
            writer.write_system("Console mode: hidden (output captured by the launcher).");
        } else {
            writer.write_system(
                "Console mode: visible debug window (game output appears in the console window and is not mirrored to the launcher).",
            );
        }

        let mut child = match spawn_launch_process(script_path, hide_console) {
            Ok(child) => child,
            Err(error) => {
                let message = format!("Failed to start launch process: {error}");
                writer.write_system(&format!("Launch failed: {message}"));
                (effects.emit_status)(self.transition_failed(session_id, message.clone()));
                return Err(message);
            }
        };
        let pid = child.id();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let running = {
            let mut inner = lock_inner(&self.inner);
            inner.child = Some(child);
            inner.status = ProcessInfo::new(
                session_id,
                ProcessStatus::Running,
                Some(pid),
                None,
                "Project Zomboid process is running",
            );
            inner.status.clone()
        };
        (effects.emit_status)(running.clone());

        // Reader threads (hidden mode only): stdout and stderr concurrently.
        let mut readers: Vec<JoinHandle<()>> = Vec::new();
        if hide_console {
            if let Some(out) = stdout {
                readers.push(spawn_reader(
                    out,
                    LogStream::Stdout,
                    session_id,
                    make_log_sink(writer.clone(), effects.emit_log.clone()),
                ));
            }
            if let Some(err) = stderr {
                readers.push(spawn_reader(
                    err,
                    LogStream::Stderr,
                    session_id,
                    make_log_sink(writer.clone(), effects.emit_log.clone()),
                ));
            }
        }

        // Optional auto-minimize; failure must not affect the game launch.
        if minimize_on_launch {
            match (effects.minimize_window)() {
                Ok(()) => {
                    lock_inner(&self.inner).minimized_by_us = true;
                }
                Err(error) => {
                    let warning = format!("Failed to minimize launcher window: {error}");
                    writer.write_system(&warning);
                    (effects.emit_log)(GameLogPayload {
                        stream: LogStream::System,
                        message: warning,
                        session_id,
                    });
                }
            }
        }

        // Monitor thread: polls try_wait without holding the lock while
        // sleeping, so status queries and commands stay responsive.
        let monitor_inner = self.inner.clone();
        let monitor_writer = writer.clone();
        let monitor_emit_log = effects.emit_log.clone();
        let monitor_emit_status = effects.emit_status.clone();
        let monitor_restore = effects.restore_window.clone();
        std::thread::spawn(move || {
            monitor_process(
                monitor_inner,
                session_id,
                pid,
                readers,
                monitor_writer,
                monitor_emit_log,
                monitor_emit_status,
                monitor_restore,
            );
        });

        Ok(running)
    }

    fn mark_failed(&self, message: String, effects: &LaunchEffects) -> ProcessInfo {
        let info = {
            let mut inner = lock_inner(&self.inner);
            inner.next_session_id += 1;
            let session_id = inner.next_session_id;
            inner.child = None;
            inner.minimized_by_us = false;
            inner.status = ProcessInfo::new(
                session_id,
                ProcessStatus::Failed,
                None,
                None,
                message,
            );
            inner.status.clone()
        };
        (effects.emit_status)(info.clone());
        info
    }

    fn transition_failed(&self, session_id: u64, message: String) -> ProcessInfo {
        let mut inner = lock_inner(&self.inner);
        if inner.status.session_id == session_id {
            inner.child = None;
            inner.status = ProcessInfo::new(
                session_id,
                ProcessStatus::Failed,
                inner.status.pid,
                None,
                message,
            );
        }
        inner.status.clone()
    }
}

fn make_log_sink(writer: Arc<GameLogWriter>, emit_log: LogSink) -> LogSink {
    Arc::new(move |payload: GameLogPayload| {
        writer.write_entry(payload.stream, &payload.message);
        emit_log(payload);
    })
}

/// Spawn `cmd.exe /D /C "<script>"` in the foreground. Hidden mode pipes
/// stdout/stderr and suppresses the console window; visible mode inherits
/// all three standard streams so output appears in a real console window.
pub(crate) fn spawn_launch_process(script_path: &Path, hide_console: bool) -> std::io::Result<Child> {
    spawn_launch_process_with_program("cmd.exe", script_path, hide_console)
}

pub(crate) fn spawn_launch_process_with_program(
    program: &str,
    script_path: &Path,
    hide_console: bool,
) -> std::io::Result<Child> {
    let mut command = Command::new(program);
    command.arg("/D").arg("/C").arg(script_path);
    if hide_console {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);
    } else {
        command
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit());
    }
    command.spawn()
}

#[allow(clippy::too_many_arguments)]
fn monitor_process(
    inner: Arc<Mutex<ProcessInner>>,
    session_id: u64,
    pid: u32,
    readers: Vec<JoinHandle<()>>,
    writer: Arc<GameLogWriter>,
    emit_log: LogSink,
    emit_status: StatusSink,
    restore_window: Arc<dyn Fn() + Send + Sync + 'static>,
) {
    // Poll until the wrapper exits. The lock is only held for each try_wait
    // call, never across the sleep.
    let exit_status = loop {
        let waited = {
            let mut guard = lock_inner(&inner);
            if guard.status.session_id != session_id {
                return;
            }
            match guard.child.as_mut() {
                Some(child) => match child.try_wait() {
                    Ok(Some(status)) => {
                        guard.child = None;
                        Some(Ok(status))
                    }
                    Ok(None) => None,
                    Err(error) => {
                        guard.child = None;
                        Some(Err(error))
                    }
                },
                None => return,
            }
        };
        match waited {
            Some(result) => break result,
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    };

    // Let reader threads drain the pipes before recording the exit, so the
    // log file is complete before the EXITED status is published.
    for reader in readers {
        let _ = reader.join();
    }

    let (info, was_minimized) = {
        let mut guard = lock_inner(&inner);
        if guard.status.session_id != session_id {
            return;
        }
        let info = match &exit_status {
            Ok(status) => {
                let code = status.code();
                let message = match code {
                    Some(0) => "Project Zomboid exited successfully".to_string(),
                    Some(code) => format!("Project Zomboid exited with code {code}"),
                    None => "Project Zomboid exited (no exit code)".to_string(),
                };
                ProcessInfo::new(
                    session_id,
                    ProcessStatus::Exited,
                    Some(pid),
                    code,
                    message,
                )
            }
            Err(error) => ProcessInfo::new(
                session_id,
                ProcessStatus::Failed,
                Some(pid),
                None,
                format!("Failed to monitor game process: {error}"),
            ),
        };
        guard.status = info.clone();
        (info, guard.minimized_by_us)
    };

    writer.write_system(&format!("Process exited: {}", info.message));
    emit_status(info.clone());
    emit_log(GameLogPayload {
        stream: LogStream::System,
        message: info.message.clone(),
        session_id,
    });

    if was_minimized {
        restore_window();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::models::{GameConfig, LaunchConfig, MemoryConfig};
    use crate::launch::LaunchScriptGenerator;
    use std::fs;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::mpsc;

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn test_root(name: &str) -> PathBuf {
        let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!(
            "zomboid launcher process test {}-{unique}-{name}",
            std::process::id()
        ))
    }

    struct TestEffects {
        effects: LaunchEffects,
        log_rx: mpsc::Receiver<GameLogPayload>,
        status_rx: mpsc::Receiver<ProcessInfo>,
        minimize_calls: Arc<AtomicUsize>,
        restore_calls: Arc<AtomicUsize>,
    }

    fn test_effects(app_dir: PathBuf) -> TestEffects {
        let (log_tx, log_rx) = mpsc::channel();
        let (status_tx, status_rx) = mpsc::channel();
        let minimize_calls = Arc::new(AtomicUsize::new(0));
        let restore_calls = Arc::new(AtomicUsize::new(0));
        let minimize_counter = minimize_calls.clone();
        let restore_counter = restore_calls.clone();
        let effects = LaunchEffects {
            app_dir,
            emit_log: Arc::new(move |payload| {
                let _ = log_tx.send(payload);
            }),
            emit_status: Arc::new(move |info| {
                let _ = status_tx.send(info);
            }),
            minimize_window: Arc::new(move || {
                minimize_counter.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }),
            restore_window: Arc::new(move || {
                restore_counter.fetch_add(1, Ordering::SeqCst);
            }),
        };
        TestEffects {
            effects,
            log_rx,
            status_rx,
            minimize_calls,
            restore_calls,
        }
    }

    fn write_fixture_bat(dir: &Path, name: &str, body: &str) -> PathBuf {
        fs::create_dir_all(dir).expect("fixture dir");
        let path = dir.join(name);
        fs::write(&path, body).expect("fixture bat");
        path
    }

    fn wait_for_exit(manager: &ProcessManager, timeout: Duration) -> ProcessInfo {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let status = manager.status();
            if matches!(status.status, ProcessStatus::Exited | ProcessStatus::Failed) {
                return status;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for process exit; last status: {:?}",
                status.status
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn drain_logs(rx: &mpsc::Receiver<GameLogPayload>) -> Vec<GameLogPayload> {
        let mut payloads = Vec::new();
        while let Ok(payload) = rx.try_recv() {
            payloads.push(payload);
        }
        payloads
    }

    fn make_complete_install(root: &Path) {
        let java = root.join("jre64/bin/java.exe");
        fs::create_dir_all(java.parent().expect("java parent")).expect("jre dirs");
        // A real executable is required here (an empty file can stall the
        // Windows loader): ping.exe rejects the JVM-style arguments and
        // exits quickly with a non-zero code, like a failing java.exe would.
        let system_root = std::env::var_os("SystemRoot").expect("SystemRoot env var");
        let ping = Path::new(&system_root).join("System32").join("ping.exe");
        fs::copy(&ping, &java).expect("copy ping.exe as fixture java.exe");
        fs::write(root.join("projectzomboid.jar"), b"").expect("jar");
        fs::create_dir_all(root.join("win64")).expect("win64");
    }

    fn config_for(install_dir: Option<String>, max_heap_mb: u32) -> AppConfig {
        AppConfig {
            game: GameConfig { install_dir },
            memory: MemoryConfig { max_heap_mb },
            launch: LaunchConfig {
                hide_console: true,
                minimize_on_launch: true,
            },
            ..AppConfig::default()
        }
    }

    #[test]
    fn initial_status_is_idle() {
        let manager = ProcessManager::default();
        let status = manager.status();
        assert_eq!(status.status, ProcessStatus::Idle);
        assert_eq!(status.session_id, 0);
        assert_eq!(status.pid, None);
        assert_eq!(manager.log_path(), None);
    }

    #[test]
    fn spawn_failure_is_reported_by_helper() {
        let missing = Path::new("C:\\nonexistent-zomboid-test\\no-such-cmd.exe");
        let result = spawn_launch_process_with_program(missing.to_str().unwrap(), Path::new("x.bat"), true);
        assert!(result.is_err());
    }

    #[test]
    fn hidden_fixture_captures_output_exit_code_log_and_restore() {
        let root = test_root("capture");
        let script = write_fixture_bat(
            &root.join("fixture scripts"),
            "capture.bat",
            "@echo off\r\necho hello stdout line1\r\necho hello stdout line2\r\necho hello stderr 1>&2\r\nexit /b 7\r\n",
        );
        let app_dir = root.join("app data");
        let manager = ProcessManager::default();
        let test = test_effects(app_dir.clone());

        let started = manager
            .start_script(&script, true, true, &test.effects)
            .expect("start fixture");
        assert_eq!(started.status, ProcessStatus::Running);
        assert!(started.pid.is_some());
        assert_eq!(test.minimize_calls.load(Ordering::SeqCst), 1);

        let exited = wait_for_exit(&manager, Duration::from_secs(15));
        assert_eq!(exited.status, ProcessStatus::Exited);
        assert_eq!(exited.exit_code, Some(7));

        // Restore happens just after EXITED is published; give the monitor a
        // moment to finish.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while test.restore_calls.load(Ordering::SeqCst) == 0
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(test.restore_calls.load(Ordering::SeqCst), 1);

        let payloads = drain_logs(&test.log_rx);
        let stdout: Vec<&str> = payloads
            .iter()
            .filter(|p| p.stream == LogStream::Stdout)
            .map(|p| p.message.as_str())
            .collect();
        assert_eq!(stdout, vec!["hello stdout line1", "hello stdout line2"]);
        // cmd's `echo ... 1>&2` leaves a trailing space in the output.
        let stderr: Vec<&str> = payloads
            .iter()
            .filter(|p| p.stream == LogStream::Stderr)
            .map(|p| p.message.trim_end())
            .collect();
        assert_eq!(stderr, vec!["hello stderr"]);

        let log_path = app_dir.join("logs").join("game.log");
        assert_eq!(manager.log_path(), Some(log_path.to_string_lossy().into_owned()));
        let content = fs::read_to_string(&log_path).expect("read game log");
        assert!(content.contains("[STDOUT] hello stdout line1"));
        assert!(content.contains("[STDERR] hello stderr"));
        assert!(content.contains("[SYSTEM]"));
        assert!(content.contains("exited with code 7"));

        // Status events transitioned STARTING -> RUNNING -> EXITED.
        let mut statuses = Vec::new();
        while let Ok(info) = test.status_rx.try_recv() {
            statuses.push(info.status);
        }
        assert!(statuses.contains(&ProcessStatus::Starting));
        assert!(statuses.contains(&ProcessStatus::Running));
        assert!(statuses.contains(&ProcessStatus::Exited));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn duplicate_launch_rejected_then_relaunch_after_exit() {
        let root = test_root("duplicate");
        let slow = write_fixture_bat(
            &root.join("scripts"),
            "slow.bat",
            "@echo off\r\necho slow start\r\nping -n 3 127.0.0.1 >nul\r\necho slow done\r\nexit /b 3\r\n",
        );
        let quick = write_fixture_bat(
            &root.join("scripts"),
            "quick.bat",
            "@echo off\r\necho quick ok\r\nexit /b 0\r\n",
        );
        let app_dir = root.join("app");
        let manager = ProcessManager::default();
        let test = test_effects(app_dir);

        let first = manager
            .start_script(&slow, true, false, &test.effects)
            .expect("start slow fixture");
        assert_eq!(first.status, ProcessStatus::Running);

        let duplicate = manager.start_script(&quick, true, false, &test.effects);
        assert!(duplicate.is_err());
        assert!(duplicate.unwrap_err().contains("already"));

        let exited = wait_for_exit(&manager, Duration::from_secs(20));
        assert_eq!(exited.exit_code, Some(3));

        let relaunched = manager
            .start_script(&quick, true, false, &test.effects)
            .expect("relaunch after exit");
        assert_eq!(relaunched.status, ProcessStatus::Running);
        assert!(relaunched.session_id > first.session_id);
        let exited_again = wait_for_exit(&manager, Duration::from_secs(15));
        assert_eq!(exited_again.exit_code, Some(0));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn launch_rejects_not_ready_installation() {
        let root = test_root("not-ready");
        let install = root.join("empty install");
        fs::create_dir_all(&install).expect("install dir");
        let app_dir = root.join("app");
        let manager = ProcessManager::default();
        let generator = LaunchScriptGenerator::default();
        let test = test_effects(app_dir.clone());
        let config = config_for(Some(install.to_string_lossy().into_owned()), 4096);
        let result = manager.launch(&config, &generator, &test.effects);
        assert!(result.is_err());
        assert_eq!(manager.status().status, ProcessStatus::Failed);
        assert!(!app_dir.join("launch").join("ProjectZomboid64.bat").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn launch_regenerates_bat_before_starting() {
        let root = test_root("regen-launch");
        let install = root.join("game install");
        fs::create_dir_all(&install).expect("install dir");
        make_complete_install(&install);
        let app_dir = root.join("app data");
        let manager = ProcessManager::default();
        let generator = LaunchScriptGenerator::default();
        let test = test_effects(app_dir.clone());
        let config = config_for(Some(install.to_string_lossy().into_owned()), 4096);

        let started = manager
            .launch(&config, &generator, &test.effects)
            .expect("launch fixture installation");
        assert_eq!(started.status, ProcessStatus::Running);

        let script = app_dir.join("launch").join("ProjectZomboid64.bat");
        let content = fs::read_to_string(&script).expect("read generated script");
        assert!(content.contains("-Xmx4096m"));
        assert!(content.contains(&format!(
            "cd /d \"{}\" || exit /b 1",
            install.to_string_lossy()
        )));

        // The fixture java.exe is ping.exe, which rejects the JVM arguments
        // and exits quickly non-zero — the launcher must report that accurately.
        let exited = wait_for_exit(&manager, Duration::from_secs(15));
        assert_eq!(exited.status, ProcessStatus::Exited);
        assert_ne!(exited.exit_code, Some(0));

        let _ = fs::remove_dir_all(&root);
    }
}
