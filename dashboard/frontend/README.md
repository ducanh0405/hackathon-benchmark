# `dashboard/frontend/` (`@gltech/frontend`)

Responsive 3-tab React 19 + Tailwind CSS v4 frontend (`:5173`) supporting `VI | EN` and minimalist `Light | Dark` themes across Desktop, Tablet, and Mobile.

## Folders

- `src/app/` — Root `App.tsx` shell with responsive header and fixed mobile bottom tab bar (`Results`, `2D Inspector`, `Run New File`).
- `src/features/overview/` — KPI strip, sortable Solver Ranking (mobile cards + desktop table), Waste Area bar chart, and Input × Solver matrix (`OverviewView.tsx`).
- `src/features/inspector/` — Interactive HTML5 Canvas viewer with mouse + touch pinch/pan, gap alerts, Side-by-Side Diff Delta Strip, PNG export, and raw JSON download (`InspectorView.tsx`, `NestingCanvas.tsx`, `viewport.ts`).
- `src/features/runner/` — 3-step `Run New File` workflow: `.json` file import/dropzone -> solver & budget selector -> live SSE progress + saved path shortcuts (`RunnerView.tsx`).
- `src/api/` & `src/i18n/` & `src/components/` & `src/styles/` — REST client, `VI`/`EN` dictionaries, shared primitives, and `tokens.css`.
