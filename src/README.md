# `src/` — Rust Core Engine

Core library (`lib.rs`) and CLI binary (`main.rs` -> `gltech_rust_check.exe`).

## Modules

- `layout/` — Input schema (`Instance`, `Shape`, `Placement`, `Solution`) and JSON normalization.
- `validation/` — Exact polygon/circle geometry, `100 mm` broad-phase grid, `strict` & `drop-invalid` evaluators.
- `contest/` — Contest profile constraints (`6000 × 1500 mm`), official JSON export, and round-trip verification.
- `benchmark/` — CSV/JSONL benchmark `runner.rs` (`--save-layouts`, soft-deadline tracking, anytime `SolveContext`) and solver `registry()` in `solver.rs`.
- `solvers/` — All 7 built-in 2D nesting algorithms; see [solvers/README.md](solvers/README.md).
