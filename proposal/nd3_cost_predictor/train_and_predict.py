"""ND3 pipeline: feature extraction, k-fold CV evaluation, plotting, and prediction/2.0 export.

Usage (default on 5 repo fixtures):
    python proposal/nd3_cost_predictor/train_and_predict.py

Usage (on full 100-file dataset placed in ignored `data/train/`):
    python proposal/nd3_cost_predictor/train_and_predict.py --inputs-dir data/train --cv-folds 5
"""

from __future__ import annotations

import argparse
import json
import math
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np
import pandas as pd
from sklearn.ensemble import GradientBoostingRegressor, RandomForestRegressor
from sklearn.linear_model import Ridge
from sklearn.metrics import mean_absolute_error
from sklearn.model_selection import KFold
from sklearn.pipeline import Pipeline
from sklearn.preprocessing import StandardScaler

try:
    from xgboost import XGBRegressor
except ImportError:  # pragma: no cover
    XGBRegressor = None

try:
    from lightgbm import LGBMRegressor
except ImportError:  # pragma: no cover
    LGBMRegressor = None

from config import BASELINE_EFFICIENCY, DEFAULT_ASSUMPTIONS
from cost_estimator import estimate_cut_time_and_cost
from features import build_feature_table, compute_input_set_perimeter, get_active_feature_columns

BASE_DIR = Path(__file__).resolve().parent
REPO_ROOT = BASE_DIR.parent.parent

FEATURE_LABELS_VI = {
    "piece_types": "Số loại mảnh",
    "total_pieces_per_set": "Tổng số mảnh / bộ",
    "set_area_mm2": "Diện tích 1 bộ (mm²)",
    "concavity": "Độ lõm (1 - S / S_bao_lồi)",
    "total_vertices_per_set": "Tổng số đỉnh / bộ",
    "sheet_width_mm": "Khổ vải W (mm)",
    "sheet_area_mm2": "Diện tích tấm vải (mm²)",
}


def build_models(random_state: int = 42) -> dict[str, tuple[str, object]]:
    """Return candidate models suited for small-sample (~100 rows) tabular regression."""
    models: dict[str, tuple[str, object]] = {
        "Ridge": (
            "ridge_v1",
            Pipeline([("scaler", StandardScaler()), ("reg", Ridge(alpha=10.0))]),
        ),
        "RandomForest": (
            "random_forest_v1",
            RandomForestRegressor(
                n_estimators=200,
                max_depth=5,
                min_samples_leaf=1,
                random_state=random_state,
            ),
        ),
        "GradientBoosting": (
            "gradient_boosting_v1",
            GradientBoostingRegressor(
                n_estimators=100,
                max_depth=3,
                learning_rate=0.05,
                random_state=random_state,
            ),
        ),
    }
    if XGBRegressor is not None:
        models["XGBoost"] = (
            "xgboost_v1",
            XGBRegressor(
                n_estimators=100,
                max_depth=3,
                learning_rate=0.05,
                subsample=0.8,
                colsample_bytree=0.8,
                reg_lambda=1.0,
                random_state=random_state,
                n_jobs=1,
                verbosity=0,
            ),
        )
    if LGBMRegressor is not None:
        models["LightGBM"] = (
            "lightgbm_v1",
            LGBMRegressor(
                n_estimators=100,
                max_depth=3,
                num_leaves=7,
                min_child_samples=5,
                learning_rate=0.05,
                subsample=0.8,
                colsample_bytree=0.8,
                reg_lambda=1.0,
                random_state=random_state,
                n_jobs=1,
                verbose=-1,
            ),
        )
    return models


def compute_baseline_predictions(df: pd.DataFrame) -> tuple[np.ndarray, np.ndarray]:
    """Baseline: sets_hat = floor(0.84 * n_max), WA_hat = max(0, sheet_area - sets_hat * set_area)."""
    sets_hat = np.floor(BASELINE_EFFICIENCY * df["n_max"].to_numpy(dtype=float))
    wa_hat = np.maximum(
        0.0,
        df["sheet_area_mm2"].to_numpy(dtype=float)
        - sets_hat * df["set_area_mm2"].to_numpy(dtype=float),
    )
    return sets_hat, wa_hat


def resolve_cv_folds(n_samples: int, requested_folds: int) -> int:
    """Safely choose k for k-fold CV when sample count is small (e.g., 5 fixtures)."""
    if n_samples < 2:
        raise ValueError(f"Need at least 2 matched samples for CV, got {n_samples}")
    if requested_folds > 0:
        return max(2, min(requested_folds, n_samples))
    if n_samples < 10:
        return n_samples  # Leave-one-out CV on tiny fixture set
    return 5  # 5-fold CV when dataset is larger (e.g., 100 samples)


def run_kfold_evaluation(
    df: pd.DataFrame,
    feature_cols: list[str],
    cv_folds: int,
    random_state: int = 42,
) -> tuple[pd.DataFrame, dict[str, dict[str, np.ndarray]]]:
    """Evaluate Baseline and ML models using k-fold cross-validation.

    ML models predict scale-invariant `packing_efficiency = complete_sets / n_max`,
    then reconstruct:
    - `sets_hat = clip(eff_hat, 0, 1) * n_max`
    - `wa_hat = max(0, sheet_area_mm2 - sets_hat * set_area_mm2)`
    This prevents tree/linear extrapolation errors when N is small or sheet sizes vary,
    and guarantees physical consistency between predicted sets and waste area.
    """
    X = df[feature_cols].to_numpy(dtype=float)
    n_max = np.maximum(df["n_max"].to_numpy(dtype=float), 1.0)
    sheet_area = np.maximum(df["sheet_area_mm2"].to_numpy(dtype=float), 1.0)
    set_area = df["set_area_mm2"].to_numpy(dtype=float)

    y_sets = df["complete_sets"].to_numpy(dtype=float)
    y_wa = df["waste_area_mm2"].to_numpy(dtype=float)
    y_eff = y_sets / n_max

    results = []
    oof_preds: dict[str, dict[str, np.ndarray]] = {}

    # 1. Baseline
    base_sets, base_wa = compute_baseline_predictions(df)
    base_mae_sets = float(mean_absolute_error(y_sets, base_sets))
    base_mae_wa = float(mean_absolute_error(y_wa, base_wa))
    results.append(
        {
            "model": "Baseline (floor(0.84*n_max))",
            "model_id": "baseline_084",
            "cv_folds": cv_folds,
            "n_samples": len(df),
            "mae_sets": round(base_mae_sets, 4),
            "mae_waste_mm2": round(base_mae_wa, 2),
            "mae_sets_vs_baseline_pct": 0.0,
            "mae_waste_vs_baseline_pct": 0.0,
        }
    )
    oof_preds["baseline_084"] = {"sets": base_sets, "wa": base_wa}

    # 2. ML models with identical KFold splits
    kf = KFold(n_splits=cv_folds, shuffle=True, random_state=random_state)
    for display_name, (model_id, _) in build_models(random_state).items():
        pred_sets = np.zeros(len(df), dtype=float)
        pred_wa = np.zeros(len(df), dtype=float)

        for train_idx, val_idx in kf.split(X):
            _, est_eff = build_models(random_state)[display_name]
            est_eff.fit(X[train_idx], y_eff[train_idx])

            val_eff = np.clip(est_eff.predict(X[val_idx]), 0.0, 1.0)
            pred_sets[val_idx] = val_eff * n_max[val_idx]
            pred_wa[val_idx] = np.maximum(
                0.0, sheet_area[val_idx] - pred_sets[val_idx] * set_area[val_idx]
            )

        mae_sets = float(mean_absolute_error(y_sets, pred_sets))
        mae_wa = float(mean_absolute_error(y_wa, pred_wa))
        delta_sets_pct = (
            100.0 * (mae_sets - base_mae_sets) / base_mae_sets if base_mae_sets > 0 else 0.0
        )
        delta_wa_pct = (
            100.0 * (mae_wa - base_mae_wa) / base_mae_wa if base_mae_wa > 0 else 0.0
        )

        results.append(
            {
                "model": display_name,
                "model_id": model_id,
                "cv_folds": cv_folds,
                "n_samples": len(df),
                "mae_sets": round(mae_sets, 4),
                "mae_waste_mm2": round(mae_wa, 2),
                "mae_sets_vs_baseline_pct": round(delta_sets_pct, 2),
                "mae_waste_vs_baseline_pct": round(delta_wa_pct, 2),
            }
        )
        oof_preds[model_id] = {"sets": pred_sets, "wa": pred_wa}

    res_df = pd.DataFrame(results)
    return res_df, oof_preds


def save_cv_report(res_df: pd.DataFrame, output_dir: Path, inputs_dir: Path) -> None:
    """Save k-fold CV comparison table to Markdown."""
    n_samples = int(res_df["n_samples"].iloc[0])
    cv_folds = int(res_df["cv_folds"].iloc[0])

    lines = [
        "# Kết quả đánh giá k-fold Cross-Validation (ND3)",
        "",
        f"- **Nguồn dữ liệu đầu vào:** `{inputs_dir.as_posix()}` (`N = {n_samples}` mẫu khớp với `e9_summary.csv`)",
        "- **Nguồn nhãn:** 100 lượt chạy solver `hybrid` (`results/exp/e9_hybrid100/` / `proposal/fixtures/e9_summary.csv`), seed `42`, **budget `110 s` mỗi file**. *Lưu ý: nếu muốn mở rộng thêm dữ liệu huấn luyện (trên 900 file còn lại), có thể chạy solver với budget ngắn hơn để giảm thời gian sinh nhãn.*",
        f"- **Chiến lược kiểm định:** `{cv_folds}`-fold Cross-Validation (tự động điều chỉnh theo cỡ mẫu)",
        "- **Baseline:** `sets_hat = floor(0.84 * n_max)` (với `n_max = floor(diện tích tấm / diện tích bộ)`), `WA_hat = max(0, sheet_area - sets_hat * set_area)`",
        "",
        "| Mô hình | MAE số bộ (`complete_sets`) | So với Baseline (%) | MAE WA (mm²) | So với Baseline (%) |",
        "| --- | ---: | ---: | ---: | ---: |",
    ]
    for _, row in res_df.iterrows():
        lines.append(
            f"| {row['model']} | {row['mae_sets']:.4f} | "
            f"{row['mae_sets_vs_baseline_pct']:+.2f}% | {row['mae_waste_mm2']:,.2f} | "
            f"{row['mae_waste_vs_baseline_pct']:+.2f}% |"
        )

    lines.extend(
        [
            "",
            "> **Lưu ý:** Giá trị âm ở cột `So với Baseline (%)` nghĩa là mô hình có sai số thấp hơn (tốt hơn) baseline.",
            "",
        ]
    )
    (output_dir / "cv_results.md").write_text("\n".join(lines), encoding="utf-8")


def plot_feature_importance(
    df: pd.DataFrame,
    feature_cols: list[str],
    output_path: Path,
    random_state: int = 42,
) -> None:
    """Train RandomForest on full matched data and plot crisp Feature Importance PNG."""
    X = df[feature_cols].to_numpy(dtype=float)
    n_max = np.maximum(df["n_max"].to_numpy(dtype=float), 1.0)
    sheet_area = np.maximum(df["sheet_area_mm2"].to_numpy(dtype=float), 1.0)
    y_eff = df["complete_sets"].to_numpy(dtype=float) / n_max
    y_wr = df["waste_area_mm2"].to_numpy(dtype=float) / sheet_area

    rf_sets = RandomForestRegressor(n_estimators=200, max_depth=5, random_state=random_state)
    rf_wa = RandomForestRegressor(n_estimators=200, max_depth=5, random_state=random_state)
    rf_sets.fit(X, y_eff)
    rf_wa.fit(X, y_wr)

    imp_sets = rf_sets.feature_importances_
    imp_wa = rf_wa.feature_importances_
    labels = [FEATURE_LABELS_VI.get(c, c) for c in feature_cols]

    fig, axes = plt.subplots(1, 2, figsize=(14, 6.5), dpi=300)
    fig.suptitle(
        f"Độ quan trọng đặc trưng hình học (Random Forest, N = {len(df)})",
        fontsize=13,
        fontweight="bold",
        y=0.98,
    )

    panels = [
        (axes[0], imp_sets, "Dự đoán hiệu suất xếp (complete_sets / n_max)", "#2563EB"),
        (axes[1], imp_wa, "Dự đoán tỷ lệ phế liệu (waste_area / sheet_area)", "#0D9488"),
    ]

    for ax, importances, title, color in panels:
        order = np.argsort(importances)
        sorted_imp = importances[order]
        sorted_labels = [labels[i] for i in order]

        bars = ax.barh(sorted_labels, sorted_imp, color=color, alpha=0.88, edgecolor="none")
        ax.set_title(title, fontsize=11, fontweight="semibold", pad=10)
        ax.set_xlabel("Feature Importance (Gini / Variance Reduction)", fontsize=9.5)
        ax.grid(axis="x", linestyle="--", alpha=0.35)
        ax.set_axisbelow(True)
        ax.spines["top"].set_visible(False)
        ax.spines["right"].set_visible(False)

        max_val = max(float(sorted_imp.max()), 1e-6)
        ax.set_xlim(0, max_val * 1.18)
        for bar, val in zip(bars, sorted_imp):
            ax.text(
                val + max_val * 0.015,
                bar.get_y() + bar.get_height() / 2.0,
                f"{val:.3f}",
                va="center",
                ha="left",
                fontsize=8,
                color="#1F2937",
            )

    plt.tight_layout(rect=[0, 0, 1, 0.94])
    fig.savefig(output_path, dpi=300, bbox_inches="tight")
    plt.close(fig)


def export_predictions(
    df: pd.DataFrame,
    best_model_id: str,
    oof_preds: dict[str, dict[str, np.ndarray]],
    layouts_dir: Path,
    predictions_dir: Path,
) -> list[Path]:
    """Export `prediction/2.0` JSON files strictly conforming to prediction.schema.json."""
    predictions_dir.mkdir(parents=True, exist_ok=True)
    # Remove stale prediction files before exporting new run
    for old_file in predictions_dir.glob("*.json"):
        old_file.unlink()

    pred_sets_arr = oof_preds[best_model_id]["sets"]
    pred_wa_arr = oof_preds[best_model_id]["wa"]
    assumptions_dict = DEFAULT_ASSUMPTIONS.to_dict()

    written_paths: list[Path] = []
    for idx, row in df.iterrows():
        file_stem = str(row["file"])
        input_path = Path(row["input_path"])
        try:
            input_ref = input_path.resolve().relative_to(REPO_ROOT.resolve()).as_posix()
        except ValueError:
            input_ref = input_path.as_posix()

        layout_path = layouts_dir / f"{file_stem}.json"
        pred_sets = round(float(pred_sets_arr[idx]), 2)
        pred_wa = round(float(pred_wa_arr[idx]), 2)
        set_perimeter_mm = (
            0.0 if layout_path.exists() else compute_input_set_perimeter(input_path)
        )

        cost_info = estimate_cut_time_and_cost(
            sheet_area_mm2=float(row["sheet_area_mm2"]),
            predicted_sets=pred_sets,
            set_perimeter_mm=set_perimeter_mm,
            total_pieces_per_set=float(row["total_pieces_per_set"]),
            layout_path=layout_path if layout_path.exists() else None,
            assumptions=DEFAULT_ASSUMPTIONS,
        )

        # Strictly mandatory features + n_max (matching examples/prediction.json)
        features_payload = {
            "sheet_width_mm": float(row["sheet_width_mm"]),
            "sheet_area_mm2": float(row["sheet_area_mm2"]),
            "set_area_mm2": float(row["set_area_mm2"]),
            "n_max": int(row["n_max"]),
            "piece_types": int(row["piece_types"]),
            "total_pieces_per_set": int(row["total_pieces_per_set"]),
            "total_vertices_per_set": int(row["total_vertices_per_set"]),
            "concavity": float(row["concavity"]),
        }

        prediction_payload = {
            "schema": "prediction/2.0",
            "input_ref": input_ref,
            "model": best_model_id,
            "features": features_payload,
            "predicted": {
                "sets": pred_sets,
                "waste_area_mm2": pred_wa,
                "cut_time_s": float(cost_info["cut_time_s"]),
                "cost_vnd": float(cost_info["cost_vnd"]),
            },
            "assumptions": {
                **assumptions_dict,
                "used_layout_ref": (
                    layout_path.resolve().relative_to(REPO_ROOT.resolve()).as_posix()
                    if layout_path.exists()
                    else None
                ),
            },
        }

        out_path = predictions_dir / f"pred_{file_stem}.json"
        out_path.write_text(
            json.dumps(prediction_payload, ensure_ascii=False, indent=2) + "\n",
            encoding="utf-8",
        )
        written_paths.append(out_path)

    return written_paths


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="ND3 Cost & Output Predictor Pipeline")
    parser.add_argument(
        "--inputs-dir",
        type=Path,
        default=REPO_ROOT / "proposal" / "fixtures" / "inputs",
        help="Directory containing input JSON files (default: proposal/fixtures/inputs; can point to 100-file data/train)",
    )
    parser.add_argument(
        "--summary-csv",
        type=Path,
        default=REPO_ROOT / "proposal" / "fixtures" / "e9_summary.csv",
        help="Path to e9_summary.csv containing ground-truth labels",
    )
    parser.add_argument(
        "--layouts-dir",
        type=Path,
        default=REPO_ROOT / "proposal" / "fixtures" / "layouts",
        help="Directory containing layout JSON files for cutting time & cost estimation",
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=BASE_DIR,
        help="Output directory for reports, plots, and prediction/2.0 JSON files",
    )
    parser.add_argument(
        "--cv-folds",
        type=int,
        default=0,
        help="Number of k-fold splits (0 = auto: LOOCV if N<10, else 5-fold)",
    )
    return parser.parse_args()


def main() -> None:
    args = parse_args()
    output_dir: Path = args.output_dir
    output_dir.mkdir(parents=True, exist_ok=True)

    # 1. Extract features & join with e9_summary.csv
    df = build_feature_table(args.inputs_dir, args.summary_csv)
    df = df.reset_index(drop=True)
    feature_cols = get_active_feature_columns(df)

    # Sanity check: verify extracted set_area_mm2 matches e9_summary.csv closely
    max_area_diff = float((df["set_area_mm2"] - df["summary_set_area_mm2"]).abs().max())
    print(f"Loaded {len(df)} matched samples from {args.inputs_dir}")
    print(f"Max |set_area_mm2 - summary_set_area_mm2| = {max_area_diff:.4f} mm^2")

    features_csv = output_dir / "extracted_features.csv"
    df.to_csv(features_csv, index=False, encoding="utf-8")

    # 2. K-fold cross-validation vs baseline
    cv_folds = resolve_cv_folds(len(df), args.cv_folds)
    res_df, oof_preds = run_kfold_evaluation(df, feature_cols, cv_folds=cv_folds)
    save_cv_report(res_df, output_dir, args.inputs_dir)
    print("\n=== K-Fold Cross-Validation Results ===")
    print(res_df[["model", "mae_sets", "mae_waste_mm2", "mae_sets_vs_baseline_pct", "mae_waste_vs_baseline_pct"]].to_string(index=False))

    # 3. Feature importance chart
    plot_path = output_dir / "feature_importance.png"
    plot_feature_importance(df, feature_cols, plot_path)
    print(f"\nSaved feature importance plot to {plot_path}")

    # 4. Select best ML model by MAE complete_sets (tie-break by MAE waste_area_mm2)
    ml_only = res_df[res_df["model_id"] != "baseline_084"].sort_values(
        by=["mae_sets", "mae_waste_mm2"], ascending=[True, True]
    )
    best_model_id = str(ml_only.iloc[0]["model_id"])
    print(f"Selected best ML model for prediction/2.0 export: {best_model_id}")

    # 5. Export prediction/2.0 JSON files
    predictions_dir = output_dir / "predictions"
    written = export_predictions(df, best_model_id, oof_preds, args.layouts_dir, predictions_dir)
    print(f"Exported {len(written)} prediction/2.0 JSON files to {predictions_dir}")


if __name__ == "__main__":
    main()
