# Bảng tổng hợp kịch bản thực nghiệm (Input v2)

Các kịch bản được sinh từ mẫu rập thực tế trong `proposal/fixtures/inputs/` và tuân thủ tuyệt đối schema `input/2.0` (`proposal/contracts/input_v2.schema.json`).

| File kịch bản | Nhóm | Mẫu gốc | Kích thước L×W (mm) | Khóa góc / Canh sợi | Mức lỗi / Vùng cấm | Tỷ lệ diện tích lỗi (%) | Ghi chú |
| --- | --- | --- | --- | --- | --- | ---: | --- |
| `scenarios/sc01_free_w1500_set000025.json` | Baseline | `set_000025` | 6000×1500 | Tự do (không khóa) | Không lỗi (0 vùng) | 0.00% | Khổ vải chuẩn 1500mm, xoay tự do, không lỗi vải |
| `scenarios/sc02_width_w1200_set000525.json` | Khổ vải | `set_000525` | 6000×1200 | Tự do (không khóa) | Không lỗi (0 vùng) | 0.00% | Khổ vải hẹp 1200mm (vải dệt thoi/lụa khổ nhỏ) |
| `scenarios/sc03_width_w1600_set000245.json` | Khổ vải | `set_000245` | 6000×1600 | Tự do (không khóa) | Không lỗi (0 vùng) | 0.00% | Khổ vải rộng 1600mm (vải thời trang/denim) |
| `scenarios/sc04_width_w1800_set000763.json` | Khổ vải | `set_000763` | 6000×1800 | Tự do (không khóa) | Không lỗi (0 vùng) | 0.00% | Khổ vải đại 1800mm (vải dệt kim khổ lớn) |
| `scenarios/sc05_grain_0_180_w1500_set000025.json` | Khóa góc | `set_000025` | 6000×1500 | Khóa 2 chiều [0, 180] | Không lỗi (0 vùng) | 0.00% | Khóa canh sợi 2 chiều [0, 180] cho toàn bộ mảnh |
| `scenarios/sc06_grain_0_only_w1500_set000984.json` | Khóa góc | `set_000984` | 6000×1500 | Khóa 1 chiều [0] | Không lỗi (0 vùng) | 0.00% | Khóa 1 chiều [0] cho vải có tuyết/nhung/họa tiết một hướng |
| `scenarios/sc07_grain_mixed_w1500_set000245.json` | Khóa góc | `set_000245` | 6000×1500 | Hỗn hợp ([0, 180] / [0, 90, 180, 270]) | Không lỗi (0 vùng) | 0.00% | Khóa hỗn hợp: mảnh lớn [0, 180], mảnh phụ [0, 90, 180, 270] |
| `scenarios/sc08_defect_low_w1500_set000525.json` | Vùng cấm | `set_000525` | 6000×1500 | Tự do (không khóa) | Ít / nhỏ (1 vùng) | 0.44% | Lỗi ít/nhỏ: 1 vùng cấm từ CV (diện tích ~0.4% tấm) |
| `scenarios/sc09_defect_medium_w1500_set000763.json` | Vùng cấm | `set_000763` | 6000×1500 | Tự do (không khóa) | Trung bình (2 vùng) | 2.35% | Lỗi trung bình: 2 vùng cấm kết hợp CV + thủ công (~2.3% tấm) |
| `scenarios/sc10_defect_high_w1500_set000984.json` | Vùng cấm | `set_000984` | 6000×1500 | Tự do (không khóa) | Nhiều / lớn (4 vùng) | 6.64% | Lỗi nhiều/lớn: 4 vùng cấm gồm rách biên và loang màu (~6.6% tấm) |
| `scenarios/sc11_combined_w1200_grain_defect_set000025.json` | Kết hợp | `set_000025` | 6000×1200 | Khóa 2 chiều [0, 180] | Trung bình (2 vùng) | 2.93% | Khổ hẹp 1200mm + khóa canh sợi [0, 180] + 2 vùng lỗi trung bình |
| `scenarios/sc12_combined_w1800_nap_defect_set000245.json` | Kết hợp | `set_000245` | 6000×1800 | Khóa 1 chiều [0] | Nhiều / lớn (4 vùng) | 5.79% | Khổ đại 1800mm + khóa 1 chiều [0] + 4 vùng lỗi lớn |
