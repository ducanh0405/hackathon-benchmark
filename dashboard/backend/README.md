# `dashboard/backend/` (`@gltech/backend`)

Express TypeScript server (`:3001`) that indexes `results/*.csv`, serves 2D layout geometry, and executes `target/release/gltech_rust_check.exe` safely under a single-job lock.

## Folders

- `src/config/` — Repository path resolution (`paths.ts`) and run preset/CLI argument builders (`runPresets.ts`).
- `src/functions/` — Auto-registered REST endpoints (`system.fn.ts`, `runs.fn.ts`, `layouts.fn.ts`, `benchmark.fn.ts`, `checker.fn.ts`) mounted by `registry.ts`.
- `src/services/` — Core runtime services: `csvStore.ts` (ranking & CSV scanner), `geometry.ts` (piece metrics & `100 mm` grid gaps), `jobLock.ts` (single-job runner + SSE stream), and `rustCli.ts`.
- `src/tests/` — Vitest + Supertest API & unit suites (`npm --prefix dashboard/backend test`).

## Key Endpoints

- `GET /api/runs`, `POST /api/refresh` — Ranking and run matrix from `results/`.
- `GET /api/layouts/:id`, `GET /api/layouts/:id/raw` — 2D geometry inspection & raw JSON download.
- `POST /api/inputs/upload` — Validates and saves imported `.json` problems into `data/uploads/`.
- `POST /api/bench/run`, `GET /api/bench/jobs/:id/stream`, `POST /api/bench/jobs/:id/cancel` — Live benchmark execution.
