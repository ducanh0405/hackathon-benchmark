# Kiến trúc Dashboard & Hợp đồng API — GL-Tech Nesting Benchmark

Tài liệu đặc tả kiến trúc đã chốt cho nền tảng Dashboard đặt tại `HKT-Benchmark-perfomance/dashboard/`:

- **Frontend:** React 19 + TypeScript + Vite + Tailwind CSS v4 (giao diện tối giản, hỗ trợ `VI | EN` và `Light / Dark`, Canvas 2D 60 fps cho tấm `6000 × 1500 mm`).
- **Local Backend API:** Node.js TypeScript (Express) — 1 runtime duy nhất (`Node 24 + pnpm`), REST JSON + SSE stream log realtime.
- **Rust Engine:** `target/release/gltech_rust_check.exe` (7 solver `shelf .. sparrow`, validator lưới `100 mm`, bổ sung cờ tùy chọn `--save-layouts` cho `bench`).
- **Lưu trữ:** Không dùng Database; đọc trực tiếp `results/*.csv`, `*.layouts/*.json`, `*.incumbents/*.json` kết hợp cache trên RAM.

---

## 1. Biểu đồ Kiến trúc Tổng thể & Luồng Dữ liệu

![Biểu đồ Kiến trúc Tổng thể & Luồng Dữ liệu](./architecture/01-system-architecture.png)

```mermaid
flowchart LR
    subgraph Client["Trình duyệt (React 19 + TS + Tailwind v4)"]
        Shell["App Shell (VI/EN · Light/Dark · Global Filters)"]
        OV["Overview (KPI · Ranking · Charts · Matrix)"]
        INSP["2D Inspector (Canvas 2D 6000x1500mm)"]
        RUN["Live Runner (Bench · Validate · Export)"]
        DIAG["Diagnostics (Timing · Overrun · Errors)"]
        Shell --> OV
        Shell --> INSP
        Shell --> RUN
        Shell --> DIAG
    end

    subgraph API["Local Backend API (Node TS + Express)"]
        Router["REST + SSE Router"]
        Parser["CSV 44-col & Layout Geometry Parser"]
        Cache["In-Memory Index Cache (TTL/Refresh)"]
        JobMgr["Single-Job Lock & Process Manager"]
        Router --> Parser
        Parser --> Cache
        Router --> JobMgr
    end

    subgraph Core["Rust Engine (HKT-Benchmark-perfomance)"]
        CLI["gltech_rust_check.exe (--release)"]
        Solvers["7 Solvers (shelf .. sparrow)"]
        Val["Validator (Grid 100mm · gap >= 1-1e-6)"]
        CLI --> Solvers
        CLI --> Val
    end

    subgraph Disk["Hệ thống File cục bộ (Source of Truth - No DB)"]
        Examples["examples/ & data/train/*.json"]
        Results["results/*.csv & *.layouts/*.json"]
        Inc["results/*.incumbents/*.json"]
    end

    OV & DIAG <-->|"GET /api/sources, /api/runs"| Router
    INSP <-->|"GET /api/layouts/:id, POST /api/layouts/inspect"| Router
    RUN <-->|"POST /api/bench/run + SSE /api/bench/jobs/:id/stream"| Router
    RUN <-->|"POST /api/validate, /evaluate, /normalize, /export-official"| Router

    Parser -->|"Read-only"| Results
    Parser -->|"Read-only"| Inc
    JobMgr -->|"Spawn subprocess"| CLI
    CLI -->|"Read input"| Examples
    CLI -->|"Write CSV + layouts"| Results
    CLI -->|"Write failed incumbent"| Inc
```

---

## 2. Biểu đồ Workflow & Luồng API Chi tiết

### Luồng A — Chạy Live Benchmark (`Run & Evaluate`) và soi ngay trên `2D Inspector`

![Luồng A - Chạy Live Benchmark và soi ngay trên 2D Inspector](./architecture/02-live-benchmark-workflow.png)

```mermaid
sequenceDiagram
    actor User as Người dùng
    participant UI as Dashboard UI
    participant API as Local API Server
    participant CLI as gltech_rust_check.exe
    participant FS as results/ (Disk)

    User->>UI: Chọn input + solvers + time_limit_ms + seed, bấm Run
    UI->>API: POST /api/bench/run (cấu hình chạy)
    API->>API: Kiểm tra Single-Job Lock (tránh chạy chồng CPU)
    API-->>UI: 202 Accepted (job_id)
    UI->>API: GET /api/bench/jobs/:id/stream (SSE)
    API->>CLI: Spawn bench --output results/run_X.csv --save-layouts
    loop Trong khi solver đang chạy
        CLI-->>API: stderr/stdout progress log
        API-->>UI: SSE event (log, elapsed_ms, status=running)
    end
    CLI->>FS: Ghi run_X.csv + run_X.layouts/*.json
    CLI-->>API: stdout BenchSummary JSON + exit code
    API->>API: Invalidate cache & re-index run_X.csv
    API-->>UI: SSE event (status=done, summary, csv_id)
    UI->>API: GET /api/runs?source=run_X.csv
    API-->>UI: Danh sách runs + Ranking (f64, hòa < 0.01 mm2)
    User->>UI: Click 1 ô trên Matrix/Ranking
    UI->>API: GET /api/layouts/:id
    API->>FS: Lazy-load file JSON (~400 KB - 1.5 MB)
    API-->>UI: Tọa độ mảnh + metrics + cảnh báo gap
    UI->>User: Render Canvas 2D 6000x1500 mm (60 fps)
```

### Luồng B — Bảng Hợp đồng API Cốt lõi (5 nhóm)

![Luồng B - Bảng Hợp đồng API Cốt lõi](./architecture/03-core-api-contract.png)

| Nhóm | Endpoint | Vai trò & Output |
|---|---|---|
| **Nguồn & Dữ liệu** | `GET /api/sources`, `GET /api/runs`, `POST /api/refresh` | Quét `results/*.csv`, gộp 44 cột, tính Ranking (`f64`, hòa `< 0.01 mm²`), trả lọc theo solver/status. |
| **Soi hình 2D** | `GET /api/layouts/:id`, `POST /api/layouts/inspect` | Lazy-load layout `official`/`internal` (hoặc file upload), tính diện tích/`used_length`/cảnh báo gap sát `1 mm`. |
| **Chạy Benchmark** | `GET /api/solvers`, `POST /api/bench/run`, `GET /api/bench/jobs/:id/stream`, `POST /api/bench/jobs/:id/cancel` | Lấy 7 solver từ Rust, chạy `bench` có khóa 1 job, stream log qua SSE, hỗ trợ hủy tiến trình an toàn. |
| **Kiểm & Xuất nộp** | `POST /api/validate`, `POST /api/evaluate`, `POST /api/normalize`, `POST /api/export-official` | Gọi thẳng CLI Rust thật (hỗ trợ `strict` và `drop-invalid`), tải file submission đã round-trip verify. |
| **Hệ thống** | `GET /api/health`, `GET /api/inputs` | Kiểm tra có binary `gltech_rust_check.exe` chưa, liệt kê file JSON trong `examples/` và `data/train/`. |
