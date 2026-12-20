# Toolpath travel-distance comparison

Thứ tự mảnh khởi tạo bằng centroid (tâm với hình tròn), sau đó chọn tuyến NN + 2-opt có tổng khoảng cách biên nhỏ nhất, bao gồm chặng từ home tới điểm hạ dao đầu tiên. Cột Sau 2-opt chỉ tính rapid giữa các mảnh; chặng từ home được báo riêng. Hình tròn lấy 12 điểm đều trên chu vi; bán kính lấy từ file input. Phần trăm giảm tính so với thứ tự gốc.

Ảnh `docs/toolpath_run1_comparison.png` dùng layout `results/contest_input-20261219-145702.csv.layouts/run-1.json` với 1011 mảnh.

| Tên file | Số mảnh | Quãng chạy không tải gốc (mm) | Sau Nearest Neighbor (mm) | Giảm NN (%) | Sau 2-opt (mm) | Giảm 2-opt (%) | Điểm hạ dao đầu (x, y) | Home → Start (mm) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| run-1.json | 1269 | 2707739.99 | 34998.65 | 98.71% | 30599.64 | 98.87% | (50.01, 304.59) | 308.67 |
| run-4.json | 21 | 49.78 | 35.25 | 29.20% | 23.65 | 52.49% | (0.09, 0.00) | 0.09 |
| results/contest_input-20261219-145702.csv.layouts/run-1.json | 1011 | 452216.11 | 25944.70 | 94.26% | 24389.00 | 94.61% | (223.00, 0.00) | 223.00 |
