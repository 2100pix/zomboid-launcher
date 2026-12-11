import type { ReactNode } from "react";
import Sidebar, { type Page } from "./Sidebar";
import "./AppLayout.css";

interface AppLayoutProps {
  page: Page;
  onNavigate: (page: Page) => void;
  children: ReactNode;
}

export default function AppLayout({ page, onNavigate, children }: AppLayoutProps) {
  return (
    <div className="app-layout">
      <Sidebar page={page} onNavigate={onNavigate} />
      <main className="app-layout__main">{children}</main>
    </div>
  );
}
