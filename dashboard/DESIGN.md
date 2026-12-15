---
version: alpha
name: GL-Tech Nesting Bench
description: Swiss architectural minimalism for 2D irregular fabric cutting benchmarks and CAD sheet inspection.
colors:
  primary: "#1E40AF"
  on-primary: "#FFFFFF"
  secondary: "#475569"
  on-secondary: "#FFFFFF"
  accent: "#B45309"
  on-accent: "#FFFFFF"
  background: "#F8FAFC"
  foreground: "#0F172A"
  surface: "#FFFFFF"
  surface-muted: "#F1F5F9"
  border: "#CBD5E1"
  border-subtle: "#E2E8F0"
  success: "#047857"
  warning: "#B45309"
  danger: "#B91C1C"
  dark-background: "#0B1120"
  dark-surface: "#111827"
  dark-surface-muted: "#1E293B"
  dark-foreground: "#F1F5F9"
  dark-muted: "#94A3B8"
  dark-primary: "#60A5FA"
  dark-on-primary: "#0F172A"
  dark-border: "#334155"
typography:
  h1:
    fontFamily: "Be Vietnam Pro, Segoe UI, system-ui, sans-serif"
    fontSize: 1.5rem
    fontWeight: 700
    lineHeight: 1.25
  h2:
    fontFamily: "Be Vietnam Pro, Segoe UI, system-ui, sans-serif"
    fontSize: 1.0625rem
    fontWeight: 600
    lineHeight: 1.35
  body:
    fontFamily: "Be Vietnam Pro, Segoe UI, system-ui, sans-serif"
    fontSize: 0.875rem
    fontWeight: 400
    lineHeight: 1.55
  caption:
    fontFamily: "Be Vietnam Pro, Segoe UI, system-ui, sans-serif"
    fontSize: 0.75rem
    fontWeight: 400
    lineHeight: 1.45
  mono:
    fontFamily: "JetBrains Mono, Cascadia Code, Consolas, monospace"
    fontSize: 0.8125rem
    fontWeight: 500
    lineHeight: 1.45
rounded:
  sm: 4px
  md: 6px
  lg: 8px
spacing:
  xs: 4px
  sm: 8px
  md: 16px
  lg: 24px
  xl: 32px
---

## Overview

GL-Tech Nesting Bench follows an **Operate-mode Swiss architectural minimalism** direction: a calm, dense engineering workspace where raw geometry, `tabular-nums` precision, and hairline grid discipline take precedence over decoration.

## Surface & Color Discipline

- **Light Mode (Default):** Crisp cool off-white canvas (`#F8FAFC`) paired with flat pure-white cards (`#FFFFFF`), `1px` hairline borders (`#E2E8F0` / `#CBD5E1`), and deep charcoal ink (`#0F172A`) for maximum contrast (`> 14:1`).
- **Dark Mode (Minimalist Toggle):** Deep slate canvas (`#0B1120`), flat surface (`#111827`), high-contrast off-white ink (`#F1F5F9`), and accessible cobalt blue (`#60A5FA`) so long sessions remain glare-free while preserving `>= 4.5:1` WCAG AA contrast.
- **Cobalt Accent (`#1E40AF`):** Reserved strictly for active navigation indicators, primary actions (`Run Benchmark`), selected 2D sheet pieces, and best-ranked solver bars.
- **Semantic Status:** Emerald (`#047857`) for `STRICT VALID` / `OK`; Amber (`#B45309`) for `TIMEOUT` / tight gap warnings (`< 1.05 mm`); Crimson (`#B91C1C`) for `INVALID` / geometry violations (`< 1 - 1e-6 mm`).

## Typography & Data Hierarchy

- **Be Vietnam Pro** handles UI navigation, Vietnamese diacritics, section titles, and bilingual `VI | EN` labels with crisp legibility.
- **JetBrains Mono** with `font-variant-numeric: tabular-nums` aligns all `WA (mm²)`, `Utilization %`, `solve_ms`, and coordinate readouts down to `10⁻⁶ mm`.

## Signature Move

The **2D Fabric Nesting Sheet Inspector** anchors the workbench: a CAD-accurate `6000 × 1500 mm` viewport with bottom-left `(0,0)` origin, millimeter rulers, optional `100 mm` broad-phase grid, `used_length_mm` boundary, `end_remnant` hatch, and interactive `gap` diagnostics.
