# ND4: Tối ưu lộ trình cắt

- **Người phụ trách:** Quang Dũng
- **Mục tiêu:** Áp dụng thuật toán Nearest Neighbor (NN) kết hợp 2-opt trên các layout có sẵn để rút ngắn quãng đường đầu cắt di chuyển không tải (`idle_mm`).
- **Đầu vào:**
  - `proposal/fixtures/layouts/`
  - `proposal/contracts/examples/layout_v2.json`
  - `proposal/contracts/examples/cut_path.json`
- **Đầu ra:**
  - Các file kết quả lộ trình cắt JSON trong `proposal/nd4_cut_path/` tuân thủ contract `cut_path/2.0` (`proposal/contracts/cut_path.schema.json`).
  - Bảng so sánh `idle_mm` giữa thứ tự gốc, NN và 2-opt.
- **Kết quả tối thiểu:**
  - [ ] Chạy tối ưu NN + 2-opt trên 5 file layout trong `proposal/fixtures/layouts/`.
  - [ ] Bảng so sánh `idle_mm` (thứ tự gốc vs NN vs 2-opt) trên cả 5 file.
  - [ ] Toàn bộ file JSON đầu ra đạt chuẩn `cut_path/2.0`.
- **Lệnh kiểm tra:**
  ```bash
  python proposal/contracts/check.py proposal/nd4_cut_path
  ```
