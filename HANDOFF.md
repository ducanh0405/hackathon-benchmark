# HANDOFF — Phase P4 (Sparrow / `jagua-rs`)

## 1. Các file đã tạo/sửa và trạng thái hiện tại

Đội `/teamwork` đã dừng trước khi chỉnh sửa code P4; working tree hiện tại giữ nguyên toàn bộ kết quả hoàn chỉnh của **Phase P3** (chưa commit lên trên `2518925`):

- **Tạo mới:** `src/solvers/nfp.rs` (`BlfNfpSolver` đăng ký tên `"blf_nfp"`).
- **Đã sửa:**
  - `src/solvers/blf.rs`, `src/solvers/common.rs`, `src/solvers/greedy.rs`, `src/solvers/mod.rs` (tối ưu `blf`/`blf_multistart`, thêm `DEADLINE_GUARD = 200 ms`, `piece_idx`, đăng ký 6 solver: `shelf`, `maxrects_bssf`, `greedy`, `blf`, `blf_multistart`, `blf_nfp`).
  - `src/validation/geometry.rs` (bổ sung `PlacedShape::clears` thoát sớm).
  - `tests/cli.rs`, `tests/solvers.rs` (bổ sung test chữ U/L, hỗn hợp đa giác–tròn, deadline ngắn).
- **Trạng thái build & test:**
  - `cargo check --all-targets`: **Pass** (0 lỗi, 0 cảnh báo).
  - `cargo test`: **Pass 59/59** test chủ động, 0 lỗi, 1 ignored (`published_training_dataset` cần `GLTECH_TRAIN_DIR`).

## 2. Những đầu việc chưa hoàn thành (Phase P4)

- **`src/solvers/blf.rs`:** Bỏ giới hạn cắt 35% ngân sách ở Lượt 1 trong `BlfMultiStartSolver` để Lượt 1 chạy hết khả năng dưới `options.deadline` (qua `past_deadline`), phần dư mới chia cho Lượt 2–10.
- **`Cargo.toml`:** Khai báo `sparrow` và `jagua-rs = "2.0.0"` khóa theo commit `6186a79ecc33ba74a4b559b74eb68910c830e073` (`https://github.com/JeroenGar/sparrow`).
- **`src/solvers/sparrow.rs` & `src/solvers/mod.rs`:**
  - Triển khai `SparrowSolver` đăng ký tên `"sparrow"`.
  - Warm-start nhanh (`maxrects_bssf` hoặc `blf` giới hạn ngắn) lấy $N_{\text{start}}$, sau đó lặp `target = best_sets + 1 ..= N_upper` với `demand = target * quantity_i`, `min_item_separation = 1.0001`, `reflection_axes = []`.
  - Bù biên chính xác cho `jagua-rs`, dựng lại đỉnh `f64` gốc qua `RigidTransform`, hỗ trợ hình tròn, và nối `SolutionListener::report` + `Terminator` tuân thủ `options.deadline`.
- **Kiểm thử & Smoke Benchmark:** Cập nhật `"sparrow"` trong `tests/cli.rs` và `tests/solvers.rs`; thêm 3 unit test chuyên biệt cho `sparrow` (chạm 4 mép tấm, đa giác lõm + hình tròn, deadline ngắn); chạy smoke test `--release` trên `data/train/set_000000.json` (`--solver sparrow --time-limit-ms 15000`, mục tiêu vượt mốc 24 bộ của `maxrects_bssf`).

## 3. Các quyết định kỹ thuật & lưu ý quan trọng

- **Bù biên & tọa độ `jagua-rs`:** `jagua-rs` có thể nở mảnh $g/2$ và thu hẹp biên dải $g/2$ theo `min_item_separation = g` (`1.0001 mm`). Cần đọc `src/probs/spp/` của `jagua-rs` để chốt đúng mức bù chiều cao dải (`W + m`) và vectơ dịch ngược về `[0, L] × [0, W]` sao cho mảnh gốc chạm được cả 4 mép tấm mà không rớt `out_of_bounds`.
- **Khôi phục `f64` & hình tròn:** Tuyệt đối không lấy đỉnh `f32` của `jagua-rs` làm đầu ra; phải dùng `RigidTransform` trên đỉnh `f64` gốc từ `Instance`. Nếu Sparrow/jagua-rs chỉ hỗ trợ đa giác, xấp xỉ hình tròn bằng đa giác đều **ngoại tiếp** (bán kính `r / cos(π/k)`) khi giải rồi kiểm tra lại tâm hình tròn gốc qua `PlacedShape::clears` và `validate.rs`.
- **Soft-deadline nghiêm ngặt:** `benchmark::runner` phạt `WA = L × W` ngay cả khi `elapsed` chỉ lố `1 ms` (đã gồm thời gian `publish()`). Giữ `DEADLINE_GUARD = 200 ms` cho `Terminator` và truyền `--safety-overhead-ms 300` khi chạy `bench`.
- **Môi trường Windows:** Linker MSVC nằm ở `D:\VSBuildTools` (không thấy trong sandbox hạn chế); khi dùng AI/CLI cần chạy `cargo build`, `cargo test` và tải git crate từ môi trường có MSVC + mạng.
- **Mốc đối chứng hiện có:** Trên `data/sample_30` (`10s`), `blf` đạt **480 bộ** (67,16%) vs `maxrects_bssf` **445 bộ** (62,43%); trên `data/train/set_000000.json`, `maxrects_bssf` đạt 24 bộ và `blf` đạt 25 bộ.

## 4. Lệnh chạy kiểm tra tiếp theo ngay khi mở phiên mới

```powershell
git status --short
cargo check --all-targets
cargo test
cargo run --release -- list-solvers
cargo run --release -- bench --profile contest --input data/train/set_000000.json --solver maxrects_bssf --solver blf --seed 42 --time-limit-ms 5000 --safety-overhead-ms 300 --output results\handoff_smoke.csv
```
