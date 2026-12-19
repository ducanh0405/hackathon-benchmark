#!/usr/bin/env python3
"""Plot the validated small-input defect scenario saved by the BLF experiment."""

import argparse
import json
from pathlib import Path

import matplotlib.pyplot as plt
from matplotlib.patches import Circle, Patch, Polygon, Rectangle


ROOT = Path(__file__).resolve().parents[1]
DEFAULT_INPUT = ROOT / "results/nd1_exp/inputs/input_C_defect.json"
DEFAULT_SOLUTION = ROOT / "results/nd1_exp/csv/input_C_defect.csv.layouts/run-1.json"
DEFAULT_OUTPUT = ROOT / "docs/defect_layout.png"


def load_json(path: Path) -> dict:
    with path.open(encoding="utf-8") as file:
        return json.load(file)


def draw_layout(input_path: Path, solution_path: Path, output_path: Path) -> None:
    instance = load_json(input_path)
    solution = load_json(solution_path)
    length, width = instance["L"], instance["W"]
    defects = instance.get("defects", [])
    if not defects:
        raise ValueError("The selected input has no defect rectangles")

    pieces = {piece["id"]: piece for piece in instance["pieces"]}
    piece_ids = list(pieces)
    colors = {
        piece_id: plt.colormaps["tab20"](index % 20)
        for index, piece_id in enumerate(piece_ids)
    }

    figure, axis = plt.subplots(figsize=(10, 5.5))
    axis.add_patch(
        Rectangle((0, 0), length, width, fill=False, edgecolor="black", linewidth=2)
    )
    for defect in defects:
        axis.add_patch(
            Rectangle(
                (defect["x"], defect["y"]),
                defect["w"],
                defect["h"],
                facecolor="#ef4444",
                edgecolor="#991b1b",
                hatch="///",
                alpha=0.6,
                linewidth=1.5,
                zorder=3,
            )
        )

    placements = solution["placements"]
    for placement in placements:
        piece_id = placement["piece_id"]
        color = colors[piece_id]
        if "vertices" in placement:
            axis.add_patch(
                Polygon(
                    placement["vertices"],
                    closed=True,
                    facecolor=color,
                    edgecolor="black",
                    alpha=0.8,
                    linewidth=0.8,
                    zorder=2,
                )
            )
        elif "center" in placement and "radius" in pieces[piece_id]:
            axis.add_patch(
                Circle(
                    placement["center"],
                    pieces[piece_id]["radius"],
                    facecolor=color,
                    edgecolor="black",
                    alpha=0.8,
                    linewidth=0.8,
                    zorder=2,
                )
            )
        else:
            raise ValueError(f"Unsupported placement geometry for {piece_id!r}")

    legend = [
        Patch(facecolor=colors[piece_id], edgecolor="black", label=piece_id)
        for piece_id in piece_ids
    ]
    legend.append(
        Patch(facecolor="#ef4444", edgecolor="#991b1b", hatch="///", label="Defect")
    )
    axis.legend(handles=legend, loc="upper left", bbox_to_anchor=(1.02, 1))
    axis.set(
        xlim=(-0.25, length + 0.25),
        ylim=(-0.25, width + 0.25),
        xlabel="Sheet length x (mm)",
        ylabel="Sheet width y (mm)",
        title=f"BLF generic — defect scenario ({len(placements)} placements)",
    )
    axis.set_aspect("equal", adjustable="box")
    axis.grid(True, linewidth=0.35, alpha=0.35)
    figure.tight_layout()
    output_path.parent.mkdir(parents=True, exist_ok=True)
    figure.savefig(output_path, dpi=180, bbox_inches="tight")
    plt.close(figure)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, default=DEFAULT_INPUT)
    parser.add_argument("--solution", type=Path, default=DEFAULT_SOLUTION)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    args = parser.parse_args()
    draw_layout(args.input, args.solution, args.output)
    print(f"Wrote {args.output}")


if __name__ == "__main__":
    main()
