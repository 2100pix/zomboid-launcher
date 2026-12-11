import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import AppLayout from "./components/layout/AppLayout";
import type { Page } from "./components/layout/Sidebar";
import Button from "./components/ui/Button";
import type { LogEntry } from "./components/common/CommandLog";
import Home from "./pages/Home";
import Settings, { MEMORY_PRESETS } from "./pages/Settings";
import type { AppConfig } from "./types/config";
import type { InstallationReport } from "./types/installation";
import type { LaunchScriptInfo } from "./types/launch";
import type { GameLogPayload, ProcessInfo } from "./types/process";

type ConfigStatus = "loading" | "ready" | "error";

function formatError(error: unknown): string {
  if (error instanceof Error) {
    return error.message;
  }
  if (typeof error === "string") {
    return error;
  }
  return String(error);
}

const INITIAL_PROCESS_STATUS: ProcessInfo = {
  session_id: 0,
  status: "IDLE",
  pid: null,
  exit_code: null,
  message: "No game process has been launched this session.",
};

// Bound retained log entries so a long session cannot grow memory without limit.
const MAX_LOG_ENTRIES = 2000;

function App() {
  const [page, setPage] = useState<Page>("home");
  // Rust is the source of truth for persisted configuration. React only
  // reflects the last configuration confirmed by the backend.
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [configStatus, setConfigStatus] = useState<ConfigStatus>("loading");
  const [configError, setConfigError] = useState<string | null>(null);
  const [operationError, setOperationError] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);
  // Custom-memory draft lives here (not in the Settings page) so it survives
  // Home/Settings navigation. Invalid drafts never touch the saved config.
  const [customDraft, setCustomDraft] = useState("");
  const [customMode, setCustomMode] = useState(false);
  // Installation validation state. The report only ever comes from the Rust
  // backend's real filesystem checks — the frontend never fabricates one.
  const [installationReport, setInstallationReport] =
    useState<InstallationReport | null>(null);
  const [isValidatingInstallation, setIsValidatingInstallation] = useState(true);
  const [hasValidatedInstallation, setHasValidatedInstallation] = useState(false);
  const [installationError, setInstallationError] = useState<string | null>(null);
  // Launch script generation state — always the last result reported by the
  // Rust generator, never inferred on the frontend.
  const [launchScript, setLaunchScript] = useState<LaunchScriptInfo | null>(null);
  const [launchScriptError, setLaunchScriptError] = useState<string | null>(null);
  const [isGeneratingLaunchScript, setIsGeneratingLaunchScript] = useState(false);
  // Game process + log state, fed exclusively by Rust events/commands.
  const [processStatus, setProcessStatus] = useState<ProcessInfo>(
    INITIAL_PROCESS_STATUS,
  );
  const [logEntries, setLogEntries] = useState<LogEntry[]>([]);
  const [launchError, setLaunchError] = useState<string | null>(null);
  const [currentLogPath, setCurrentLogPath] = useState<string | null>(null);

  const configRef = useRef<AppConfig | null>(null);
  const updateQueueRef = useRef<Promise<void>>(Promise.resolve());
  const pendingUpdatesRef = useRef(0);
  // Monotonic sequence guarding installation operations: only the newest
  // browse/validate/rescan cycle may apply its result to React state.
  const installationSeqRef = useRef(0);
  const installationReportRef = useRef<InstallationReport | null>(null);
  // Monotonic sequence for generation attempts: only the newest attempt may
  // replace the displayed launch-script state.
  const launchSeqRef = useRef(0);
  const processStatusRef = useRef<ProcessInfo>(INITIAL_PROCESS_STATUS);

  const applyConfig = useCallback((next: AppConfig) => {
    configRef.current = next;
    setConfig(next);
  }, []);

  // Ignore stale status events from older sessions; session ids are
  // monotonic within a launcher session.
  const applyProcessStatus = useCallback((info: ProcessInfo) => {
    if (info.session_id < processStatusRef.current.session_id) {
      return;
    }
    processStatusRef.current = info;
    setProcessStatus(info);
  }, []);

  const refreshProcessStatus = useCallback(async () => {
    try {
      const info = await invoke<ProcessInfo>("get_game_process_status");
      applyProcessStatus(info);
    } catch {
      // Status events will keep the UI updated for future sessions.
    }
  }, [applyProcessStatus]);

  const refreshLogPath = useCallback(async () => {
    try {
      const path = await invoke<string | null>("get_game_log_path");
      setCurrentLogPath(path);
    } catch {
      // Diagnostics simply shows that no log is available yet.
    }
  }, []);

  const applyInstallationReport = useCallback((report: InstallationReport) => {
    installationReportRef.current = report;
    setInstallationReport(report);
  }, []);

  /**
   * Ask Rust to (re)generate the launch script from its current persisted
   * configuration. Failures are recorded for display and never roll back the
   * configuration change that triggered generation — the last good script
   * stays in place on disk.
   */
  const attemptGenerateLaunchScript = useCallback(async () => {
    const seq = ++launchSeqRef.current;
    setIsGeneratingLaunchScript(true);
    try {
      const info = await invoke<LaunchScriptInfo>("generate_launch_script");
      if (seq !== launchSeqRef.current) {
        return;
      }
      setLaunchScript(info);
      setLaunchScriptError(null);
    } catch (error) {
      if (seq !== launchSeqRef.current) {
        return;
      }
      setLaunchScriptError(formatError(error));
    } finally {
      if (seq === launchSeqRef.current) {
        setIsGeneratingLaunchScript(false);
      }
    }
  }, []);

  const runInstallationValidation = useCallback(
    async (kind: "validate" | "rescan") => {
      const seq = ++installationSeqRef.current;
      setIsValidatingInstallation(true);
      try {
        const report = await invoke<InstallationReport>(
          kind === "rescan"
            ? "rescan_game_installation"
            : "validate_game_installation",
        );
        if (seq !== installationSeqRef.current) {
          return;
        }
        applyInstallationReport(report);
        setHasValidatedInstallation(true);
        setInstallationError(null);
        if (report.status === "READY") {
          await attemptGenerateLaunchScript();
        }
      } catch (error) {
        if (seq !== installationSeqRef.current) {
          return;
        }
        setHasValidatedInstallation(true);
        setInstallationError(formatError(error));
      } finally {
        if (seq === installationSeqRef.current) {
          setIsValidatingInstallation(false);
        }
      }
    },
    [attemptGenerateLaunchScript],
  );

  const loadConfig = useCallback(async () => {
    setConfigStatus("loading");
    setConfigError(null);
    try {
      const result = await invoke<AppConfig>("get_app_config");
      applyConfig(result);
      setConfigStatus("ready");
      void refreshProcessStatus();
      void refreshLogPath();
      // Re-check any previously selected installation on every launch.
      void runInstallationValidation("validate");
    } catch (error) {
      setConfigStatus("error");
      setConfigError(formatError(error));
      setIsValidatingInstallation(false);
    }
  }, [applyConfig, runInstallationValidation, refreshProcessStatus, refreshLogPath]);

  useEffect(() => {
    void loadConfig();
  }, [loadConfig]);

  // App-level listeners: active regardless of the current page, cleaned up
  // on unmount.
  useEffect(() => {
    let cancelled = false;
    const unlisteners: Array<() => void> = [];

    const setup = async () => {
      try {
        const unlistenLog = await listen<GameLogPayload>("game-log", (event) => {
          const entry: LogEntry = {
            level: event.payload.stream,
            message: event.payload.message,
          };
          setLogEntries((previous) => {
            const next = [...previous, entry];
            return next.length > MAX_LOG_ENTRIES
              ? next.slice(next.length - MAX_LOG_ENTRIES)
              : next;
          });
        });
        const unlistenStatus = await listen<ProcessInfo>(
          "game-process-status",
          (event) => {
            applyProcessStatus(event.payload);
          },
        );
        if (cancelled) {
          unlistenLog();
          unlistenStatus();
          return;
        }
        unlisteners.push(unlistenLog, unlistenStatus);
      } catch (error) {
        if (!cancelled) {
          setLaunchError(
            `Failed to subscribe to game output events: ${formatError(error)}`,
          );
        }
      }
    };
    void setup();

    return () => {
      cancelled = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, [applyProcessStatus]);

  // Keep the custom-memory draft in sync with the persisted value whenever
  // the backend-confirmed memory changes (load, preset, restore, and
  // successful custom save). Typing a draft does not change the persisted
  // value, so this never runs mid-edit.
  const persistedMemoryMb = config?.memory.max_heap_mb;
  useEffect(() => {
    if (persistedMemoryMb === undefined) {
      return;
    }
    if (MEMORY_PRESETS.includes(persistedMemoryMb)) {
      setCustomMode(false);
      setCustomDraft("");
    } else {
      setCustomMode(true);
      setCustomDraft(String(persistedMemoryMb));
    }
  }, [persistedMemoryMb]);

  /**
   * Serialize configuration updates through a single queue and apply each
   * backend-confirmed result in order, so rapid changes cannot overwrite
   * newer settings with stale responses. On failure the previous saved
   * configuration stays in place and the error is surfaced to the UI.
   */
  const runConfigUpdate = useCallback(
    (task: () => Promise<AppConfig>): Promise<void> => {
      pendingUpdatesRef.current += 1;
      setIsSaving(true);
      setOperationError(null);
      const operation = updateQueueRef.current
        .then(task)
        .then((result) => {
          applyConfig(result);
        })
        .catch((error: unknown) => {
          setOperationError(formatError(error));
        })
        .finally(() => {
          pendingUpdatesRef.current -= 1;
          if (pendingUpdatesRef.current === 0) {
            setIsSaving(false);
          }
        });
      updateQueueRef.current = operation;
      return operation;
    },
    [applyConfig],
  );

  const handleSetMemory = useCallback(
    (memoryMb: number) => {
      void runConfigUpdate(async () => {
        const updated = await invoke<AppConfig>("set_memory_allocation", {
          memoryMb,
        });
        if (installationReportRef.current?.status === "READY") {
          await attemptGenerateLaunchScript();
        }
        return updated;
      });
    },
    [runConfigUpdate, attemptGenerateLaunchScript],
  );

  const handleSetLaunchSettings = useCallback(
    (patch: { hideConsole?: boolean; minimizeOnLaunch?: boolean }) => {
      void runConfigUpdate(() => {
        const current = configRef.current;
        if (!current) {
          return Promise.reject(new Error("Configuration is not loaded yet."));
        }
        return invoke<AppConfig>("set_launch_settings", {
          hideConsole: patch.hideConsole ?? current.launch.hide_console,
          minimizeOnLaunch:
            patch.minimizeOnLaunch ?? current.launch.minimize_on_launch,
        });
      });
    },
    [runConfigUpdate],
  );

  const handleResetSettings = useCallback(() => {
    void runConfigUpdate(async () => {
      const updated = await invoke<AppConfig>("reset_app_settings");
      if (installationReportRef.current?.status === "READY") {
        await attemptGenerateLaunchScript();
      }
      return updated;
    });
  }, [runConfigUpdate, attemptGenerateLaunchScript]);

  const handleBrowseInstallDir = useCallback(async () => {
    let selected: string | string[] | null;
    try {
      selected = await open({ directory: true, multiple: false });
    } catch (error) {
      setInstallationError(formatError(error));
      return;
    }
    // User cancelled the native picker: nothing changes.
    const selectedPath = Array.isArray(selected) ? selected[0] : selected;
    if (!selectedPath) {
      return;
    }

    const seq = ++installationSeqRef.current;
    setIsValidatingInstallation(true);
    setInstallationError(null);
    try {
      const updatedConfig = await invoke<AppConfig>("set_game_install_dir", {
        installDir: selectedPath,
      });
      if (seq !== installationSeqRef.current) {
        return;
      }
      // React state only changes after Rust confirms persistence.
      applyConfig(updatedConfig);
      const report = await invoke<InstallationReport>(
        "validate_game_installation",
      );
      if (seq !== installationSeqRef.current) {
        return;
      }
      applyInstallationReport(report);
      setHasValidatedInstallation(true);
      if (report.status === "READY") {
        await attemptGenerateLaunchScript();
      }
    } catch (error) {
      if (seq !== installationSeqRef.current) {
        return;
      }
      setHasValidatedInstallation(true);
      setInstallationError(formatError(error));
    } finally {
      if (seq === installationSeqRef.current) {
        setIsValidatingInstallation(false);
      }
    }
  }, [applyConfig, attemptGenerateLaunchScript]);

  const handleRescanInstallation = useCallback(() => {
    void runInstallationValidation("rescan");
  }, [runInstallationValidation]);

  const handleLaunchGame = useCallback(async () => {
    setLaunchError(null);
    try {
      const status = await invoke<ProcessInfo>("launch_game");
      applyProcessStatus(status);
      void refreshLogPath();
    } catch (error) {
      setLaunchError(formatError(error));
      void refreshProcessStatus();
      void refreshLogPath();
    }
  }, [applyProcessStatus, refreshLogPath, refreshProcessStatus]);

  const handleCustomDraftChange = useCallback((value: string) => {
    setCustomMode(true);
    setCustomDraft(value);
  }, []);

  const handleCustomModeSelect = useCallback(() => {
    setCustomMode(true);
    setCustomDraft((draft) => {
      const persisted = configRef.current?.memory.max_heap_mb;
      return draft.trim().length > 0 || persisted === undefined
        ? draft
        : String(persisted);
    });
  }, []);

  const processBusy =
    processStatus.status === "STARTING" || processStatus.status === "RUNNING";
  const installationReady = installationReport?.status === "READY";
  const hasCurrentScript =
    launchScript !== null &&
    config !== null &&
    launchScript.install_dir === config.game.install_dir &&
    launchScript.max_heap_mb === config.memory.max_heap_mb;
  const canLaunch =
    configStatus === "ready" &&
    installationReady &&
    hasCurrentScript &&
    !processBusy &&
    !isSaving &&
    !isGeneratingLaunchScript;
  const launchHint = processBusy
    ? processStatus.status === "STARTING"
      ? "Starting Project Zomboid through the generated Java launch script…"
      : "Project Zomboid is running through the generated Java launch script."
    : !installationReady
      ? "Select a valid Project Zomboid installation in Settings to enable launching."
      : !hasCurrentScript
        ? "A current launch script is required before the game can be launched."
        : "Launches Project Zomboid using the generated Java launch script.";

  return (
    <AppLayout page={page} onNavigate={setPage}>
      {configStatus === "loading" && (
        <div className="config-state">
          <p className="config-state__message">Loading configuration…</p>
        </div>
      )}

      {configStatus === "error" && (
        <div className="config-state">
          <h1 className="config-state__title">Configuration could not be loaded</h1>
          <p className="config-state__error" role="alert">
            {configError}
          </p>
          <p className="config-state__message">
            An existing configuration file, if any, was preserved unchanged. Fix the
            problem and try again.
          </p>
          <Button variant="primary" onClick={() => void loadConfig()}>
            Retry
          </Button>
        </div>
      )}

      {configStatus === "ready" && config !== null && (
        <>
          {page === "home" ? (
            <Home
              entries={logEntries}
              processStatus={processStatus}
              canLaunch={canLaunch}
              launchHint={launchHint}
              launchError={launchError}
              onLaunch={() => void handleLaunchGame()}
            />
          ) : (
            <Settings
              config={config}
              isSaving={isSaving}
              operationError={operationError}
              customDraft={customDraft}
              customMode={customMode}
              onCustomDraftChange={handleCustomDraftChange}
              onCustomModeSelect={handleCustomModeSelect}
              onSetMemory={handleSetMemory}
              onSetLaunchSettings={handleSetLaunchSettings}
              onResetSettings={handleResetSettings}
              installationReport={installationReport}
              isValidatingInstallation={isValidatingInstallation}
              hasValidatedInstallation={hasValidatedInstallation}
              installationError={installationError}
              onBrowseInstallDir={handleBrowseInstallDir}
              onRescanInstallation={handleRescanInstallation}
              launchScript={launchScript}
              launchScriptError={launchScriptError}
              isGeneratingLaunchScript={isGeneratingLaunchScript}
              currentLogPath={currentLogPath}
            />
          )}
        </>
      )}
    </AppLayout>
  );
}

export default App;
