# `src/solvers/` — Nesting Algorithms

Contains the 10 nesting algorithms registered via `register_all()` in `mod.rs` (called by `crate::benchmark::solver::registry()`).

| Solver ID | File | Approach |
| --- | --- | --- |
| `shelf` | `shelf.rs` | Fast axis-aligned bounding-box shelf packing |
| `maxrects_bssf` | `maxrects.rs` | Maximal-Rectangles Best Short Side Fit |
| `greedy` | `greedy.rs` | Greedy placement heuristic across rotations |
| `blf` | `blf.rs` | Bottom-Left-Fill constructive placement |
| `blf_multistart` | `blf.rs` | Multi-start randomized Bottom-Left-Fill within deadline |
| `blf_nfp` | `nfp.rs` | Bottom-Left-Fill using No-Fit Polygons |
| `sparrow` | `sparrow.rs` | Strip-packing metaheuristic wrapping `sparrow` + `jagua-rs` crates (pinned in `Cargo.toml`) |
| `hpfn` | `hpfn.rs` | Periodic/hybrid tiling and placement solver |
| `hybrid` | `hybrid.rs` | Multi-lane coordinator combining `hpfn`, `packingsolver`, and `sparrow` with CPU affinity |
| `packingsolver` | `packingsolver.rs` | Optional persistent Python worker bridging `python/adapter.py` (`packingsolver==0.1.1397`) |

`common.rs` provides shared piece helpers, placement builders, and deadline checks; `affinity.rs` and `process.rs` support multi-lane CPU affinity and worker process management. To add a solver, implement `Solver` and register its factory inside `register_all()` in `mod.rs`.
