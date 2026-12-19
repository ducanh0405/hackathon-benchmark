# Kết quả đánh giá k-fold Cross-Validation (ND3)

- **Nguồn dữ liệu đầu vào:** `data/train` (`N = 100` mẫu khớp với `e9_summary.csv`)
- **Nguồn nhãn:** 100 lượt chạy solver `hybrid` (`results/exp/e9_hybrid100/` / `proposal/fixtures/e9_summary.csv`), seed `42`, **budget `110 s` mỗi file**. *Lưu ý: nếu muốn mở rộng thêm dữ liệu huấn luyện (trên 900 file còn lại), có thể chạy solver với budget ngắn hơn để giảm thời gian sinh nhãn.*
- **Chiến lược kiểm định:** `5`-fold Cross-Validation (tự động điều chỉnh theo cỡ mẫu)
- **Baseline:** `sets_hat = floor(0.84 * n_max)` (với `n_max = floor(diện tích tấm / diện tích bộ)`), `WA_hat = max(0, sheet_area - sets_hat * set_area)`

| Mô hình | MAE số bộ (`complete_sets`) | So với Baseline (%) | MAE WA (mm²) | So với Baseline (%) |
| --- | ---: | ---: | ---: | ---: |
| Baseline (floor(0.84*n_max)) | 0.5700 | +0.00% | 246,647.49 | +0.00% |
| Ridge | 0.3909 | -31.42% | 175,506.86 | -28.84% |
| RandomForest | 0.4043 | -29.06% | 184,890.27 | -25.04% |
| GradientBoosting | 0.4381 | -23.14% | 196,431.15 | -20.36% |
| XGBoost | 0.4111 | -27.88% | 187,048.56 | -24.16% |
| LightGBM | 0.4104 | -28.00% | 187,763.52 | -23.87% |

> **Lưu ý:** Giá trị âm ở cột `So với Baseline (%)` nghĩa là mô hình có sai số thấp hơn (tốt hơn) baseline.
