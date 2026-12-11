import "./CommandLog.css";

export type LogLevel = "SYSTEM" | "INFO" | "WARN" | "ERROR";

export interface LogEntry {
  level: LogLevel;
  message: string;
}

interface CommandLogProps {
  entries: readonly LogEntry[];
}

/**
 * Terminal-style log panel.
 * Entries are passed in as props so a future backend phase can feed real
 * stdout/stderr events into this component without changing its layout.
 */
export default function CommandLog({ entries }: CommandLogProps) {
  return (
    <div className="command-log">
      <div className="command-log__header">
        <span className="command-log__title">Command Log</span>
        <span className="command-log__state">Placeholder — backend not connected</span>
      </div>
      <div className="command-log__body" role="log" aria-label="Command log">
        {entries.length === 0 ? (
          <p className="command-log__empty">No log output yet.</p>
        ) : (
          entries.map((entry, index) => (
            <div className="command-log__line" key={`${entry.level}-${index}`}>
              <span className={`command-log__level command-log__level--${entry.level.toLowerCase()}`}>
                [{entry.level}]
              </span>{" "}
              <span className="command-log__message">{entry.message}</span>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
