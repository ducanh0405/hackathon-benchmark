# ND5: Tích hợp hệ thống và tổng hợp Proposal

- **Người phụ trách:** Minh Đức (thư mục duy nhất được phép đọc đầu ra của các thành viên khác)
- **Mục tiêu:** Thiết kế mockup giao diện, vẽ sơ đồ pipeline hệ thống và tổng hợp toàn bộ kết quả từ ND1–ND4 thành bản proposal hoàn chỉnh.
- **Đầu vào:**
  - `proposal/README.md` và `proposal/contracts/examples/`
  - Đầu ra đã kiểm tra hợp lệ từ `proposal/nd1_constraints/`, `proposal/nd2_defects/`, `proposal/nd3_cost_predictor/`, `proposal/nd4_cut_path/` (chỉ đọc ở giai đoạn tổng hợp cuối).
- **Đầu ra:**
  - Các file mockup giao diện, sơ đồ pipeline và tài liệu tổng hợp proposal lưu trong `proposal/nd5_integration/`.
- **Kết quả tối thiểu:**
  - [ ] Mockup các màn hình chính của hệ thống (nhập bản vẽ + lỗi vải, dự đoán chi phí, xem layout & lộ trình cắt).
  - [ ] Sơ đồ kiến trúc pipeline liên kết dữ liệu qua các contract `input/2.0` -> `layout/2.0` -> `cut_path/2.0` và `prediction/2.0`.
  - [ ] Bản proposal tổng hợp đầy đủ số liệu và hình ảnh từ ND1–ND4.
- **Lệnh kiểm tra:**
  ```bash
  python proposal/contracts/check.py proposal/nd5_integration
  ```
