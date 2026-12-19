# Báo cáo kết quả Vai trò Dữ liệu — ND1 (Chuẩn hóa kịch bản) & ND3 (Dự báo sản lượng và chi phí cắt)

- **Người phụ trách:** Minh Phú
- **Thư mục làm việc:** `proposal/nd3_cost_predictor/`
- **Mục tiêu:**
  1. **ND1:** Chuẩn hóa bộ kịch bản thực nghiệm định dạng `input/2.0` bao phủ các ràng buộc thực tế của xưởng cắt (nhiều khổ vải, khóa hướng canh sợi, vùng cấm lỗi vải và kịch bản kết hợp).
  2. **ND3:** Xây dựng pipeline trích xuất đặc trưng hình học, huấn luyện và đánh giá k-fold mô hình dự báo số bộ cắt được (`complete_sets`), diện tích phế liệu (`waste_area_mm2` — WA), ước tính thời gian cắt và chi phí theo chuẩn `prediction/2.0`.

---

## 1. ND1 — Bộ kịch bản thử chuẩn `input/2.0`

### 1.1. Thiết kế & kiểm chứng contract
- Bộ kịch bản được sinh tự động bằng `generate_scenarios.py` từ 5 mẫu rập thực tế trong `proposal/fixtures/inputs/` và lưu thành từng file riêng trong `proposal/nd3_cost_predictor/scenarios/`.
- Toàn bộ **12/12 file** tuân thủ tuyệt đối `proposal/contracts/input_v2.schema.json` (`schema = "input/2.0"`, không trường dư, tọa độ vùng cấm nằm hoàn toàn trong `[0, L] × [0, W]`, góc xoay thuộc `[0, 360)`) và đều đạt `OK` qua `proposal/contracts/check.py`.

### 1.2. Danh sách kịch bản thực nghiệm

| File kịch bản | Nhóm | Mẫu gốc | Kích thước L×W (mm) | Khóa góc / Canh sợi | Mức lỗi / Vùng cấm | Tỷ lệ diện tích lỗi (%) | Ghi chú |
| --- | --- | --- | --- | --- | --- | ---: | --- |
| `scenarios/sc01_free_w1500_set000025.json` | Baseline | `set_000025` | 6000×1500 | Tự do (không khóa) | Không lỗi (0 vùng) | 0.00% | Khổ vải chuẩn 1500 mm, xoay tự do, không lỗi |
| `scenarios/sc02_width_w1200_set000525.json` | Khổ vải | `set_000525` | 6000×1200 | Tự do (không khóa) | Không lỗi (0 vùng) | 0.00% | Khổ hẹp 1200 mm (vải dệt thoi/lụa khổ nhỏ) |
| `scenarios/sc03_width_w1600_set000245.json` | Khổ vải | `set_000245` | 6000×1600 | Tự do (không khóa) | Không lỗi (0 vùng) | 0.00% | Khổ rộng 1600 mm (vải thời trang/denim) |
| `scenarios/sc04_width_w1800_set000763.json` | Khổ vải | `set_000763` | 6000×1800 | Tự do (không khóa) | Không lỗi (0 vùng) | 0.00% | Khổ đại 1800 mm (vải dệt kim khổ lớn) |
| `scenarios/sc05_grain_0_180_w1500_set000025.json` | Khóa góc | `set_000025` | 6000×1500 | Khóa 2 chiều `[0, 180]` | Không lỗi (0 vùng) | 0.00% | Khóa canh sợi dọc 2 chiều cho toàn bộ mảnh |
| `scenarios/sc06_grain_0_only_w1500_set000984.json` | Khóa góc | `set_000984` | 6000×1500 | Khóa 1 chiều `[0]` | Không lỗi (0 vùng) | 0.00% | Vải có tuyết/nhung/họa tiết một hướng |
| `scenarios/sc07_grain_mixed_w1500_set000245.json` | Khóa góc | `set_000245` | 6000×1500 | Hỗn hợp (`[0, 180]` / `[0, 90, 180, 270]`) | Không lỗi (0 vùng) | 0.00% | Mảnh lớn khóa 2 chiều, mảnh phụ xoay 90° |
| `scenarios/sc08_defect_low_w1500_set000525.json` | Vùng cấm | `set_000525` | 6000×1500 | Tự do (không khóa) | Ít / nhỏ (1 vùng) | 0.44% | 1 vùng lỗi nhỏ từ CV (`margin = 10 mm`) |
| `scenarios/sc09_defect_medium_w1500_set000763.json` | Vùng cấm | `set_000763` | 6000×1500 | Tự do (không khóa) | Trung bình (2 vùng) | 2.35% | 2 vùng lỗi kết hợp CV + thủ công |
| `scenarios/sc10_defect_high_w1500_set000984.json` | Vùng cấm | `set_000984` | 6000×1500 | Tự do (không khóa) | Nhiều / lớn (4 vùng) | 6.64% | 4 vùng lỗi gồm rách biên và loang màu |
| `scenarios/sc11_combined_w1200_grain_defect_set000025.json` | Kết hợp | `set_000025` | 6000×1200 | Khóa 2 chiều `[0, 180]` | Trung bình (2 vùng) | 2.93% | Khổ hẹp 1200 mm + khóa canh sợi + 2 vùng lỗi |
| `scenarios/sc12_combined_w1800_nap_defect_set000245.json` | Kết hợp | `set_000245` | 6000×1800 | Khóa 1 chiều `[0]` | Nhiều / lớn (4 vùng) | 5.79% | Khổ đại 1800 mm + khóa 1 chiều + 4 vùng lỗi |

---

## 2. ND3 — Dự báo sản lượng, phế liệu & ước tính chi phí

### 2.1. Dữ liệu huấn luyện & nguồn nhãn
- **Đầu vào:** 1000 file rập từ bộ dữ liệu công khai `github.com/miqua2308/ITHackathon` đặt trong thư mục `data/train/` (đã nằm trong `.gitignore`, không commit vào repo; repo chỉ lưu 5 file mẫu tại `proposal/fixtures/inputs/`).
- **Nhãn huấn luyện (`complete_sets`, `waste_area_mm2`):** Lấy từ **100 lượt chạy solver `hybrid`** có sẵn (`results/exp/e9_hybrid100/` / `proposal/fixtures/e9_summary.csv`), seed `42`, **budget `110 s` mỗi file**.
- **Hướng mở rộng dữ liệu:** Khi cần mở rộng tập huấn luyện sang 900 file còn lại của bộ `train`, có thể chạy solver với **budget ngắn hơn** (ví dụ 10–30 s/file) để giảm đáng kể thời gian sinh nhãn.

### 2.2. Trích xuất đặc trưng hình học
Module `features.py` trích xuất đúng **5 nhóm đặc trưng bắt buộc** (không thêm đặc trưng ngoài danh sách):

| Nhóm đặc trưng | Tên cột | Ý nghĩa |
| --- | --- | --- |
| Số mảnh | `piece_types`, `total_pieces_per_set` | Số loại mảnh và tổng số mảnh trong 1 bộ rập |
| Diện tích bộ | `set_area_mm2` | Tổng diện tích các mảnh trong 1 bộ (công thức Shoelace) |
| Độ lõm | `concavity` | $1 - \frac{S_{\text{bộ}}}{S_{\text{bao lồi}}}$ (tính bao lồi bằng Andrew's monotone chain) |
| Số đỉnh | `total_vertices_per_set` | Tổng số đỉnh đa giác của tất cả mảnh trong 1 bộ |
| Khổ vải | `sheet_width_mm`, `sheet_area_mm2` | Chiều rộng $W$ và diện tích tấm vải $L \times W$ |

- **Kiểm chứng độ khớp dữ liệu:** Trên toàn bộ **100/100 mẫu** khớp với `e9_summary.csv`, sai lệch diện tích trích xuất so với nhãn solver là `max |set_area_mm2 - summary_set_area_mm2| = 0.0000 mm²` (chi tiết tại `extracted_features.csv`).

### 2.3. Phương pháp mô hình hóa & đánh giá 5-fold Cross-Validation
- Thay vì hồi quy trực tiếp `complete_sets` (dễ sai lệch khi ngoại suy kích thước bộ), các mô hình học máy dự đoán **hiệu suất xếp** bất biến theo tỷ lệ $\hat{\eta} = \widehat{\text{complete\_sets}} / n_{\max} \in [0, 1]$, sau đó suy ra:
  - $\widehat{\text{sets}} = \hat{\eta} \cdot n_{\max}$
  - $\widehat{\text{WA}} = \max(0, \; S_{\text{tấm}} - \widehat{\text{sets}} \cdot S_{\text{bộ}})$
- **Baseline so sánh:** $\widehat{\text{sets}}_{\text{base}} = \lfloor 0.84 \cdot n_{\max} \rfloor$ với $n_{\max} = \lfloor S_{\text{tấm}} / S_{\text{bộ}} \rfloor$, và $\widehat{\text{WA}}_{\text{base}} = \max(0, \; S_{\text{tấm}} - \widehat{\text{sets}}_{\text{base}} \cdot S_{\text{bộ}})$.

**Kết quả 5-fold Cross-Validation trên 100 mẫu (`cv_results.md`):**

| Mô hình | MAE số bộ (`complete_sets`) | So với Baseline (%) | MAE WA (mm²) | So với Baseline (%) |
| --- | ---: | ---: | ---: | ---: |
| **Baseline (`floor(0.84 * n_max)`)** | 0.5700 | +0.00% | 246,647.49 | +0.00% |
| **Ridge (`ridge_v1`)** | **0.3909** | **-31.42%** | **175,506.86** | **-28.84%** |
| **RandomForest** | 0.4043 | -29.06% | 184,890.27 | -25.04% |
| **LightGBM** | 0.4104 | -28.00% | 187,763.52 | -23.87% |
| **XGBoost** | 0.4111 | -27.88% | 187,048.56 | -24.16% |
| **GradientBoosting** | 0.4381 | -23.14% | 196,431.15 | -20.36% |

**Nhận xét:**
- Cả 5 mô hình ML đều vượt trội rõ rệt so với baseline trên cả hai chỉ số (giảm **23% – 31%** MAE số bộ và **20% – 29%** MAE diện tích phế liệu).
- Với cỡ mẫu nhỏ (`N = 100`), **Ridge** đạt kết quả tốt nhất (`MAE = 0.3909` bộ, `MAE WA = 175,506.86 mm²` ≈ `0.175 m²` trên tấm `9 m²`) nhờ chính quy hóa L2 hạn chế quá khớp; `RandomForest`, `LightGBM` và `XGBoost` bám sát ngay sau.

### 2.4. Biểu đồ đặc trưng quan trọng (Feature Importance)

![Độ quan trọng đặc trưng hình học (Random Forest, N = 100)](feature_importance.png)

- **Diện tích 1 bộ (`set_area_mm2`)** (`0.420` / `0.591`) và **Độ lõm (`concavity`)** (`0.305` / `0.195`) là 2 yếu tố chi phối mạnh nhất hiệu suất xếp và tỷ lệ phế liệu — phù hợp với thực tế hình học cắt vải (rập lớn và lõm sâu khó lồng ghép sát).
- **Tổng số đỉnh / bộ (`total_vertices_per_set`)** (`0.145` / `0.108`) phản ánh độ phức tạp đường cong biên rập, theo sau là **số loại mảnh** và **tổng số mảnh / bộ**.
- **Khổ vải $W$** và **diện tích tấm** có tầm quan trọng `0.000` trên tập train hiện tại vì toàn bộ 100 mẫu gốc cố định cùng kích thước `6000 × 1500 mm`; hai đặc trưng này sẽ phát huy tác dụng khi bổ sung dữ liệu nhãn từ các khổ vải khác trong bộ kịch bản ND1.

---

## 3. Ước tính thời gian cắt, chi phí & Đầu ra `prediction/2.0`

### 3.1. Tham số vận hành & kinh tế (`config.py`)
Do chưa có số liệu thực đo từ xưởng cắt, toàn bộ đơn giá và tốc độ máy dưới đây được tách riêng thành cấu hình và ghi rõ là **giá trị giả định (mock)** phục vụ proposal:

| Tham số | Giá trị giả định | Ý nghĩa |
| --- | ---: | --- |
| `cut_speed_mm_s` | `120.0 mm/s` | Tốc độ dao cắt (khớp `examples/prediction.json`) |
| `rapid_speed_mm_s` | `400.0 mm/s` | Tốc độ di chuyển không tải giữa các mảnh |
| `pierce_time_s` | `0.25 s/mảnh` | Thời gian hạ/nhấc dao mỗi mảnh |
| `material_vnd_per_m2` | `420,000 VND/m²` | Đơn giá vải nguyên liệu (khớp `examples/prediction.json`) |
| `machine_vnd_per_min` | `15,000 VND/phút` | Chi phí vận hành máy cắt (khớp `examples/prediction.json`) |
| `labor_vnd_per_min` | `5,000 VND/phút` | Chi phí nhân công đứng máy |

### 3.2. Kết quả minh họa trên 5 mẫu có layout thực (`proposal/fixtures/layouts/`)
Với 5 mẫu fixtures có sẵn layout trong repo, module `cost_estimator.py` đo trực tiếp tổng chu vi cắt và quãng đường chạy không tải giữa các mảnh từ layout rồi quy đổi theo số bộ dự đoán của mô hình tốt nhất (`ridge_v1`):

| Mẫu | Số bộ thực tế | Số bộ dự đoán (`ridge_v1`) | WA dự đoán (mm²) | Thời gian cắt (`cut_time_s`) | Chi phí dự kiến (`cost_vnd`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `set_000025` | 14 | 14.19 | 1,759,238.56 | 1,935.55 s (~32.3 phút) | 4,425,184 VND |
| `set_000245` | 15 | 15.81 | 1,562,791.91 | 3,391.08 s (~56.5 phút) | 4,910,360 VND |
| `set_000525` | 13 | 13.21 | 1,679,068.38 | 2,549.99 s (~42.5 phút) | 4,629,996 VND |
| `set_000763` | 23 | 22.50 | 1,563,842.34 | 2,770.39 s (~46.2 phút) | 4,703,463 VND |
| `set_000984` | 32 | 29.59 | 1,529,769.57 | 3,895.96 s (~64.9 phút) | 5,078,653 VND |

---

## 4. Kiểm thử contract & Tái lập kết quả

### Lệnh chạy tái lập toàn bộ pipeline
```bash
pip install -r proposal/requirements.txt
python proposal/nd3_cost_predictor/generate_scenarios.py
python proposal/nd3_cost_predictor/train_and_predict.py --inputs-dir data/train --cv-folds 5
python proposal/contracts/check.py proposal/nd3_cost_predictor
```

### Kết quả kiểm tra tự động
- `python proposal/contracts/check.py proposal/nd3_cost_predictor`: **112/112 file JSON đạt `OK` (`0 FAIL`)**, gồm 12 kịch bản `input/2.0` (`scenarios/`) và 100 kết quả dự báo `prediction/2.0` (`predictions/`).
- Kiểm tra `git status`: toàn bộ 1000 file đầu vào trong `data/train/` được `.gitignore` loại trừ hoàn toàn; không chỉnh sửa mã nguồn thi đấu trong `src/` hay các contract trong `proposal/contracts/`.
