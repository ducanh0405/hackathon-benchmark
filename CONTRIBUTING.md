# Contributing & Engineering Standards

This repository hosts two integrated layers for the **GL-Tech IT Hackathon 2026 — 2D Irregular Fabric Cutting** benchmark:

1. **Rust Core (`src/`, `tests/`, `examples/`, `Cargo.toml`)** — Geometry validation, contest rule enforcement, official submission I/O, benchmark runner, and 7 built-in solvers (`shelf`, `maxrects_bssf`, `greedy`, `blf`, `blf_multistart`, `blf_nfp`, `sparrow`).
2. **Benchmark Dashboard (`dashboard/`)** — Local full-stack web workspace (`shared/`, `backend/`, `frontend/`) for ranking analysis, 2D sheet inspection, live Rust CLI execution, and diagnostics.

---

## 1. Repository Boundaries

- **Keep Rust core stable:** Do not relocate `src/`, `tests/`, `Cargo.toml`, or `bench-sparrow.ps1`. Any Rust change must stay surgical and backwards-compatible with existing CLI flags and CSV output.
- **Keep generated artifacts out of Git:** Never commit `target/`, `data/`, `results/`, `dashboard/node_modules/`, `dashboard/**/dist/`, `.impeccable/`, or untracked `.agent/skills/` additions.
- **No database:** Filesystem (`results/*.csv`, `*.layouts/*.json`, `*.incumbents/*.json`) is the single source of truth.
- **Language rule:** All source code, identifiers, comments, tests, and technical docs are written in **English**. The Dashboard UI supports live **`VI | EN`** switching via `dashboard/frontend/src/i18n/`.

---

## 2. Rust Core Rules

1. Run these checks from the repository root before finishing any Rust edit:
   - `cargo fmt --check`
   - `cargo clippy --all-targets -- -D warnings`
   - `cargo test`
   - `cargo build --release`
2. Strictly respect `options.deadline` inside solver loops (`benchmark::runner` penalizes even 1 ms overrun with `WA = L × W`).
3. Keep inner geometry collision loops allocation-free.
4. Keep the 44-column benchmark CSV schema backwards-compatible; optional artifact flags (such as `--save-layouts`) must default to `false`.

---

## 3. Dashboard & Auto-Dispatch Architecture

```text
dashboard/
├── shared/src/           # Shared TypeScript contracts (benchmark, layout, functions)
├── backend/src/
│   ├── config/           # paths.ts, runPresets.ts (pure preset & CLI argv builders)
│   ├── services/         # rustCli.ts, csvStore.ts, geometry.ts, jobLock.ts
│   ├── functions/        # *.fn.ts feature modules + registry.ts (auto-dispatch)
│   ├── app.ts            # Express app factory (mounts FUNCTION_REGISTRY)
│   └── index.ts          # Server entrypoint
└── frontend/src/
    ├── app/              # App shell, navigation tabs, global filter state
    ├── api/              # Typed HTTP + SSE client
    ├── i18n/             # Bilingual VI / EN dictionaries
    ├── components/ui/    # Minimalist UI primitives
    └── features/         # overview/ · inspector/ · runner/ · diagnostics/
```

### Adding a New Backend Function (2 Steps)
1. Create or update a module in `dashboard/backend/src/functions/<group>.fn.ts` exporting `FunctionSpec` descriptors (`id`, `group`, `method`, `path`, `summary`, `execute`).
2. Add the descriptors to `FUNCTION_REGISTRY` in `dashboard/backend/src/functions/registry.ts`. `mountFunctionRegistry` automatically wires Express routing, uniform JSON error handling, and `GET /api/capabilities`.

### Adding or Modifying Run Presets
- Define presets in `dashboard/backend/src/config/runPresets.ts`. Never hardcode CLI flags inside route handlers or UI components.

---

## 4. Engineering Discipline (Ponytail + Karpathy + TDD)

1. **Think Before Coding:** Surface assumptions and check callers before modifying shared interfaces.
2. **Smallest Complete Change:** Solve the exact requirement without speculative wrappers, dead flags, or unused dependencies.
3. **Surgical Changes:** Touch only files needed for the task; do not reformat or refactor unrelated working code.
4. **Test-First & Goal-Driven:** Write failing Vitest/Cargo tests for parsers, geometry transforms, tie-breaking (`< 0.01 mm²` in `f64`), presets, and API routes before or alongside implementation.
5. **Honest Reporting:** Only mark checks `Verified` after running them on the final edit.

---

## 5. UI & Git Hygiene

- Follow `dashboard/PRODUCT.md`, `dashboard/DESIGN.md`, and `dashboard/design-system/gl-tech-nesting-bench/MASTER.md`.
- Maintain WCAG AA contrast (`>= 4.5:1`), keyboard focus visibility, `prefers-reduced-motion`, and `tabular-nums` alignment in both Light and Dark themes.
- Never run `git commit` or `git push` unless explicitly ordered by the user in the active conversation, and never bypass git hooks.
