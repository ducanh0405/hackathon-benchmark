"""Cutting time and total cost estimator for ND3.

Uses layout files from `proposal/fixtures/layouts/` when available to compute
realistic cutting perimeter and piece-to-piece rapid travel distance, then
scales smoothly to the predicted set count. Falls back to input geometry when
no layout file is available (e.g., on unseen inputs or new v2 scenarios).
"""

from __future__ import annotations

import json
import math
from pathlib import Path

from config import CostAssumptions, DEFAULT_ASSUMPTIONS
from features import polygon_perimeter


def _centroid(points: list[list[float]]) -> tuple[float, float]:
    n = len(points)
    if n == 0:
        return (0.0, 0.0)
    return (sum(p[0] for p in points) / n, sum(p[1] for p in points) / n)


def measure_layout_geometry(layout_path: Path) -> dict[str, float]:
    """Measure cut length, rapid travel length, piece count, and sets from a layout JSON."""
    data = json.loads(layout_path.read_text(encoding="utf-8"))
    placements = data.get("placements", [])
    if not placements:
        return {
            "layout_sets": 0.0,
            "layout_pieces": 0.0,
            "cut_length_mm": 0.0,
            "rapid_length_mm": 0.0,
        }

    distinct_sets = len({p["set_id"] for p in placements})
    cut_length = 0.0
    rapid_length = 0.0
    prev_pos = (0.0, 0.0)

    for p in placements:
        if "vertices" in p:
            verts = p["vertices"]
            cut_length += polygon_perimeter(verts)
            cur_pos = _centroid(verts)
        elif "center" in p and "radius" in p:
            cut_length += 2.0 * math.pi * float(p["radius"])
            cur_pos = (float(p["center"][0]), float(p["center"][1]))
        else:
            continue
        rapid_length += math.hypot(cur_pos[0] - prev_pos[0], cur_pos[1] - prev_pos[1])
        prev_pos = cur_pos

    return {
        "layout_sets": float(distinct_sets),
        "layout_pieces": float(len(placements)),
        "cut_length_mm": cut_length,
        "rapid_length_mm": rapid_length,
    }


def estimate_cut_time_and_cost(
    *,
    sheet_area_mm2: float,
    predicted_sets: float,
    set_perimeter_mm: float,
    total_pieces_per_set: float,
    layout_path: Path | None = None,
    assumptions: CostAssumptions = DEFAULT_ASSUMPTIONS,
) -> dict[str, float]:
    """Estimate cutting time (seconds) and total cost (VND) for one sheet."""
    pred_sets = max(0.0, float(predicted_sets))

    if layout_path is not None and layout_path.exists():
        lm = measure_layout_geometry(layout_path)
        if lm["layout_sets"] > 0:
            scale = pred_sets / lm["layout_sets"]
            cut_length_mm = lm["cut_length_mm"] * scale
            rapid_length_mm = lm["rapid_length_mm"] * scale
            piece_count = lm["layout_pieces"] * scale
        else:
            cut_length_mm = pred_sets * set_perimeter_mm
            piece_count = pred_sets * total_pieces_per_set
            rapid_length_mm = piece_count * 250.0
    else:
        # Geometry-based fallback when no layout is available
        cut_length_mm = pred_sets * set_perimeter_mm
        piece_count = pred_sets * total_pieces_per_set
        # Heuristic average rapid hop (~250 mm between consecutive pieces)
        rapid_length_mm = piece_count * 250.0

    cut_time_s = (
        cut_length_mm / assumptions.cut_speed_mm_s
        + rapid_length_mm / assumptions.rapid_speed_mm_s
        + piece_count * assumptions.pierce_time_s
    )

    sheet_area_m2 = sheet_area_mm2 / 1_000_000.0
    material_cost_vnd = sheet_area_m2 * assumptions.material_vnd_per_m2
    machine_cost_vnd = (cut_time_s / 60.0) * assumptions.machine_vnd_per_min
    labor_cost_vnd = (cut_time_s / 60.0) * assumptions.labor_vnd_per_min
    total_cost_vnd = material_cost_vnd + machine_cost_vnd + labor_cost_vnd

    return {
        "cut_length_mm": round(cut_length_mm, 2),
        "rapid_length_mm": round(rapid_length_mm, 2),
        "cut_time_s": round(cut_time_s, 2),
        "material_cost_vnd": round(material_cost_vnd, 0),
        "machine_cost_vnd": round(machine_cost_vnd, 0),
        "labor_cost_vnd": round(labor_cost_vnd, 0),
        "cost_vnd": round(total_cost_vnd, 0),
    }
