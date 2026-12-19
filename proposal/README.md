# Không gian làm việc Proposal

Thư mục này dùng để chuẩn bị nội dung đề xuất (proposal) và các kết quả tối thiểu cho bài toán cắt vải mở rộng, hoàn toàn độc lập với code thi đấu (không viết production code tại đây).

## Cài đặt môi trường

```bash
pip install -r proposal/requirements.txt
```

## Cấu trúc thư mục

- `proposal/contracts/`: Các JSON Schema (`input_v2`, `layout_v2`, `cut_path`, `prediction`), file ví dụ (`examples/`) và công cụ kiểm tra (`check.py`).
- `proposal/fixtures/`: Dữ liệu mẫu dùng chung, chỉ đọc. `e9_summary.csv`: 100 lượt chạy solver `hybrid` (seed 42, 110 s mỗi file) trên 100 file train chọn ngẫu nhiên; `inputs/` và `layouts/`: 5 file trong số đó (layout chưa có trường `schema`, `check.py` sẽ SKIP).
- `proposal/nd1_constraints/`: Kịch bản ràng buộc (khóa thớ vải, vùng cấm `keep_out`).
- `proposal/nd2_defects/`: Phát hiện lỗi tổng hợp thành vùng cấm `keep_out`.
- `proposal/nd3_cost_predictor/`: Dự đoán số bộ, phế liệu, thời gian cắt và chi phí.
- `proposal/nd4_cut_path/`: Tối ưu thứ tự cắt (NN + 2-opt) giảm quãng đường chạy không tải.
- `proposal/nd5_integration/`: Thiết kế mockup, sơ đồ pipeline và tổng hợp proposal.

## Quy tắc làm việc

1. **Quản lý contract:** Các schema trong `proposal/contracts/` do trưởng nhóm quản lý; chỉ thay đổi thông qua trưởng nhóm và phải tăng phiên bản schema.
2. **Phân quyền ghi file:** Mỗi thành viên chỉ tạo và chỉnh sửa file bên trong thư mục nội dung (`nd1`..`nd5`) được phân công.
3. **Độc lập dữ liệu đầu vào:** Chỉ đọc đầu vào từ `proposal/fixtures/` hoặc `proposal/contracts/examples/`; không đọc trực tiếp thư mục của thành viên khác (trừ `nd5` ở bước tổng hợp cuối).
4. **Kiểm tra trước khi commit:** Luôn chạy lệnh sau để xác thực toàn bộ file JSON trong thư mục của bạn trước mỗi lần commit:
   ```bash
   python proposal/contracts/check.py proposal/<thu_muc_cua_ban>
   ```
5. **Dữ liệu chưa có thì mock:** giá vải, tốc độ dao, ảnh lỗi thật... chưa có thì tự giả định cho phù hợp proposal và ghi rõ là giả định.
6. **Không chạm code thi đấu:** Mọi công việc proposal tuyệt đối không chỉnh sửa mã nguồn solver trong `src/`.
