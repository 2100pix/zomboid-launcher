// Mirrors src-tauri/src/installation/models.rs. "CHECKING" is a
// frontend-only display state used while a validation request is in flight.
export type InstallationStatus = "READY" | "WARNING" | "NOT_READY" | "NOT_CONFIGURED";

export type InstallationDisplayStatus = InstallationStatus | "CHECKING";

export interface ComponentCheck {
  name: string;
  relative_path: string;
  required: boolean;
  found: boolean;
  message: string;
}

export interface InstallationReport {
  status: InstallationStatus;
  install_dir: string | null;
  components: ComponentCheck[];
  message: string;
}
