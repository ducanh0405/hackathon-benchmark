# Toolpath travel-distance comparison

Thứ tự mảnh được xác định bằng centroid (tâm với hình tròn); rapid distance được đo bằng tổng các đoạn thẳng ngắn nhất giữa ứng viên trên biên của từng cặp mảnh liên tiếp. Hình tròn lấy 12 điểm đều trên chu vi; C1 dùng bán kính 50 mm. Phần trăm giảm tính so với thứ tự gốc.

| Tên file | Số mảnh | Quãng chạy không tải gốc (mm) | Sau Nearest Neighbor (mm) | Giảm NN (%) | Sau 2-opt (mm) | Giảm 2-opt (%) |
|---|---:|---:|---:|---:|---:|---:|
| run-1.json | 1269 | 2707739.99 | 34998.65 | 98.71% | 32862.03 | 98.79% |
| run-4.json | 21 | 49.78 | 35.25 | 29.20% | 23.65 | 52.49% |
