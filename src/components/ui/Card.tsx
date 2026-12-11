import type { ReactNode } from "react";
import "./Card.css";

interface CardProps {
  children: ReactNode;
  className?: string;
}

export default function Card({ children, className = "" }: CardProps) {
  return <section className={`card${className ? ` ${className}` : ""}`}>{children}</section>;
}
