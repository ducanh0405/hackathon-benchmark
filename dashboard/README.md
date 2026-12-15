# `dashboard/` — Minimalist 3-Tab Web Platform

Responsive web dashboard for running benchmarks, comparing solver rankings, and inspecting 2D nested layouts (`Results` · `2D Inspector` · `Run New File`).

## Packages

- `shared/` — Shared TypeScript contracts (`@gltech/shared`); see [shared/README.md](shared/README.md).
- `backend/` — Express + Node TypeScript API orchestrating `gltech_rust_check.exe` and `results/`; see [backend/README.md](backend/README.md).
- `frontend/` — React 19 + Vite + Tailwind v4 responsive UI (`:5173`); see [frontend/README.md](frontend/README.md).
- `e2e/` — Playwright real-browser test suites; see [e2e/README.md](e2e/README.md).
- `DESIGN.md` & `PRODUCT.md` — Active design tokens, typography (`Be Vietnam Pro` + `JetBrains Mono`), and product guidelines.

## Common Commands

```powershell
pnpm --dir dashboard dev        # Backend (:3001) + Frontend (:5173)
pnpm --dir dashboard typecheck  # TypeScript check across all packages
pnpm --dir dashboard test       # Backend + Frontend Vitest suites
pnpm --dir dashboard build      # Production build
pnpm --dir dashboard test:e2e   # Playwright Chrome E2E suite (requires dev server running)
```
