# ND1: Bố trí cắt với ràng buộc thực tế

- **Người phụ trách:** Quang Dũng
- **Mục tiêu:** Chạy các kịch bản ràng buộc (khóa hướng thớ `allowed_rotations`, vùng cấm `keep_out`) trên bộ dữ liệu mẫu để so sánh số bộ đạt được khi có và không có ràng buộc.
- **Đầu vào:**
  - `proposal/fixtures/inputs/`
  - `proposal/contracts/examples/input_v2_free.json`
  - `proposal/contracts/examples/input_v2_grain.json`
  - `proposal/contracts/examples/input_v2_keepout.json`
- **Đầu ra:**
  - Các file kết quả JSON trong `proposal/nd1_constraints/` tuân thủ contract `layout/2.0` (`proposal/contracts/layout_v2.schema.json`).
  - Bảng so sánh số bộ (`sets`) và 1 hình minh họa layout đã kiểm chứng.
- **Kết quả tối thiểu:**
  - [ ] Chạy đủ kịch bản khóa thớ vải (`grain lock`) và vùng cấm (`keep_out`) trên dữ liệu trong `proposal/fixtures/inputs/`.
  - [ ] Bảng thống kê `sets` khi có và không có ràng buộc.
  - [ ] 1 hình ảnh layout minh họa đã được kiểm tra hợp lệ.
  - [ ] Toàn bộ file JSON đầu ra đạt chuẩn `layout/2.0`.
- **Lệnh kiểm tra:**
  ```bash
  python proposal/contracts/check.py proposal/nd1_constraints
  ```
