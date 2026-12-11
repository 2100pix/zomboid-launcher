import { useEffect, useRef } from "react";
import "./CommandLog.css";

export type LogLevel = "SYSTEM" | "INFO" | "WARN" | "ERROR" | "STDOUT" | "STDERR";

export interface LogEntry {
  level: LogLevel;
  message: string;
}

interface CommandLogProps {
  entries: readonly LogEntry[];
  /** Optional process-state label shown in the panel header. */
  statusLabel?: string;
}

/**
 * Terminal-style log panel. Entries are supplied by the caller (real backend
 * events at runtime) so this component stays a pure view.
 */
export default function CommandLog({ entries, statusLabel }: CommandLogProps) {
  const bodyRef = useRef<HTMLDivElement | null>(null);
  const nearBottomRef = useRef(true);

  // Follow new output only while the user is already near the bottom; never
  // yank the scroll position away from someone reading older lines.
  useEffect(() => {
    const body = bodyRef.current;
    if (body && nearBottomRef.current) {
      body.scrollTop = body.scrollHeight;
    }
  }, [entries]);

  const handleScroll = () => {
    const body = bodyRef.current;
    if (!body) {
      return;
    }
    nearBottomRef.current =
      body.scrollHeight - body.scrollTop - body.clientHeight < 40;
  };

  return (
    <div className="command-log">
      <div className="command-log__header">
        <span className="command-log__title">Command Log</span>
        <span className="command-log__state">
          {statusLabel ?? "Backend log not connected"}
        </span>
      </div>
      <div
        className="command-log__body"
        role="log"
        aria-label="Command log"
        ref={bodyRef}
        onScroll={handleScroll}
      >
        {entries.length === 0 ? (
          <p className="command-log__empty">No output yet. Launch the game to see its output here.</p>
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
