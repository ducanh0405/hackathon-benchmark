# GL-Tech Nesting Bench

2D fabric-cutting validation, benchmarking engine (Rust CLI), and responsive 3-tab inspection dashboard (`Results` · `2D Inspector` · `Run New File`).

## Quick Start

```powershell
# 1. Build release Rust binary (target\release\gltech_rust_check.exe) + install dashboard deps
.\scripts\setup.ps1

# 2. Start Backend (:3001) + Frontend (:5173)
.\scripts\dev.ps1
```

Open **http://127.0.0.1:5173/** (`VI | EN`, `Light | Dark`, responsive across desktop, tablet, and mobile).

## Folder Map

| Folder | Role | Details |
| --- | --- | --- |
| `src/` | Rust validation, geometry, benchmark runner, and CLI binary | [src/README.md](src/README.md) |
| `src/solvers/` | Built-in 10 nesting algorithms & solver registry | [src/solvers/README.md](src/solvers/README.md) |
| `tests/` | Rust integration & contest-compliance test suites | [tests/README.md](tests/README.md) |
| `examples/` | Sample contest & generic input/solution JSON fixtures | [examples/README.md](examples/README.md) |
| `scripts/` | Windows PowerShell setup and dev launch scripts | [scripts/README.md](scripts/README.md) |
| `docs/` | Architecture diagrams, API contract, and compliance review | [docs/README.md](docs/README.md) |
| `dashboard/` | Web UI monorepo (`shared`, `backend`, `frontend`, `e2e`) | [dashboard/README.md](dashboard/README.md) |
| `data/` | Runtime inputs (`data/train/`, `data/uploads/`) *(gitignored)* | — |
| `results/` | Generated benchmark CSVs & `.layouts/` 2D outputs *(gitignored)* | — |
| `target/` | Cargo build artifacts (`gltech_rust_check.exe`) *(gitignored)* | — |

## Where Solvers & Execution Flow Live

1. **Web UI (`Run New File`):** Imports a `.json` problem via `POST /api/inputs/upload` (`data/uploads/`), then triggers `POST /api/bench/run`.
2. **Backend (`dashboard/backend/`):** `JobLockService` runs single-locked `gltech_rust_check.exe bench --save-layouts`, writing `<inputBase>-<YYYYMMDD-HHmmss>.csv` and `.csv.layouts/` into `results/`.
3. **Rust Engine (`src/`):** `src/main.rs` -> `src/benchmark/runner.rs` -> `src/benchmark/solver.rs` (`registry()`) -> `src/solvers/mod.rs` (`register_all`) dispatches the 10 registered solvers (`shelf`, `maxrects_bssf`, `greedy`, `blf`, `blf_multistart`, `blf_nfp`, `sparrow`, `hpfn`, `hybrid`, and optional `packingsolver`, where `sparrow` wraps `sparrow` + `jagua-rs` and `packingsolver` calls `python/adapter.py`).
4. **Hybrid & PackingSolver options:** `--solver hybrid` auto-selects 1, 2, or 3 lanes at thresholds of 4 and 12 logical CPUs (`HYBRID_MAX_CPUS=6`, `HYBRID_LANES=1|2|3`). If Python or `packingsolver==0.1.1397` is unavailable, `hybrid` falls back to `hpfn` -> `sparrow` and `--solver all` skips `packingsolver`. Install `python/requirements.txt` into `.venv` or set `PACKINGSOLVER_PYTHON`.

## Core CLI Commands

```powershell
cargo run --release -- list-solvers
cargo run --release -- bench --profile contest --input data\train\set_000000.json --solver all --seed 42 --time-limit-ms 15000 --safety-overhead-ms 300 --save-layouts --output results\run.csv
cargo run --release -- validate --profile contest --format official --input examples\contest_input.json --solution examples\contest_solution.json
cargo run --release -- evaluate --profile contest --format official --input examples\contest_input.json --solution examples\contest_solution.json
cargo run --release -- export-official --input examples\contest_input.json --solution examples\contest_internal_solution.json --output results\submission.json
```

## Contest Rules Summary

- **`contest` profile:** Sheet **6000 × 1500 mm**, up to **30** piece types, **40** pieces per set, minimum piece-to-piece gap **≥ 1 − 10⁻⁶ mm** (rigid fit error **≤ 10⁻⁶ mm**).
- **Scoring & Ranking:** `WA = L × W − Nf × A_set`; default mode is `strict` (any violation -> `WA = L × W`, `late_*` columns excluded; total WA delta `< 0.01 mm²` shares rank). Local checks carry `parity_verified: false` until verified against the official organizer checker.

## Verification

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
pnpm --dir dashboard typecheck
pnpm --dir dashboard test
```
