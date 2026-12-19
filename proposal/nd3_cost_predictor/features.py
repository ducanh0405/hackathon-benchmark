"""Geometric feature extraction for fabric cutting inputs (v1 and input/2.0).

Extracts strictly the 5 required geometric feature groups per pattern set
(no extra/arbitrary features added):
1. Piece count: `piece_types`, `total_pieces_per_set`
2. Set area: `set_area_mm2`
3. Concavity: `concavity` (= 1 - area / convex_hull_area, weighted by piece area)
4. Vertex count: `total_vertices_per_set`
5. Fabric width / sheet size: `sheet_width_mm`, `sheet_area_mm2`

Also computes `n_max = floor(sheet_area_mm2 / set_area_mm2)` required for the
baseline `sets_hat = floor(0.84 * n_max)` and `examples/prediction.json`.
"""

from __future__ import annotations

import json
import math
from pathlib import Path
from typing import Iterable

import pandas as pd


def polygon_area(points: list[list[float]]) -> float:
    """Compute unsigned area of a simple polygon via the shoelace formula."""
    n = len(points)
    if n < 3:
        return 0.0
    acc = 0.0
    for i in range(n):
        x1, y1 = points[i]
        x2, y2 = points[(i + 1) % n]
        acc += x1 * y2 - x2 * y1
    return abs(acc) * 0.5


def polygon_perimeter(points: list[list[float]]) -> float:
    """Compute closed boundary perimeter of a polygon (used by cost_estimator fallback)."""
    n = len(points)
    if n < 2:
        return 0.0
    total = 0.0
    for i in range(n):
        x1, y1 = points[i]
        x2, y2 = points[(i + 1) % n]
        total += math.hypot(x2 - x1, y2 - y1)
    return total


def _cross(o: tuple[float, float], a: tuple[float, float], b: tuple[float, float]) -> float:
    return (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])


def convex_hull(points: list[list[float]]) -> list[tuple[float, float]]:
    """Compute 2D convex hull using Andrew's monotone chain algorithm."""
    pts = sorted({(float(p[0]), float(p[1])) for p in points})
    if len(pts) <= 2:
        return pts

    lower: list[tuple[float, float]] = []
    for p in pts:
        while len(lower) >= 2 and _cross(lower[-2], lower[-1], p) <= 0.0:
            lower.pop()
        lower.append(p)

    upper: list[tuple[float, float]] = []
    for p in reversed(pts):
        while len(upper) >= 2 and _cross(upper[-2], upper[-1], p) <= 0.0:
            upper.pop()
        upper.append(p)

    return lower[:-1] + upper[:-1]


def compute_input_set_perimeter(path: Path) -> float:
    """Compute total cutting perimeter of 1 set directly from an input JSON (for cost fallback)."""
    data = json.loads(path.read_text(encoding="utf-8"))
    total = 0.0
    for p in data["pieces"]:
        qty = int(p["quantity"])
        if "vertices" in p:
            total += polygon_perimeter(p["vertices"]) * qty
        else:
            total += 2.0 * math.pi * float(p["radius"]) * qty
    return total


def extract_features_from_dict(data: dict) -> dict[str, float]:
    """Extract strictly the mandatory geometric features from an input JSON object."""
    L = float(data["L"])
    W = float(data["W"])
    sheet_area = L * W
    pieces = data["pieces"]

    piece_types = len(pieces)
    total_pieces = 0
    set_area = 0.0
    total_hull_area = 0.0
    total_vertices = 0

    for piece in pieces:
        qty = int(piece["quantity"])
        total_pieces += qty
        if "vertices" in piece:
            verts = piece["vertices"]
            area = polygon_area(verts)
            hull = convex_hull(verts)
            hull_area = polygon_area([[x, y] for x, y in hull]) if len(hull) >= 3 else area
            vertex_count = len(verts)
        else:
            radius = float(piece["radius"])
            area = math.pi * radius * radius
            hull_area = area
            vertex_count = 0

        set_area += area * qty
        total_hull_area += hull_area * qty
        total_vertices += vertex_count * qty

    convex_hull_ratio = min(1.0, set_area / total_hull_area) if total_hull_area > 1e-9 else 1.0
    concavity = max(0.0, 1.0 - convex_hull_ratio)
    n_max = int(math.floor(sheet_area / set_area)) if set_area > 1e-9 else 0

    return {
        "piece_types": piece_types,
        "total_pieces_per_set": total_pieces,
        "set_area_mm2": round(set_area, 3),
        "concavity": round(concavity, 6),
        "total_vertices_per_set": total_vertices,
        "sheet_width_mm": round(W, 3),
        "sheet_area_mm2": round(sheet_area, 3),
        "n_max": n_max,
    }


def extract_features_from_file(path: Path) -> dict[str, float]:
    data = json.loads(path.read_text(encoding="utf-8"))
    return extract_features_from_dict(data)


def build_feature_table(
    inputs_dir: Path,
    summary_csv: Path | None = None,
) -> pd.DataFrame:
    """Load all JSON inputs from `inputs_dir` and optionally join with `e9_summary.csv`."""
    rows = []
    for json_path in sorted(inputs_dir.glob("*.json")):
        feats = extract_features_from_file(json_path)
        feats["file"] = json_path.stem
        try:
            rel_path = json_path.resolve().relative_to(Path.cwd().resolve()).as_posix()
        except ValueError:
            rel_path = json_path.as_posix()
        feats["input_path"] = rel_path
        rows.append(feats)

    df = pd.DataFrame(rows)
    if df.empty:
        raise FileNotFoundError(f"No input JSON files found in {inputs_dir}")

    if summary_csv is not None and summary_csv.exists():
        summary = pd.read_csv(summary_csv)
        summary = summary[summary["validation_status"] == "valid"].copy()
        summary = summary[["file", "complete_sets", "waste_area_mm2", "n_max", "set_area_mm2"]].rename(
            columns={
                "n_max": "summary_n_max",
                "set_area_mm2": "summary_set_area_mm2",
            }
        )
        df = df.merge(summary, on="file", how="inner")

    return df


# Strictly the 5 mandatory geometric feature groups (no extra features added)
MODEL_FEATURE_COLUMNS: list[str] = [
    "piece_types",
    "total_pieces_per_set",
    "set_area_mm2",
    "concavity",
    "total_vertices_per_set",
    "sheet_width_mm",
    "sheet_area_mm2",
]


def get_active_feature_columns(df: pd.DataFrame, candidate_cols: Iterable[str] = MODEL_FEATURE_COLUMNS) -> list[str]:
    """Return mandatory feature columns present in `df`."""
    return [c for c in candidate_cols if c in df.columns]
