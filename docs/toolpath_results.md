# Toolpath travel-distance comparison

Mỗi mảnh dùng một pierce point duy nhất; coordinate descent cập nhật pierce point theo hai láng giềng. 2-opt tối ưu chi phí khoảng cách biên thực tế, hội tụ hoàn toàn với tối đa 200 mảnh và dùng danh sách láng giềng cục bộ cho layout lớn hơn. Cột Sau 2-opt chỉ tính rapid giữa các mảnh; chặng từ home được báo riêng. Hình tròn lấy 12 điểm đều trên chu vi; bán kính lấy từ file input. Phần trăm giảm tính so với thứ tự gốc.

Ảnh `docs/toolpath_run1_comparison.png` dùng layout `results/input-20261220-223832.csv.layouts/run-1.json` với 21 mảnh.

| Tên file | Số mảnh | Quãng chạy không tải gốc (mm) | Sau Nearest Neighbor (mm) | Giảm NN (%) | Sau 2-opt (mm) | Giảm 2-opt (%) | Điểm hạ dao đầu (x, y) | Home → Start (mm) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| run-1.json | 21 | 79.09 | 53.95 | 31.79% | 41.24 | 47.86% | (0.02, 0.00) | 0.02 |
