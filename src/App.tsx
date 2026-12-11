import { useState } from "react";
import AppLayout from "./components/layout/AppLayout";
import type { Page } from "./components/layout/Sidebar";
import Home from "./pages/Home";
import Settings, {
  DEFAULT_SETTINGS,
  type LauncherSettingsState,
} from "./pages/Settings";

function App() {
  const [page, setPage] = useState<Page>("home");
  // Local session state only — settings are not persisted yet.
  const [settings, setSettings] = useState<LauncherSettingsState>(DEFAULT_SETTINGS);

  const updateSettings = (patch: Partial<LauncherSettingsState>) => {
    setSettings((previous) => ({ ...previous, ...patch }));
  };

  return (
    <AppLayout page={page} onNavigate={setPage}>
      {page === "home" ? (
        <Home />
      ) : (
        <Settings settings={settings} onChange={updateSettings} />
      )}
    </AppLayout>
  );
}

export default App;
