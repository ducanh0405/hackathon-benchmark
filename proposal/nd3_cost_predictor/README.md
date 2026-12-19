# ND3: Dự đoán chi phí và sản lượng cắt

- **Người phụ trách:** Minh Phú
- **Mục tiêu:** Trích xuất đặc trưng từ dữ liệu đầu vào và huấn luyện mô hình dự đoán số bộ, diện tích phế liệu, thời gian cắt và chi phí; đánh giá k-fold so với baseline `sets_hat = floor(0.84 * n_max)`.
- **Đầu vào:**
  - `proposal/fixtures/inputs/` (trích xuất đặc trưng hình học)
  - `proposal/fixtures/e9_summary.csv` (nhãn `complete_sets`, `waste_area_mm2`)
  - `proposal/fixtures/layouts/` (cách xếp dùng để ước tính chi phí, thay cho layout của ND1 để không phải chờ)
  - `proposal/contracts/examples/prediction.json`
  - *Lưu ý:* Bộ đầy đủ 100 file đầu vào lấy từ dataset công khai `github.com/miqua2308/ITHackathon` (không commit vào repo này).
- **Đầu ra:**
  - Các file kết quả dự đoán JSON trong `proposal/nd3_cost_predictor/` tuân thủ contract `prediction/2.0` (`proposal/contracts/prediction.schema.json`).
  - Bảng kết quả sai số k-fold so sánh với baseline.
  - Bộ kịch bản thử (input v2: nhiều khổ vải, khóa góc, vùng cấm) đặt trong `proposal/nd3_cost_predictor/scenarios/`, tất cả qua `check.py`.
- **Kết quả tối thiểu:**
  - [ ] Bộ đặc trưng trích xuất từ `proposal/fixtures/inputs/` khớp nhãn trong `proposal/fixtures/e9_summary.csv`.
  - [ ] Bảng đánh giá k-fold thể hiện sai số mô hình so với baseline `sets_hat = floor(0.84 * n_max)`.
  - [ ] Toàn bộ file JSON đầu ra đạt chuẩn `prediction/2.0`.
- **Lệnh kiểm tra:**
  ```bash
  python proposal/contracts/check.py proposal/nd3_cost_predictor
  ```
