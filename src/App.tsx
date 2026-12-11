import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import AppLayout from "./components/layout/AppLayout";
import type { Page } from "./components/layout/Sidebar";
import Button from "./components/ui/Button";
import Home from "./pages/Home";
import Settings, { MEMORY_PRESETS } from "./pages/Settings";
import type { AppConfig } from "./types/config";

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

  const configRef = useRef<AppConfig | null>(null);
  const updateQueueRef = useRef<Promise<void>>(Promise.resolve());
  const pendingUpdatesRef = useRef(0);

  const applyConfig = useCallback((next: AppConfig) => {
    configRef.current = next;
    setConfig(next);
  }, []);

  const loadConfig = useCallback(async () => {
    setConfigStatus("loading");
    setConfigError(null);
    try {
      const result = await invoke<AppConfig>("get_app_config");
      applyConfig(result);
      setConfigStatus("ready");
    } catch (error) {
      setConfigStatus("error");
      setConfigError(formatError(error));
    }
  }, [applyConfig]);

  useEffect(() => {
    void loadConfig();
  }, [loadConfig]);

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
      void runConfigUpdate(() =>
        invoke<AppConfig>("set_memory_allocation", { memoryMb }),
      );
    },
    [runConfigUpdate],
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
    void runConfigUpdate(() => invoke<AppConfig>("reset_app_settings"));
  }, [runConfigUpdate]);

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
            <Home />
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
            />
          )}
        </>
      )}
    </AppLayout>
  );
}

export default App;
