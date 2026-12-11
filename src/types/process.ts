// Mirrors src-tauri/src/process/models.rs.

export type ProcessStatus = "IDLE" | "STARTING" | "RUNNING" | "EXITED" | "FAILED";

export interface ProcessInfo {
  session_id: number;
  status: ProcessStatus;
  pid: number | null;
  exit_code: number | null;
  message: string;
}

export type GameLogStream = "SYSTEM" | "STDOUT" | "STDERR";

export interface GameLogPayload {
  stream: GameLogStream;
  message: string;
  session_id: number;
}
