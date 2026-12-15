import type { ReactNode } from "react";

export function Panel({
  children,
  className = "",
}: {
  children: ReactNode;
  className?: string;
}) {
  return (
    <section
      className={`rounded-lg border border-[var(--border)] bg-[var(--surface)] ${className}`}
    >
      {children}
    </section>
  );
}

export function StatusPill({ status }: { status: string }) {
  const s = status.toLowerCase();
  let cls = "bg-[var(--surface-muted)] text-[var(--fg-muted)] border-[var(--border)]";
  if (s === "ok" || s === "valid" || s === "completed") {
    cls = "bg-[var(--success-soft)] text-[var(--success)] border-transparent";
  } else if (s === "timeout" || s === "warning" || s === "running") {
    cls = "bg-[var(--accent-soft)] text-[var(--accent)] border-transparent";
  } else if (
    s === "invalid" ||
    s === "invalid_layout" ||
    s === "solver_error" ||
    s === "input_error" ||
    s === "evaluation_error" ||
    s === "failed"
  ) {
    cls = "bg-[var(--danger-soft)] text-[var(--danger)] border-transparent";
  }

  return (
    <span
      className={`inline-flex items-center rounded px-2 py-0.5 text-xs font-semibold uppercase tracking-wide border ${cls}`}
    >
      {status}
    </span>
  );
}

export function formatNumber(val: number | null | undefined, digits = 2): string {
  if (val === null || val === undefined || !Number.isFinite(val)) return "—";
  return val.toLocaleString("en-US", {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  });
}

export function formatInt(val: number | null | undefined): string {
  if (val === null || val === undefined || !Number.isFinite(val)) return "—";
  return Math.round(val).toLocaleString("en-US");
}
