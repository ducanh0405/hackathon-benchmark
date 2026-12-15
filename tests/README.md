# `tests/` — Rust Test Suites

Integration and compliance tests for the Rust CLI and solvers.

- `geometry_validation.rs` — Polygon/circle gap checks, boundary tolerance, and grid vs brute-force broad-phase parity.
- `contest_compliance.rs` — Official contest schema validation, scoring, and optional `--ignored` full training dataset check (`GLTECH_TRAIN_DIR`).
- `benchmark.rs` — Runner execution, soft-deadline timing, CSV output, and `--save-layouts` generation.
- `cli.rs` — End-to-end CLI subcommand tests (`validate`, `evaluate`, `export-official`, `bench`).
- `solvers.rs` — Sanity tests across registered nesting solvers.

Run with `cargo test` from the repository root.
