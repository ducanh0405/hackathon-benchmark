# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

Vite + React 19 + TypeScript + Tailwind CSS v4 + Node.js Express TypeScript API

## Users

Algorithm engineers and hackathon competitors evaluating 2D irregular fabric cutting solvers (`shelf`, `maxrects_bssf`, `greedy`, `blf`, `blf_multistart`, `blf_nfp`, `sparrow`) on `gltech_rust_check` during local development and contest submission verification.

## Product Purpose

Provide a fast, minimal engineering workbench to compare solver waste area (`WA_mm2`), utilization, timing breakdowns, and inspect exact 2D polygon/circle fabric layouts (`6000 × 1500 mm`, `gap >= 1 mm`, `epsilon = 1e-6 mm`), while letting engineers run live benchmarks and validate/export official submissions locally.

## Positioning

Unlike generic BI dashboards, GL-Tech Nesting Bench pairs IEEE-754 contest tie-breaking (`< 0.01 mm²` on `f64` totals) and 5-phase Rust timing diagnostics directly with an interactive bottom-left `(0,0)` CAD-accurate 2D fabric sheet inspector and live Rust CLI execution over a filesystem-first source of truth (no database).

## Operating Context

Localhost workstation (`Windows 11 x64`, `Node 24`, `Rust stable`). Engineers run CLI benchmarks into `results/` or invoke `Live Runner` directly from the browser, inspect outputs in `VI` or `EN`, and export official contest JSON submissions.

## Capabilities and Constraints

- Read-only indexing of `results/*.csv`, batch directories, uploaded CSVs, and optional externally mounted result folders (never mutating external `phuc/` directories).
- 44-column CSV metric parity (`late_*` metrics excluded from official rankings).
- Lazy-loaded 2D Canvas inspector supporting `official` and `internal` JSON formats, `100 mm` broad-phase grid overlay, `used_length_mm` / `end_remnant_area_mm2`, `gap < 1.05 mm` inspection, side-by-side comparison, and PNG export.
- Single-job lock during live `gltech_rust_check.exe bench` execution with SSE log streaming and safe cancellation.
- Strict bilingual parity (`VI | EN`) and minimalist `Light | Dark` themes.

## Evidence on Hand

- Real 44-column CSV schema in `src/benchmark/runner.rs`
- Real contest geometry rules in `src/contest/rules.rs` and `src/validation/validate.rs`
- Official and internal example fixtures in `examples/`
- Local checker parity flag explicitly marked `parity_verified: false` until tested against the organizer checker.
