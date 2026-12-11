import CommandLog, { type LogEntry } from "../components/common/CommandLog";
import Button from "../components/ui/Button";
import "./Home.css";

// Frontend placeholder output only — no backend is connected yet.
const PLACEHOLDER_ENTRIES: readonly LogEntry[] = [
  { level: "SYSTEM", message: "Launcher initialized." },
  { level: "SYSTEM", message: "Waiting for game configuration..." },
  { level: "INFO", message: "Game launch module is not connected." },
];

export default function Home() {
  return (
    <div className="home-page">
      <header className="home-page__header">
        <h1 className="home-page__title">Zomboid Launcher</h1>
        <span className="home-page__version">v0.1.0</span>
      </header>

      <CommandLog entries={PLACEHOLDER_ENTRIES} />

      <div className="home-page__actions">
        <Button variant="primary" className="home-page__launch" disabled>
          LAUNCH GAME
        </Button>
        <p className="home-page__note">
          Game launching will be available in a future implementation phase.
        </p>
      </div>
    </div>
  );
}
