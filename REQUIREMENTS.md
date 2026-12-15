# System Requirements & Setup

## Prerequisites (Windows 11 x64)

- **Rust Toolchain:** `1.91+` (`stable-x86_64-pc-windows-msvc`) + Visual Studio Build Tools (C++ linker)
- **Node.js:** `v24.11+`
- **pnpm:** `v11+`
- **Git:** `v2.50+`

> Note: Python is **not** required to run the Rust engine or the Dashboard.

---

## Quick Setup

Run from the repository root (`HKT-Benchmark-perfomance/`):

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\setup.ps1
```

This builds `target\release\gltech_rust_check.exe` and installs workspace dependencies under `dashboard\`.

---

## Run the Dashboard (Backend + Frontend)

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\dev.ps1
```

- **Frontend (Vite):** `http://localhost:5173`
- **Backend API (Express):** `http://localhost:3001/api` (check health at `GET /api/health`)

---

## Manual Verification Commands

```powershell
# Rust core
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release

# Dashboard workspace
pnpm --dir dashboard typecheck
pnpm --dir dashboard test
pnpm --dir dashboard build
```
