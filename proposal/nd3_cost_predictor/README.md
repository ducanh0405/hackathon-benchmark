# ND3: Dự đoán chi phí, sản lượng cắt & Bộ kịch bản thử Input v2

- **Người phụ trách:** Minh Phú
- **Mục tiêu:**
  1. **ND1 (chuẩn hóa kịch bản):** Sinh bộ 12 kịch bản thử chuẩn `input/2.0` bao phủ nhiều khổ vải, khóa góc canh sợi, vùng cấm lỗi vải và kịch bản kết hợp.
  2. **ND3 (dự đoán sản lượng & chi phí):** Trích xuất đặc trưng hình học, huấn luyện & kiểm định chéo k-fold so với baseline `sets_hat = floor(0.84 * n_max)`, ước tính thời gian cắt/chi phí từ `proposal/fixtures/layouts/` và xuất kết quả chuẩn `prediction/2.0`.

## Cấu trúc thư mục

- `generate_scenarios.py`: Sinh 12 kịch bản `input/2.0` vào `scenarios/` và bảng tổng hợp `scenarios_manifest.md`.
- `config.py`: Cấu hình tham số kinh tế/vận hành (tốc độ cắt, chạy không tải, đơn giá vải, chi phí máy/nhân công). **Lưu ý:** toàn bộ là giá trị giả định (mock) phục vụ proposal vì chưa có số liệu thực đo từ xưởng.
- `features.py`: Trích xuất đúng 5 nhóm đặc trưng hình học bắt buộc (số mảnh: `piece_types`, `total_pieces_per_set`; diện tích bộ: `set_area_mm2`; độ lõm: `concavity`; số đỉnh: `total_vertices_per_set`; khổ vải: `sheet_width_mm`, `sheet_area_mm2`) cùng `n_max` phục vụ baseline, khớp nhãn từ `proposal/fixtures/e9_summary.csv`.
- `cost_estimator.py`: Ước tính thời gian cắt (`cut_time_s`) và chi phí (`cost_vnd`) sử dụng layout trong `proposal/fixtures/layouts/` (hoặc fallback từ chu vi hình học nếu chưa có layout).
- `train_and_predict.py`: Pipeline CLI huấn luyện & đánh giá k-fold (`Ridge`, `RandomForest`, `GradientBoosting`, `XGBoost`, `LightGBM` so với `Baseline`), xuất `extracted_features.csv`, `cv_results.md`, biểu đồ `feature_importance.png` và các file JSON `predictions/pred_*.json` chuẩn `prediction/2.0`.

## Hướng dẫn chạy

### 1. Sinh lại bộ kịch bản thử (Input v2)
```bash
python proposal/nd3_cost_predictor/generate_scenarios.py
```

### 2. Chạy pipeline ND3 trên 5 file mẫu mặc định trong repo
```bash
python proposal/nd3_cost_predictor/train_and_predict.py
```

### 3. Chạy trên bộ đầy đủ 1000 input train từ `github.com/miqua2308/ITHackathon`
Đặt 1000 file JSON (`set_000000.json`..`set_000999.json`) vào `data/train/` (thư mục này đã có trong `.gitignore` nên **không** bị commit vào repo); pipeline tự động khớp đúng 100 mẫu có nhãn trong `proposal/fixtures/e9_summary.csv`:
```bash
pip install -r proposal/requirements.txt
python proposal/nd3_cost_predictor/train_and_predict.py --inputs-dir data/train --cv-folds 5
```
(Hoặc `--cv-folds 10` cho 10-fold CV.)

### 4. Kiểm tra contract bắt buộc
```bash
python proposal/contracts/check.py proposal/nd3_cost_predictor
```

## Kết quả tối thiểu

- [x] Bộ 12 kịch bản thử `input/2.0` trong `scenarios/` + bảng tổng hợp `scenarios_manifest.md` (12/12 qua `check.py`).
- [x] Bộ đặc trưng hình học trích xuất từ `data/train/` (khớp đủ **100/100 mẫu** có nhãn `complete_sets`, `waste_area_mm2` trong `proposal/fixtures/e9_summary.csv`, `max |Δset_area| = 0.0000 mm²`).
- [x] **Nguồn nhãn & mở rộng dữ liệu:** Nhãn lấy từ **100 lượt chạy `hybrid` (`results/exp/e9_hybrid100/` / `proposal/fixtures/e9_summary.csv`), budget `110 s` mỗi file**; muốn thu thêm dữ liệu huấn luyện (trên phần còn lại của 1000 file train) thì chạy solver với **budget ngắn hơn**.
- [x] Bảng đánh giá 5-fold CV (`cv_results.md`) trên 100 mẫu so sánh `Ridge`, `RandomForest`, `GradientBoosting`, `XGBoost`, `LightGBM` với baseline `sets_hat = floor(0.84 * n_max)` + biểu đồ `feature_importance.png`.
- [x] Toàn bộ 100 file dự đoán trong `predictions/` đạt chuẩn `prediction/2.0` (tổng **112/112** file JSON trong `proposal/nd3_cost_predictor/` đạt `OK`).
