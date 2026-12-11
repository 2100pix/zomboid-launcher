import CommandLog, { type LogEntry } from "../components/common/CommandLog";
import Button from "../components/ui/Button";
import type { ProcessInfo } from "../types/process";
import "./Home.css";

interface HomeProps {
  entries: readonly LogEntry[];
  processStatus: ProcessInfo;
  canLaunch: boolean;
  launchHint: string;
  launchError: string | null;
  onLaunch: () => void;
}

function statusLabel(status: ProcessInfo): string {
  switch (status.status) {
    case "STARTING":
      return "Starting…";
    case "RUNNING":
      return status.pid !== null ? `Running · PID ${status.pid}` : "Running";
    case "EXITED":
      return status.exit_code !== null
        ? `Exited · code ${status.exit_code}`
        : "Exited";
    case "FAILED":
      return "Failed";
    default:
      return "Idle";
  }
}

function buttonLabel(status: ProcessInfo): string {
  switch (status.status) {
    case "STARTING":
      return "STARTING...";
    case "RUNNING":
      return "GAME RUNNING";
    default:
      return "LAUNCH GAME";
  }
}

export default function Home({
  entries,
  processStatus,
  canLaunch,
  launchHint,
  launchError,
  onLaunch,
}: HomeProps) {
  return (
    <div className="home-page">
      <header className="home-page__header">
        <h1 className="home-page__title">Zomboid Launcher</h1>
        <span className="home-page__version">v0.1.0</span>
      </header>

      <CommandLog entries={entries} statusLabel={statusLabel(processStatus)} />

      <div className="home-page__actions">
        {launchError !== null && (
          <p className="home-page__error" role="alert">
            {launchError}
          </p>
        )}
        <Button
          variant="primary"
          className="home-page__launch"
          disabled={!canLaunch}
          onClick={onLaunch}
        >
          {buttonLabel(processStatus)}
        </Button>
        <p className="home-page__note">{launchHint}</p>
      </div>
    </div>
  );
}
