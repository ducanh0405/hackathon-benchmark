# GL-Tech Hackathon Rust Benchmark

Khung benchmark kiểm và chấm layout cắt vải theo cùng một bộ quy tắc cho mọi solver. Chạy từ thư mục chứa `Cargo.toml` bằng Rust stable. Trên Windows, dùng toolchain MSVC và giữ dataset train bên ngoài repository.

## Kiểm và chấm layout mẫu

```powershell
cargo run --release -- normalize examples/input.json
cargo run --release -- validate examples/input.json examples/solution.json
cargo run --release -- evaluate examples/input.json examples/solution.json
cargo run --release -- list-solvers
```

`normalize` kiểm schema và hình học đầu vào, rồi in JSON có thể đọc lại với kích thước, ID, số lượng và thứ tự đỉnh gốc. Layout mẫu đạt 1 bộ, WA 189 mm², tỷ lệ sử dụng 5,5% và chiều dài dùng 9 mm. `validate` và `evaluate` trả lỗi có mã và chỉ số set hoặc placement, tính từ 0. `evaluate` trả metric khi layout qua hết các bước kiểm.

## Định dạng nghiệm nội bộ

`sets` chứa các bộ hoàn chỉnh. Mỗi set có mảng `placements`. Mỗi placement chứa `piece_id`, `rotation_deg` và `translation_mm` dạng `[x, y]`. Chiều `x` ứng với `L`. Góc dương quay ngược chiều kim đồng hồ. Để lấy vị trí thế giới, trừ đỉnh đầu tiên của hình gốc khỏi mỗi đỉnh, xoay rồi cộng `translation_mm`. `translation_mm` chính là vị trí đặt đỉnh đầu tiên. Mỗi set phải có đúng số bản sao của từng loại mảnh.

Mọi mảnh phải nằm trong tấm và cách mọi mảnh khác ít nhất 1 mm, kể cả giữa các set. Validator dùng dung sai tuyệt đối `10⁻⁹ mm` cho biên và ngưỡng khe, và cho phép mảnh chạm biên tấm. `waste_area_mm2` là diện tích tấm trừ diện tích các bộ hoàn chỉnh. Layout rỗng có 0 bộ, dùng chiều dài 0 và có WA bằng diện tích tấm. Schema nghiệm, dung sai và quy tắc chấm toàn bộ layout là quy ước benchmark nội bộ, chờ đối chiếu checker BTC. Hình học v1 dùng đa giác. Mở rộng hình tròn sẽ dùng bán kính và tâm làm gốc cục bộ khi schema được xác nhận.

## Tích hợp solver và chạy batch

Cài `Solver` cho adapter, chuyển nghiệm của thuật toán thành `Solution`, rồi đăng ký tên và hàm tạo tại `registry()` trong `src/solver.rs`. Registry hiện trống. Test batch dùng solver giả. Sau khi có adapter, chạy một solver bằng `--solver tên`, lặp cờ để chọn nhiều tên hoặc dùng riêng `--solver all`.

```powershell
cargo run --release -- bench --input 'D:\GLTechBench\ITHackathon\train' --solver all --seed 42 --time-limit-ms 10000 --output results\benchmark.csv
```

`bench` chạy các file JSON trực tiếp trong thư mục hoặc một file được chỉ định. CSV ghi một dòng cho mỗi cặp input–solver, kể cả lượt lỗi. Input được đọc một lần, với thời gian đọc và chuẩn hóa được ghi lại trên mỗi dòng của input đó. Thời gian solve gồm khởi tạo adapter, còn thời gian kiểm và chấm được đo riêng. Pha chưa chạy và metric chưa tính để trống. Dùng đường dẫn CSV mới cho mỗi batch.

Adapter có trách nhiệm kiểm tra `SolveOptions.deadline` trong khi chạy. Runner đánh dấu `timeout` khi adapter báo hết giờ hoặc trả về quá hạn. Nếu cần cưỡng chế deadline, bước tiếp theo là chạy adapter trong tiến trình con. Mã thoát `0` báo thành công, `1` báo layout hoặc lượt benchmark lỗi, và `2` báo lỗi cấu hình, đọc hoặc ghi ở cấp lệnh.

```powershell
cargo fmt --check
cargo clippy --all-targets
cargo test
```
