import { useState, type FormEvent } from "react";
import { openPath } from "@tauri-apps/plugin-opener";
import Button from "../components/ui/Button";
import Card from "../components/ui/Card";
import StatusBadge from "../components/ui/StatusBadge";
import Toggle from "../components/ui/Toggle";
import SectionHeader from "../components/common/SectionHeader";
import SettingRow from "../components/common/SettingRow";
import type { AppConfig } from "../types/config";
import type {
  InstallationDisplayStatus,
  InstallationReport,
} from "../types/installation";
import type { LaunchScriptInfo } from "../types/launch";
import "./Settings.css";

export const MEMORY_PRESETS: readonly number[] = [3072, 4096, 5072, 6144, 8192];

// Matches the Rust `u32` used for max_heap_mb.
const MAX_MEMORY_MB = 4294967295;

interface SettingsProps {
  config: AppConfig;
  isSaving: boolean;
  operationError: string | null;
  customDraft: string;
  customMode: boolean;
  onCustomDraftChange: (value: string) => void;
  onCustomModeSelect: () => void;
  onSetMemory: (memoryMb: number) => void;
  onSetLaunchSettings: (patch: {
    hideConsole?: boolean;
    minimizeOnLaunch?: boolean;
  }) => void;
  onResetSettings: () => void;
  installationReport: InstallationReport | null;
  isValidatingInstallation: boolean;
  hasValidatedInstallation: boolean;
  installationError: string | null;
  onBrowseInstallDir: () => void;
  onRescanInstallation: () => void;
  launchScript: LaunchScriptInfo | null;
  launchScriptError: string | null;
  isGeneratingLaunchScript: boolean;
  currentLogPath: string | null;
}

const INSTALLATION_STATUS_LABELS: Record<InstallationDisplayStatus, string> = {
  READY: "READY",
  WARNING: "WARNING",
  NOT_READY: "NOT READY",
  NOT_CONFIGURED: "NOT CONFIGURED",
  CHECKING: "CHECKING",
};

const INSTALLATION_STATUS_TONES: Record<
  InstallationDisplayStatus,
  "neutral" | "warning" | "success" | "danger"
> = {
  READY: "success",
  WARNING: "warning",
  NOT_READY: "danger",
  NOT_CONFIGURED: "neutral",
  CHECKING: "neutral",
};

function getCustomMemoryError(value: string): string | null {
  const trimmed = value.trim();
  if (trimmed.length === 0) {
    return "Enter a memory value in MB.";
  }
  if (!/^\d+$/.test(trimmed)) {
    return "Enter a positive whole number (MB).";
  }
  const parsed = Number(trimmed);
  if (parsed === 0) {
    return "Memory must be greater than 0 MB.";
  }
  if (!Number.isSafeInteger(parsed)) {
    return "Enter a smaller memory value.";
  }
  if (parsed > MAX_MEMORY_MB) {
    return `Enter a memory value no greater than ${MAX_MEMORY_MB} MB.`;
  }
  return null;
}

function parseCustomMemory(value: string): number | null {
  if (getCustomMemoryError(value) !== null) {
    return null;
  }
  return Number(value.trim());
}

export default function Settings({
  config,
  isSaving,
  operationError,
  customDraft,
  customMode,
  onCustomDraftChange,
  onCustomModeSelect,
  onSetMemory,
  onSetLaunchSettings,
  onResetSettings,
  installationReport,
  isValidatingInstallation,
  hasValidatedInstallation,
  installationError,
  onBrowseInstallDir,
  onRescanInstallation,
  launchScript,
  launchScriptError,
  isGeneratingLaunchScript,
  currentLogPath,
}: SettingsProps) {
  const [logsError, setLogsError] = useState<string | null>(null);

  const handleOpenLogs = async () => {
    if (!currentLogPath) {
      return;
    }
    setLogsError(null);
    try {
      await openPath(currentLogPath);
    } catch (error) {
      setLogsError(error instanceof Error ? error.message : String(error));
    }
  };
  const persistedMemoryMb = config.memory.max_heap_mb;
  const installDir = config.game.install_dir;
  const parsedCustomMb = parseCustomMemory(customDraft);
  const customError = customMode ? getCustomMemoryError(customDraft) : null;
  const displayStatus: InstallationDisplayStatus =
    isValidatingInstallation || !hasValidatedInstallation
      ? "CHECKING"
      : (installationReport?.status ?? "NOT_READY");

  const commitCustomMemory = () => {
    if (!customMode || isSaving || parsedCustomMb === null) {
      return;
    }
    if (parsedCustomMb !== persistedMemoryMb) {
      onSetMemory(parsedCustomMb);
    }
  };

  const handleCustomSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    commitCustomMemory();
  };

  return (
    <div className="settings-page">
      <header className="settings-page__header">
        <h1 className="settings-page__title">Settings</h1>
        <p className="settings-page__subtitle">
          Launcher configuration. Changes are saved automatically and restored on
          the next launch.{isSaving ? " Saving…" : ""}
        </p>
      </header>

      {operationError !== null && (
        <div className="settings-page__error-banner" role="alert">
          Failed to save settings: {operationError} Your previous saved
          configuration is unchanged.
        </div>
      )}

      <Card>
        <SectionHeader
          title="Game Installation"
          description="Select your Project Zomboid folder and check the components required by the Java launch method."
        />
        <SettingRow
          label="Installation directory"
          description="Current installation directory."
        >
          <span className="settings-page__path">{installDir ?? "Not configured"}</span>
          <Button
            disabled={isSaving || isValidatingInstallation}
            onClick={onBrowseInstallDir}
          >
            Browse Folder
          </Button>
        </SettingRow>
        <SettingRow
          label="Validation status"
          description="Result of the last installation check."
        >
          <StatusBadge tone={INSTALLATION_STATUS_TONES[displayStatus]}>
            {INSTALLATION_STATUS_LABELS[displayStatus]}
          </StatusBadge>
          <Button
            disabled={isSaving || isValidatingInstallation || !installDir}
            onClick={onRescanInstallation}
          >
            {isValidatingInstallation ? "Scanning…" : "Re-scan"}
          </Button>
        </SettingRow>

        {installationError !== null && (
          <p className="settings-page__error-banner" role="alert">
            {installationError}
          </p>
        )}

        {installationReport !== null && (
          <>
            <ul className="installation-checker">
              {installationReport.components.map((component) => (
                <li
                  key={component.relative_path}
                  className="installation-checker__item"
                >
                  <div className="installation-checker__text">
                    <span className="installation-checker__name">{component.name}</span>
                    <span className="installation-checker__path">
                      {component.relative_path}
                    </span>
                    <span className="installation-checker__message">
                      {component.message}
                    </span>
                  </div>
                  <StatusBadge tone={component.found ? "success" : "danger"}>
                    {component.found ? "Found" : "Missing"}
                  </StatusBadge>
                </li>
              ))}
            </ul>
            <p className="settings-page__installation-message">
              {installationReport.message}
            </p>
          </>
        )}
      </Card>

      <Card>
        <SectionHeader
          title="Launch Script"
          description="Generated automatically from your saved installation and memory settings. Generating the script does not launch the game."
        />
        <SettingRow
          label="Status"
          description="Whether a launch script has been generated from your saved settings."
        >
          <StatusBadge
            tone={
              isGeneratingLaunchScript
                ? "neutral"
                : launchScript
                  ? "success"
                  : "neutral"
            }
          >
            {isGeneratingLaunchScript
              ? "Generating"
              : launchScript
                ? "Generated"
                : "Not Generated"}
          </StatusBadge>
        </SettingRow>
        <SettingRow
          label="Script path"
          description="Location of the generated batch file."
        >
          <span className="settings-page__path settings-page__script-path">
            {launchScript ? launchScript.script_path : "Not generated yet"}
          </span>
        </SettingRow>
        <SettingRow
          label="Script memory"
          description="Memory value (-Xmx) represented by the generated script."
        >
          <span className="settings-page__value">
            {launchScript ? `${launchScript.max_heap_mb} MB` : "—"}
          </span>
        </SettingRow>
        {launchScriptError !== null && (
          <p className="settings-page__error-banner" role="alert">
            Launch script generation failed: {launchScriptError} The last
            successfully generated script, if any, was preserved unchanged and
            may not match your latest settings.
          </p>
        )}
      </Card>

      <Card>
        <SectionHeader
          title="Memory Configuration"
          description="Maximum Java heap size (-Xmx) allocated to the game. This is not total game RAM usage."
        />
        <div className="settings-page__presets" role="group" aria-label="Memory presets">
          {MEMORY_PRESETS.map((preset) => {
            const isActive = !customMode && persistedMemoryMb === preset;
            return (
              <button
                key={preset}
                type="button"
                className={`settings-page__preset${isActive ? " settings-page__preset--active" : ""}`}
                aria-pressed={isActive}
                disabled={isSaving}
                onClick={() => {
                  if (preset !== persistedMemoryMb) {
                    onSetMemory(preset);
                  }
                }}
              >
                {preset} MB
              </button>
            );
          })}
          <button
            type="button"
            className={`settings-page__preset${customMode ? " settings-page__preset--active" : ""}`}
            aria-pressed={customMode}
            disabled={isSaving}
            onClick={onCustomModeSelect}
          >
            Custom
          </button>
        </div>

        <form onSubmit={handleCustomSubmit}>
          <div className="settings-page__custom">
            <label className="settings-page__custom-label" htmlFor="custom-memory-input">
              Custom memory (MB)
            </label>
            <input
              id="custom-memory-input"
              className="settings-page__custom-input"
              type="text"
              inputMode="numeric"
              autoComplete="off"
              placeholder={String(persistedMemoryMb)}
              value={customDraft}
              disabled={!customMode || isSaving}
              aria-invalid={customError !== null}
              aria-describedby={customError ? "custom-memory-error" : "custom-memory-hint"}
              onChange={(event) => onCustomDraftChange(event.currentTarget.value)}
              onBlur={commitCustomMemory}
            />
            <Button
              type="submit"
              disabled={
                isSaving ||
                !customMode ||
                parsedCustomMb === null ||
                parsedCustomMb === persistedMemoryMb
              }
            >
              Apply
            </Button>
          </div>
        </form>
        {customError ? (
          <p className="settings-page__field-error" id="custom-memory-error" role="alert">
            {customError} This draft is not saved; the saved value stays at{" "}
            {persistedMemoryMb} MB.
          </p>
        ) : (
          <p className="settings-page__hint" id="custom-memory-hint">
            Sets the maximum Java heap allocation (-Xmx), not total game RAM usage.
            Press Enter, leave the field, or choose Apply to save a valid value.
          </p>
        )}
      </Card>

      <Card>
        <SectionHeader
          title="Launch Settings"
          description="Behavior around launching the game. These options have no effect yet."
        />
        <SettingRow
          label="Hide console window"
          description="Hide the game console window while playing. When off, the game runs in a visible console window (debug mode) and its output appears only in that window, not in the launcher log."
        >
          <Toggle
            checked={config.launch.hide_console}
            disabled={isSaving}
            ariaLabel="Hide console window"
            onChange={(checked) =>
              onSetLaunchSettings({ hideConsole: checked })
            }
          />
        </SettingRow>
        <SettingRow
          label="Minimize launcher when game starts"
          description="Minimize this launcher window when the game starts."
        >
          <Toggle
            checked={config.launch.minimize_on_launch}
            disabled={isSaving}
            ariaLabel="Minimize launcher when game starts"
            onChange={(checked) =>
              onSetLaunchSettings({ minimizeOnLaunch: checked })
            }
          />
        </SettingRow>
      </Card>

      <Card>
        <SectionHeader
          title="Basic Optimization"
          description="JVM configuration and optimization presets. Not available yet — no custom JVM options are applied."
        />
        <SettingRow
          label="JVM configuration"
          description="Additional Java virtual machine options passed to the game."
        >
          <input
            className="settings-page__text-input"
            type="text"
            value="Default — no custom JVM options"
            readOnly
            disabled
            aria-label="JVM configuration (not available yet)"
          />
        </SettingRow>
        <SettingRow
          label="Optimization presets"
          description="Preset JVM option sets. Presets are not available yet."
        >
          <StatusBadge>Not available</StatusBadge>
        </SettingRow>
        <SettingRow
          label="Restore default settings"
          description="Reset memory and launch settings to their defaults and save them."
        >
          <Button disabled={isSaving} onClick={onResetSettings}>
            Restore Default Settings
          </Button>
        </SettingRow>
      </Card>

      <Card>
        <SectionHeader
          title="Diagnostics"
          description="Game session logs and error information."
        />
        <SettingRow
          label="Game log location"
          description="Output captured from the most recent game session."
        >
          <span className="settings-page__path settings-page__script-path">
            {currentLogPath ?? "No game log yet"}
          </span>
          <Button disabled={!currentLogPath} onClick={() => void handleOpenLogs()}>
            Open Logs
          </Button>
        </SettingRow>
        {logsError !== null && (
          <p className="settings-page__error-banner" role="alert">
            Failed to open the game log: {logsError}
          </p>
        )}
        <SettingRow
          label="Error information"
          description="No launcher errors to display. Error reporting is not connected yet."
        >
          <StatusBadge>Not connected</StatusBadge>
        </SettingRow>
      </Card>

      <Card>
        <SectionHeader title="About" />
        <SettingRow label="Application">
          <span className="settings-page__value">Zomboid Launcher</span>
        </SettingRow>
        <SettingRow label="Version">
          <span className="settings-page__value">0.1.0</span>
        </SettingRow>
        <p className="settings-page__about-text">
          A desktop launcher for Project Zomboid. Configuration is stored locally
          on this computer and restored on the next launch. Game launching is not
          implemented yet.
        </p>
      </Card>
    </div>
  );
}
