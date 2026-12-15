# GL-Tech Hackathon Rust Benchmark

Khung kiểm và chấm layout cắt vải cho IT Hackathon 2026. Chạy từ thư mục chứa `Cargo.toml` bằng Rust stable. Trên Windows, dùng toolchain MSVC. Dataset train có thể nằm ngoài repo hoặc trong `data/train/`, thư mục Git bỏ qua.

## Cấu trúc mã nguồn

- `src/layout/` đọc input và định nghĩa `Instance`, `Shape`, `Placement` và `Solution`.
- `src/validation/` xử lý hình học, kiểm layout và tính điểm.
- `src/contest/` chứa quy tắc cuộc thi và định dạng JSON nộp bài.
- `src/benchmark/` chứa runner, registry và giao diện solver.
- `src/main.rs` là điểm vào CLI. `src/lib.rs` khai báo các module của thư viện.

## Chạy input và nghiệm mẫu

```powershell
# Mẫu hình học nhỏ
cargo run --release -- evaluate examples/input.json examples/solution.json --profile generic

# Đọc dữ liệu train của BTC từ thư mục ngoài repo
$train = 'D:\GLTechBench\ITHackathon\train'
cargo run --release -- normalize (Join-Path $train 'set_000000.json') --profile contest

# Kiểm và chấm nghiệm theo schema nộp bài
cargo run --release -- validate --profile contest --format official --input examples/contest_input.json --solution examples/contest_solution.json
cargo run --release -- evaluate --profile contest --format official --input examples/contest_input.json --solution examples/contest_solution.json

# Xuất một nghiệm nội bộ đã qua cửa kiểm tra nghiêm ngặt
New-Item -ItemType Directory -Force results | Out-Null
cargo run --release -- export-official --input examples/contest_input.json --solution examples/contest_internal_solution.json --output results\submission.json
```

`normalize`, `validate` và `evaluate` mặc định dùng profile `generic`. `validate` và `evaluate` mặc định đọc format `internal`. `export-official` luôn dùng profile `contest`, mặc định in JSON ra stdout và chỉ ghi file mới nếu truyền `--output`. Lệnh xuất kiểm tra layout nội bộ, sau đó đọc và kiểm tra lại chính chuỗi JSON sẽ xuất. Mẫu hỗn hợp ở trên cho 1 bộ, WA khoảng 8.982.546,018366 mm² và tỷ lệ sử dụng khoảng 0,001939331293.

## Quy tắc và định dạng

- Profile `contest` yêu cầu tấm **6000 × 1500 mm**, tối đa **30 loại** và **40 mảnh** trong một bộ. Đa giác đơn có **3–256** đỉnh theo thứ tự ngược chiều kim đồng hồ. Tọa độ đầu vào có độ phân giải tối đa 6 chữ số sau dấu thập phân. Ký pháp mũ và số 0 thừa được xét theo giá trị chính xác của số JSON. Hình tròn có bán kính nguyên **≥ 1 mm**. Train chỉ có đa giác. Các trường hợp chung có cả hình tròn.
- Profile `generic` cho phép kích thước dương khác, bán kính dương không nguyên và giữ mẫu hình học nhỏ với dung sai `10⁻⁹ mm`. Cả hai profile giữ thứ tự và tọa độ đỉnh gốc. Contest từ chối danh sách lặp đỉnh đầu ở cuối. Generic giữ đỉnh đóng này khi serialize và chỉ bỏ nó khỏi vòng dùng để tính hình học.
- Nghiệm nộp bài là `{"placements":[{"set_id":1,"piece_id":"C1","center":[260,50]}]}`. Một mảnh đa giác dùng `vertices` theo đúng số lượng và thứ tự đầu vào. `set_id` dùng để nhóm mảnh, và exporter đánh số từ 1. `{"placements":[]}` là nghiệm hợp lệ với 0 bộ. Adapter dùng format nội bộ `sets` với `piece_id`, `rotation_deg`, `translation_mm`. Tịnh tiến ánh xạ đỉnh đầu tiên của đa giác hoặc tâm hình tròn đến tọa độ đặt.
- Validator contest khớp một phép quay thuận và tịnh tiến theo tất cả cặp đỉnh, rồi kiểm sai số Euclid lớn nhất **≤ 10⁻⁶ mm**. Kiểm biên và khoảng cách trên hình đã khớp, với dung sai biên **10⁻⁶ mm** và khoảng cách chấp nhận **≥ 1 − 10⁻⁶ mm**. Hình tròn dùng tâm và bán kính thật. Cho phép chạm biên vải. Mọi cặp mảnh đều phải đủ khoảng cách, kể cả giữa các bộ.
- `waste_area_mm2` là `L × W − Nf × A_set` với diện tích hình tròn `πr²`. `utilization_ratio` nằm trong `[0,1]`, và `utilization_pct` là tỷ lệ nhân 100. Chiều dài sử dụng và diện tích phần vải dư cuối tấm là số liệu phụ. Nếu diện tích chiếm vượt quá diện tích tấm ngoài sai số làm tròn số học, evaluator báo lỗi. So sánh tổng WA chưa làm tròn với ngưỡng hòa **chênh lệch < 0,01 mm²**.

## Benchmark và thời gian

`list-solvers` liệt kê các solver đã đăng ký trong `src/solvers/mod.rs`. `bench` mặc định dùng profile `contest` với ngân sách **120.000 ms** mỗi lượt. Dùng `--profile generic` cho benchmark mẫu hình học.

`--solver hybrid` tự chọn 1, 2 hoặc 3 làn với các ngưỡng 4 và 12 CPU logic. Dùng `HYBRID_MAX_CPUS=6` để đo cấu hình 4 CPU PackingSolver + 2 CPU HPFN/Sparrow trên Windows. `HYBRID_LANES` nhận 1, 2 hoặc 3 trong giới hạn số CPU khả dụng. Hybrid dùng HPFN → Sparrow khi thiếu Python hoặc `packingsolver==0.1.1397`. Cài package từ `python/requirements.txt` vào `.venv` hoặc chỉ định Python bằng `PACKINGSOLVER_PYTHON`.

```powershell
cargo run --release -- list-solvers
cargo run --release -- bench --profile contest --input $train --solver all --seed 42 --time-limit-ms 120000 --safety-overhead-ms 500 --commit (git rev-parse --short HEAD) --run-label train-01 --output results\run01.csv
```

`bench` nhận một file hoặc các file JSON trực tiếp trong một thư mục. Mỗi đường dẫn là một lượt input, kể cả khi hai file có nội dung giống nhau. Lặp `--solver tên` để chọn nhiều solver. Các tên trùng chỉ chạy một lần. CSV dùng đường dẫn mới và có một dòng cho mỗi cặp input–solver. JSON tổng hợp trên stdout báo số lượt theo trạng thái, tỷ lệ hợp lệ và timeout, cùng tổng WA theo solver. Input lỗi được ghi riêng và loại khỏi tổng điểm vì thiếu instance hợp lệ.

Chế độ `shared_input_local` đo `parse_ms` một lần cho mỗi file, rồi dùng lại instance cho mọi solver. `solve_ms` gồm khởi tạo adapter và chạy solver, đã trừ thời gian đo ở các pha kiểm, serialize và chấm ứng viên công bố trong lúc solve. `solver_elapsed_ms` là thời gian solve gồm cả các pha đó. `validate_ms` gồm kiểm layout nội bộ, đọc và kiểm lại JSON xuất. `serialize_ms` đo tạo JSON, `evaluate_ms` đo tính metric. `wall_time_ms` đo thời gian thực của riêng cặp sau khi đã parse chung, trước khi ghi kết quả ra đĩa. `attributed_local_ms` cộng thêm `parse_ms` để áp ngân sách địa phương cho mỗi cặp.

Adapter kiểm tra `SolveOptions.deadline`; runner dành trước `--safety-overhead-ms` và trừ thời gian parse khi tính deadline. Adapter có thể công bố ứng viên bằng `solve_with_incumbent`. Runner giữ ứng viên đã xác minh có nhiều bộ nhất. Nếu lượt thất bại sau đó, JSON của ứng viên được giữ trong thư mục `<csv>.incumbents` và đường dẫn được ghi vào CSV. Điểm của lượt lỗi vẫn theo chính sách phạt. Adapter bị treo cần cơ chế tiến trình con và hủy tiến trình, hiện còn chờ triển khai. Với web BTC, cần đo riêng thời gian từ gửi input đến tải output theo giải thích của BTC (`client_submit_to_download_ms`) và thời gian xử lý request phía server. CSV CLI chỉ có số đo cục bộ.

## Soft deadline, anytime và thống kê tổng hợp

Deadline hiện là **soft**: không có hard timeout, solver không bị ngắt. Solver chạy xong rồi runner mới đo. Nếu `solver_elapsed_ms` vượt ngân sách, dòng CSV có `status=timeout` và điểm chính thức bị phạt (WA = L × W). Kết quả muộn vẫn được chấm riêng ở các cột `overrun_ms`, `late_valid`, `late_complete_sets`, `late_waste_area_mm2`. Các cột `late_*` **không** vào tổng điểm. Solver treo vô hạn sẽ treo cả lượt `bench`; hard timeout bằng tiến trình con để sau.

`SolveContext` (trong `src/benchmark/solver.rs`) giữ nghiệm hợp lệ tốt nhất theo thời gian thực. `offer` kiểm tra nghiệm và chạy round-trip chính thức. `record_valid` ghi nghiệm đã kiểm. `should_stop` và `time_left` báo deadline. CSV có `first_valid_ms` và `incumbent_found_ms`. Mỗi cặp input–solver chạy đúng một lần.

JSON tổng hợp theo solver thêm `total_complete_sets`, `mean_utilization_ratio`, `solve_ms_mean/median/max`, `overrun_runs` và mảng `ranking` theo tổng WA (tổng chênh `< 0,01 mm²` cùng hạng).

## Chế độ chấm và kiểm tra va chạm

`evaluate --scoring-mode strict` là mặc định: một vi phạm bất kỳ thì cả bài bị tính WA = L × W. `--scoring-mode drop-invalid` chỉ để chẩn đoán, đếm các bộ không bị liên đới vi phạm và cho `parity_verified: false`. Va chạm giữa hai bộ làm cả hai bộ bị liên đới. Tổng benchmark luôn theo `strict`.

Validator dùng lưới đều 100 mm làm broad-phase. Hộp bao mỗi mảnh nới `0.5 + ε` mm mỗi phía và mảnh phủ quá 4096 ô được so với mọi mảnh khác. Lưới chỉ lọc cặp để nhanh hơn, không đổi kết quả hợp lệ; `BroadPhase::BruteForce` là bản đối chiếu O(N²) dùng trong test. `verify_official_roundtrip` và `verify_internal_roundtrip` (trong `src/contest/io.rs`) kiểm tra lại đúng chuỗi JSON sẽ nộp.

## Chấm bảo thủ và đối chiếu checker BTC

Validator nghiêm ngặt từ chối toàn bộ nghiệm nếu có đặt sai hoặc thiếu mảnh. Báo cáo chẩn đoán đánh dấu cả hai bộ khi chúng va chạm. Benchmark áp chính sách `conservative_whole_test` với WA bằng diện tích tấm cho nghiệm lỗi hoặc timeout. Tài liệu BTC có mô tả cả loại bộ lỗi lẫn phạt toàn bài. Số bộ không phát hiện lỗi trong báo cáo là chẩn đoán, với luật chấm từng bộ vẫn cần xác minh. Timing được báo riêng, chưa dùng để suy ra thứ hạng chung cuộc.

**Chờ đối chiếu checker BTC.** Khi có checker chính thức, chạy cùng input và JSON trên hai công cụ rồi ghi lại quyết định, bộ bị loại, Nf và WA. Dùng các ca mẫu hỗn hợp, rỗng, thiếu mảnh, lỗi schema, va chạm khác bộ, tiếp xúc biên, khe quanh epsilon và đỉnh nhiễu quanh ngưỡng rigid fit. Dùng cùng dữ liệu thời gian để xác minh cách phạt timeout và tie-break. Bộ test hiện tại kiểm theo bản chép quy tắc trong tài liệu review. [Tài liệu review](docs/GLTech_Codex_Contest_Compliance_Review.md)

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
$env:GLTECH_TRAIN_DIR = $train
cargo test --test contest_compliance published_training_dataset -- --ignored --nocapture
```
