# `scripts/` — Setup & Launch Scripts

Windows PowerShell entrypoints for building and running the platform from the repository root.

- `setup.ps1` — Builds `target\release\gltech_rust_check.exe` (`cargo build --release`) and installs `dashboard/` dependencies (`pnpm install`).
- `dev.ps1` — Starts the live Backend (`:3001`) and Frontend (`:5173`) dev servers via `pnpm --dir dashboard dev`.
