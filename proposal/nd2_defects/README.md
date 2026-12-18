# ND2: Phát hiện lỗi bề mặt và tạo vùng cấm

- **Người phụ trách:** Tấn Dũng
- **Mục tiêu:** Sinh ảnh lỗi bề mặt tổng hợp, trích xuất vùng lỗi thành đa giác `keep_out` (`"source": "cv"`) và đóng gói thành các file đầu vào chuẩn `input/2.0`.
- **Đầu vào:**
  - `proposal/fixtures/inputs/`
  - `proposal/contracts/examples/input_v2_keepout.json`
- **Đầu ra:**
  - 3 ảnh mẫu có lỗi bề mặt tổng hợp trong `proposal/nd2_defects/`.
  - 3 file JSON đầu vào trong `proposal/nd2_defects/` tuân thủ contract `input/2.0` (`proposal/contracts/input_v2.schema.json`).
- **Kết quả tối thiểu:**
  - [ ] 3 ảnh lỗi tổng hợp (synthetic defect images) kèm minh họa vùng nhận diện.
  - [ ] 3 file `input/2.0` chứa các vùng `keep_out` với `"source": "cv"` và mọi đỉnh đều nằm trong `[0, L] x [0, W]`.
- **Lệnh kiểm tra:**
  ```bash
  python proposal/contracts/check.py proposal/nd2_defects
  ```
