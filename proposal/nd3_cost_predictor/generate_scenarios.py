"""Generate diverse input/2.0 test scenarios for ND1/ND3 experiments.

Creates realistic garment-cutting scenarios in `scenarios/` covering:
- Multiple fabric widths (1200, 1500, 1600, 1800 mm)
- Grain-line / rotation lock constraints (free, [0, 180], [0], mixed)
- Keep-out defect zones (none, low, medium, high severity)
- Combined scenarios (width + grain lock + defects)

Also exports `scenarios_manifest.md`.
"""

from __future__ import annotations

import copy
import json
from pathlib import Path

BASE_DIR = Path(__file__).resolve().parent
REPO_ROOT = BASE_DIR.parent.parent
FIXTURE_INPUTS_DIR = REPO_ROOT / "proposal" / "fixtures" / "inputs"
SCENARIOS_DIR = BASE_DIR / "scenarios"


def load_base_input(name: str) -> dict:
    path = FIXTURE_INPUTS_DIR / f"{name}.json"
    return json.loads(path.read_text(encoding="utf-8"))


def polygon_area(points: list[list[float]]) -> float:
    area = 0.0
    n = len(points)
    for i in range(n):
        x1, y1 = points[i]
        x2, y2 = points[(i + 1) % n]
        area += x1 * y2 - x2 * y1
    return abs(area) * 0.5


def make_rect(x: float, y: float, w: float, h: float) -> list[list[float]]:
    return [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]


def apply_rotations(pieces: list[dict], mode: str) -> list[dict]:
    """Attach `allowed_rotations` according to the requested grain-lock mode."""
    updated = copy.deepcopy(pieces)
    if mode == "free":
        for p in updated:
            p.pop("allowed_rotations", None)
    elif mode == "grain_0_180":
        for p in updated:
            p["allowed_rotations"] = [0, 180]
    elif mode == "grain_0_only":
        for p in updated:
            p["allowed_rotations"] = [0]
    elif mode == "grain_mixed":
        # Larger pieces locked to [0, 180]; smaller auxiliary pieces allow 90-deg turns.
        areas = [polygon_area(p["vertices"]) for p in updated if "vertices" in p]
        median_area = sorted(areas)[len(areas) // 2] if areas else 0.0
        for p in updated:
            p_area = polygon_area(p["vertices"]) if "vertices" in p else 0.0
            if p_area >= median_area:
                p["allowed_rotations"] = [0, 180]
            else:
                p["allowed_rotations"] = [0, 90, 180, 270]
    else:
        raise ValueError(f"Unknown rotation mode: {mode}")
    return updated


def build_keep_out(level: str, L: float, W: float) -> list[dict]:
    """Create keep-out defect polygons strictly inside [0, L] x [0, W]."""
    if level == "none":
        return []
    if level == "low":
        return [
            {
                "id": "defect_spot_1",
                "polygon": make_rect(1400, round(W * 0.30), 220, 180),
                "margin_mm": 10,
                "source": "cv",
            }
        ]
    if level == "medium":
        return [
            {
                "id": "defect_stain_1",
                "polygon": make_rect(950, round(W * 0.18), 360, 260),
                "margin_mm": 10,
                "source": "cv",
            },
            {
                "id": "defect_snag_2",
                "polygon": make_rect(3400, round(W * 0.55), 420, 280),
                "margin_mm": 15,
                "source": "manual",
            },
        ]
    if level == "high":
        return [
            {
                "id": "defect_edge_tear_1",
                "polygon": make_rect(400, 0, 520, round(W * 0.18)),
                "margin_mm": 15,
                "source": "manual",
            },
            {
                "id": "defect_dye_band_2",
                "polygon": make_rect(1850, round(W * 0.35), 480, 340),
                "margin_mm": 12,
                "source": "cv",
            },
            {
                "id": "defect_hole_3",
                "polygon": make_rect(3550, round(W * 0.62), 450, 320),
                "margin_mm": 10,
                "source": "cv",
            },
            {
                "id": "defect_weave_4",
                "polygon": make_rect(4900, round(W * 0.15), 500, 300),
                "margin_mm": 15,
                "source": "manual",
            },
        ]
    raise ValueError(f"Unknown defect level: {level}")


SCENARIO_SPECS = [
    # 1. Baseline free
    {
        "filename": "sc01_free_w1500_set000025.json",
        "group": "Baseline",
        "base_set": "set_000025",
        "L": 6000,
        "W": 1500,
        "rotation_mode": "free",
        "defect_level": "none",
        "note": "Khổ vải chuẩn 1500mm, xoay tự do, không lỗi vải",
    },
    # 2-4. Varying fabric widths
    {
        "filename": "sc02_width_w1200_set000525.json",
        "group": "Khổ vải",
        "base_set": "set_000525",
        "L": 6000,
        "W": 1200,
        "rotation_mode": "free",
        "defect_level": "none",
        "note": "Khổ vải hẹp 1200mm (vải dệt thoi/lụa khổ nhỏ)",
    },
    {
        "filename": "sc03_width_w1600_set000245.json",
        "group": "Khổ vải",
        "base_set": "set_000245",
        "L": 6000,
        "W": 1600,
        "rotation_mode": "free",
        "defect_level": "none",
        "note": "Khổ vải rộng 1600mm (vải thời trang/denim)",
    },
    {
        "filename": "sc04_width_w1800_set000763.json",
        "group": "Khổ vải",
        "base_set": "set_000763",
        "L": 6000,
        "W": 1800,
        "rotation_mode": "free",
        "defect_level": "none",
        "note": "Khổ vải đại 1800mm (vải dệt kim khổ lớn)",
    },
    # 5-7. Grain lock / rotation constraints
    {
        "filename": "sc05_grain_0_180_w1500_set000025.json",
        "group": "Khóa góc",
        "base_set": "set_000025",
        "L": 6000,
        "W": 1500,
        "rotation_mode": "grain_0_180",
        "defect_level": "none",
        "note": "Khóa canh sợi 2 chiều [0, 180] cho toàn bộ mảnh",
    },
    {
        "filename": "sc06_grain_0_only_w1500_set000984.json",
        "group": "Khóa góc",
        "base_set": "set_000984",
        "L": 6000,
        "W": 1500,
        "rotation_mode": "grain_0_only",
        "defect_level": "none",
        "note": "Khóa 1 chiều [0] cho vải có tuyết/nhung/họa tiết một hướng",
    },
    {
        "filename": "sc07_grain_mixed_w1500_set000245.json",
        "group": "Khóa góc",
        "base_set": "set_000245",
        "L": 6000,
        "W": 1500,
        "rotation_mode": "grain_mixed",
        "defect_level": "none",
        "note": "Khóa hỗn hợp: mảnh lớn [0, 180], mảnh phụ [0, 90, 180, 270]",
    },
    # 8-10. Keep-out defect severity levels
    {
        "filename": "sc08_defect_low_w1500_set000525.json",
        "group": "Vùng cấm",
        "base_set": "set_000525",
        "L": 6000,
        "W": 1500,
        "rotation_mode": "free",
        "defect_level": "low",
        "note": "Lỗi ít/nhỏ: 1 vùng cấm từ CV (diện tích ~0.4% tấm)",
    },
    {
        "filename": "sc09_defect_medium_w1500_set000763.json",
        "group": "Vùng cấm",
        "base_set": "set_000763",
        "L": 6000,
        "W": 1500,
        "rotation_mode": "free",
        "defect_level": "medium",
        "note": "Lỗi trung bình: 2 vùng cấm kết hợp CV + thủ công (~2.3% tấm)",
    },
    {
        "filename": "sc10_defect_high_w1500_set000984.json",
        "group": "Vùng cấm",
        "base_set": "set_000984",
        "L": 6000,
        "W": 1500,
        "rotation_mode": "free",
        "defect_level": "high",
        "note": "Lỗi nhiều/lớn: 4 vùng cấm gồm rách biên và loang màu (~6.6% tấm)",
    },
    # 11-12. Combined realistic factory scenarios
    {
        "filename": "sc11_combined_w1200_grain_defect_set000025.json",
        "group": "Kết hợp",
        "base_set": "set_000025",
        "L": 6000,
        "W": 1200,
        "rotation_mode": "grain_0_180",
        "defect_level": "medium",
        "note": "Khổ hẹp 1200mm + khóa canh sợi [0, 180] + 2 vùng lỗi trung bình",
    },
    {
        "filename": "sc12_combined_w1800_nap_defect_set000245.json",
        "group": "Kết hợp",
        "base_set": "set_000245",
        "L": 6000,
        "W": 1800,
        "rotation_mode": "grain_0_only",
        "defect_level": "high",
        "note": "Khổ đại 1800mm + khóa 1 chiều [0] + 4 vùng lỗi lớn",
    },
]

ROTATION_LABELS = {
    "free": "Tự do (không khóa)",
    "grain_0_180": "Khóa 2 chiều [0, 180]",
    "grain_0_only": "Khóa 1 chiều [0]",
    "grain_mixed": "Hỗn hợp ([0, 180] / [0, 90, 180, 270])",
}

DEFECT_LABELS = {
    "none": "Không lỗi (0 vùng)",
    "low": "Ít / nhỏ (1 vùng)",
    "medium": "Trung bình (2 vùng)",
    "high": "Nhiều / lớn (4 vùng)",
}


def generate_all() -> list[dict]:
    SCENARIOS_DIR.mkdir(parents=True, exist_ok=True)
    manifest_rows = []

    for spec in SCENARIO_SPECS:
        base = load_base_input(spec["base_set"])
        L = spec["L"]
        W = spec["W"]
        pieces = apply_rotations(base["pieces"], spec["rotation_mode"])
        keep_out = build_keep_out(spec["defect_level"], L, W)

        payload: dict = {
            "schema": "input/2.0",
            "L": L,
            "W": W,
            "pieces": pieces,
        }
        if keep_out:
            payload["keep_out"] = keep_out

        out_path = SCENARIOS_DIR / spec["filename"]
        out_path.write_text(
            json.dumps(payload, ensure_ascii=False, indent=2) + "\n",
            encoding="utf-8",
        )

        defect_area_mm2 = sum(polygon_area(z["polygon"]) for z in keep_out)
        defect_pct = 100.0 * defect_area_mm2 / (L * W)

        manifest_rows.append(
            {
                "file": f"scenarios/{spec['filename']}",
                "group": spec["group"],
                "base_set": spec["base_set"],
                "L_mm": L,
                "W_mm": W,
                "rotation_lock": ROTATION_LABELS[spec["rotation_mode"]],
                "defect_level": DEFECT_LABELS[spec["defect_level"]],
                "keep_out_count": len(keep_out),
                "keep_out_area_pct": round(defect_pct, 2),
                "note": spec["note"],
            }
        )

    write_manifest_md(manifest_rows)
    return manifest_rows


def write_manifest_md(rows: list[dict]) -> None:
    md_path = BASE_DIR / "scenarios_manifest.md"
    lines = [
        "# Bảng tổng hợp kịch bản thực nghiệm (Input v2)",
        "",
        "Các kịch bản được sinh từ mẫu rập thực tế trong `proposal/fixtures/inputs/` và tuân thủ tuyệt đối schema `input/2.0` (`proposal/contracts/input_v2.schema.json`).",
        "",
        "| File kịch bản | Nhóm | Mẫu gốc | Kích thước L×W (mm) | Khóa góc / Canh sợi | Mức lỗi / Vùng cấm | Tỷ lệ diện tích lỗi (%) | Ghi chú |",
        "| --- | --- | --- | --- | --- | --- | ---: | --- |",
    ]
    for r in rows:
        lines.append(
            f"| `{r['file']}` | {r['group']} | `{r['base_set']}` | "
            f"{r['L_mm']}×{r['W_mm']} | {r['rotation_lock']} | {r['defect_level']} | "
            f"{r['keep_out_area_pct']:.2f}% | {r['note']} |"
        )
    lines.append("")
    md_path.write_text("\n".join(lines), encoding="utf-8")


if __name__ == "__main__":
    rows = generate_all()
    print(f"Generated {len(rows)} input/2.0 scenarios in {SCENARIOS_DIR}")
