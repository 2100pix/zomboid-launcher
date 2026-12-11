import type { ReactNode } from "react";
import "./StatusBadge.css";

type StatusTone = "neutral" | "warning" | "success" | "danger";

interface StatusBadgeProps {
  tone?: StatusTone;
  children: ReactNode;
}

export default function StatusBadge({ tone = "neutral", children }: StatusBadgeProps) {
  return <span className={`status-badge status-badge--${tone}`}>{children}</span>;
}
