#!/usr/bin/env python3
"""Compare and visualize travel-order heuristics for placement layout JSON."""

from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
from typing import Any


ROOT = Path(__file__).resolve().parent.parent
DEFAULT_INPUT = ROOT / "results" / "local_hybrid.csv.layouts"
REPORT_PATH = ROOT / "docs" / "toolpath_results.md"
PLOT_PATH = ROOT / "docs" / "toolpath_comparison.png"
RUN1_PLOT_PATH = ROOT / "docs" / "toolpath_run1_comparison.png"
RUN1_SHEET_WIDTH = 6_000.0
RUN1_SHEET_HEIGHT = 1_500.0
# Confirmed circle geometry for the default layouts: examples/contest_input.json.
CIRCLE_RADII_MM = {"C1": 50.0}

Point = tuple[float, float]


def finite_point(x: float, y: float) -> Point:
    point = (float(x), float(y))
    if not math.isfinite(point[0]) or not math.isfinite(point[1]):
        raise ValueError("placement coordinates must be finite")
    return point


def polygon_centroid(vertices: list[list[float]]) -> Point:
    """Return the area centroid, falling back to the vertex mean if degenerate."""
    points = [finite_point(point[0], point[1]) for point in vertices]
    if not points:
        raise ValueError("polygon placement has no vertices")

    twice_area = 0.0
    centroid_x = 0.0
    centroid_y = 0.0
    for index, (x1, y1) in enumerate(points):
        x2, y2 = points[(index + 1) % len(points)]
        cross = x1 * y2 - x2 * y1
        twice_area += cross
        centroid_x += (x1 + x2) * cross
        centroid_y += (y1 + y2) * cross

    if abs(twice_area) < 1e-12:
        return finite_point(
            sum(point[0] for point in points) / len(points),
            sum(point[1] for point in points) / len(points),
        )
    return finite_point(centroid_x / (3.0 * twice_area), centroid_y / (3.0 * twice_area))


def representative_point(placement: dict[str, Any]) -> Point:
    if "center" in placement:
        center = placement["center"]
        return finite_point(center[0], center[1])
    if "vertices" in placement:
        return polygon_centroid(placement["vertices"])
    raise ValueError("placement must contain either 'center' or 'vertices'")


def circle_radius(placement: dict[str, Any]) -> float:
    radius = placement.get("radius", CIRCLE_RADII_MM.get(placement.get("piece_id")))
    if radius is None:
        raise ValueError(f"no positive radius available for circle {placement.get('piece_id')!r}")
    radius_value = float(radius)
    if not math.isfinite(radius_value) or radius_value <= 0:
        raise ValueError(f"no positive radius available for circle {placement.get('piece_id')!r}")
    return radius_value


def boundary_candidates(placement: dict[str, Any]) -> list[Point]:
    if "vertices" in placement:
        return [finite_point(point[0], point[1]) for point in placement["vertices"]]

    center = representative_point(placement)
    radius = circle_radius(placement)
    return [
        finite_point(
            center[0] + radius * math.cos(2.0 * math.pi * index / 12),
            center[1] + radius * math.sin(2.0 * math.pi * index / 12),
        )
        for index in range(12)
    ]


def distance(first: Point, second: Point) -> float:
    return math.hypot(first[0] - second[0], first[1] - second[1])


def rapid_segments(
    route: list[int], candidates: list[list[Point]]
) -> tuple[list[tuple[Point, Point]], float]:
    segments = []
    total_distance = 0.0
    for first, second in zip(route, route[1:]):
        start, end = min(
            ((point_a, point_b) for point_a in candidates[first] for point_b in candidates[second]),
            key=lambda pair: distance(pair[0], pair[1]),
        )
        segments.append((start, end))
        total_distance += distance(start, end)
    return segments, total_distance


def nearest_neighbor(points: list[Point]) -> list[int]:
    if not points:
        return []
    remaining = set(range(len(points)))
    current = min(remaining, key=lambda index: distance((0.0, 0.0), points[index]))
    route = [current]
    remaining.remove(current)
    while remaining:
        current = min(remaining, key=lambda index: distance(points[route[-1]], points[index]))
        route.append(current)
        remaining.remove(current)
    return route


def two_opt(route: list[int], points: list[Point]) -> list[int]:
    """Apply bounded best-improvement 2-opt to the open travel path."""
    if len(route) < 4:
        return route.copy()

    route = route.copy()
    large_layout = len(route) > 1_000
    max_iterations = 2 if large_layout else 10
    max_checks_per_iteration = 250_000
    left_stride = max(1, math.ceil((len(route) - 2) / 1_000))
    left_indices = range(0, len(route) - 2, left_stride)
    checks_per_left = max(1, max_checks_per_iteration // len(left_indices))

    for _ in range(max_iterations):
        best_gain = 0.0
        best_pair: tuple[int, int] | None = None
        for left in left_indices:
            old_first_edge = distance(points[route[left]], points[route[left + 1]])
            remaining = len(route) - left - 2
            right_stride = max(1, math.ceil(remaining / checks_per_left))
            for right in range(left + 2, len(route), right_stride):
                old_distance = old_first_edge
                new_distance = distance(points[route[left]], points[route[right]])
                if right + 1 < len(route):
                    old_distance += distance(points[route[right]], points[route[right + 1]])
                    new_distance += distance(points[route[left + 1]], points[route[right + 1]])
                gain = old_distance - new_distance
                if gain > best_gain:
                    best_gain = gain
                    best_pair = (left, right)

        if best_pair is None:
            break
        left, right = best_pair
        route[left + 1 : right + 1] = reversed(route[left + 1 : right + 1])
    return route


def read_layout(path: Path) -> tuple[list[dict[str, Any]], list[Point], list[list[Point]]]:
    data = json.loads(path.read_text(encoding="utf-8"))
    placements = data.get("placements")
    if not isinstance(placements, list):
        raise ValueError(f"{path.name}: expected a top-level 'placements' array")
    points = [representative_point(placement) for placement in placements]
    candidates = [boundary_candidates(placement) for placement in placements]
    return placements, points, candidates


def percent_reduction(original: float, optimized: float) -> str:
    if original <= 0:
        return "—"
    return f"{100.0 * (original - optimized) / original:.2f}%"


def analyze_file(path: Path) -> dict[str, Any]:
    placements, points, candidates = read_layout(path)
    original_route = list(range(len(points)))
    nn_route = nearest_neighbor(points)
    optimized_route = two_opt(nn_route, points)
    original_segments, original_length = rapid_segments(original_route, candidates)
    nn_segments, nn_length = rapid_segments(nn_route, candidates)
    optimized_segments, optimized_length = rapid_segments(optimized_route, candidates)
    return {
        "name": path.name,
        "placements": placements,
        "points": points,
        "boundary_candidates": candidates,
        "original_route": original_route,
        "nn_route": nn_route,
        "optimized_route": optimized_route,
        "original_segments": original_segments,
        "nn_segments": nn_segments,
        "optimized_segments": optimized_segments,
        "original_length": original_length,
        "nn_length": nn_length,
        "optimized_length": optimized_length,
    }


def write_report(results: list[dict[str, Any]]) -> None:
    rows = [
        "| Tên file | Số mảnh | Quãng chạy không tải gốc (mm) | Sau Nearest Neighbor (mm) | Giảm NN (%) | Sau 2-opt (mm) | Giảm 2-opt (%) |",
        "|---|---:|---:|---:|---:|---:|---:|",
    ]
    for result in results:
        original = result["original_length"]
        nn_length = result["nn_length"]
        optimized = result["optimized_length"]
        rows.append(
            f"| {result['name']} | {len(result['points'])} | {original:.2f} | "
            f"{nn_length:.2f} | {percent_reduction(original, nn_length)} | "
            f"{optimized:.2f} | {percent_reduction(original, optimized)} |"
        )
    content = "# Toolpath travel-distance comparison\n\n"
    content += (
        "Thứ tự mảnh được xác định bằng centroid (tâm với hình tròn); rapid distance được đo bằng "
        "tổng các đoạn thẳng ngắn nhất giữa ứng viên trên biên của từng cặp mảnh liên tiếp. "
        "Hình tròn lấy 12 điểm đều trên chu vi; C1 dùng bán kính 50 mm. Phần trăm giảm tính so với thứ tự gốc.\n\n"
    )
    REPORT_PATH.parent.mkdir(parents=True, exist_ok=True)
    REPORT_PATH.write_text(content + "\n".join(rows) + "\n", encoding="utf-8")


def plot_comparison(result: dict[str, Any]) -> None:
    import matplotlib.pyplot as plt
    from matplotlib.patches import Circle, Polygon

    placements = result["placements"]
    routes = [result["original_segments"], result["optimized_segments"]]
    titles = ["Original placement order", "Nearest Neighbor + 2-opt"]
    figure, axes = plt.subplots(1, 2, figsize=(14, 6), constrained_layout=True)

    for axis, segments, title in zip(axes, routes, titles):
        boundary_labeled = False
        pierce_points_labeled = False
        for placement in placements:
            if "vertices" in placement:
                axis.add_patch(
                    Polygon(
                        placement["vertices"],
                        closed=True,
                        fill=False,
                        edgecolor="0.2",
                        linewidth=1.5,
                        label="Đường cắt biên (nét liền)" if not boundary_labeled else None,
                    )
                )
                boundary_labeled = True
            elif "center" in placement:
                axis.add_patch(
                    Circle(
                        placement["center"],
                        circle_radius(placement),
                        fill=False,
                        edgecolor="0.2",
                        linewidth=1.5,
                        label="Đường cắt biên (nét liền)" if not boundary_labeled else None,
                    )
                )
                boundary_labeled = True

        for segment_index, (start, end) in enumerate(segments):
            axis.plot(
                [start[0], end[0]],
                [start[1], end[1]],
                "--",
                color="tab:blue" if title.startswith("Original") else "tab:orange",
                linewidth=1.0,
                label="Di chuyển không tải (nhấc dao, nét đứt)" if segment_index == 0 else None,
            )
            axis.scatter(
                [start[0], end[0]],
                [start[1], end[1]],
                color="tab:blue" if title.startswith("Original") else "tab:orange",
                s=12,
                zorder=4,
                label="Điểm vào/ra dao" if not pierce_points_labeled else None,
            )
            pierce_points_labeled = True
        axis.set_title(title)
        axis.set_xlabel("X (mm)")
        axis.set_ylabel("Y (mm)")
        axis.set_aspect("equal", adjustable="datalim")
        axis.grid(True, alpha=0.2)
        axis.legend(loc="best")

    figure.suptitle(f"{result['name']}: travel path and piece boundaries")
    PLOT_PATH.parent.mkdir(parents=True, exist_ok=True)
    figure.savefig(PLOT_PATH, dpi=180)
    plt.close(figure)


def placement_intersects_bounds(
    placement: dict[str, Any], bounds: tuple[float, float, float, float]
) -> bool:
    min_x, max_x, min_y, max_y = bounds
    if "vertices" in placement:
        xs = [point[0] for point in placement["vertices"]]
        ys = [point[1] for point in placement["vertices"]]
        piece_bounds = (min(xs), max(xs), min(ys), max(ys))
    else:
        center_x, center_y = placement["center"]
        radius = circle_radius(placement)
        piece_bounds = (
            center_x - radius,
            center_x + radius,
            center_y - radius,
            center_y + radius,
        )
    return not (
        piece_bounds[1] < min_x
        or piece_bounds[0] > max_x
        or piece_bounds[3] < min_y
        or piece_bounds[2] > max_y
    )


def segment_intersects_bounds(
    segment: tuple[Point, Point], bounds: tuple[float, float, float, float]
) -> bool:
    (x1, y1), (x2, y2) = segment
    min_x, max_x, min_y, max_y = bounds
    return not (
        max(x1, x2) < min_x
        or min(x1, x2) > max_x
        or max(y1, y2) < min_y
        or min(y1, y2) > max_y
    )


def plot_run1_comparison(result: dict[str, Any]) -> None:
    import matplotlib.pyplot as plt
    from matplotlib.patches import Circle, Polygon, Rectangle

    sheet_bounds = (0.0, RUN1_SHEET_WIDTH, 0.0, RUN1_SHEET_HEIGHT)
    zoom_bounds = (0.0, 800.0, 0.0, 500.0)
    panels = [
        ("Thứ tự gốc · toàn cảnh", result["original_segments"], sheet_bounds),
        ("NN + 2-opt · toàn cảnh", result["optimized_segments"], sheet_bounds),
        ("Thứ tự gốc · góc phóng to", result["original_segments"], zoom_bounds),
        ("NN + 2-opt · góc phóng to", result["optimized_segments"], zoom_bounds),
    ]
    figure, axes = plt.subplots(2, 2, figsize=(16, 10), constrained_layout=True)

    for axis, (title, segments, bounds) in zip(axes.flat, panels):
        min_x, max_x, min_y, max_y = bounds
        axis.add_patch(
            Rectangle(
                (0.0, 0.0),
                RUN1_SHEET_WIDTH,
                RUN1_SHEET_HEIGHT,
                fill=False,
                edgecolor="0.5",
                linewidth=0.8,
                linestyle="-",
                label="Tấm vải 6000 × 1500 mm",
            )
        )
        boundary_labeled = False
        for placement in result["placements"]:
            if not placement_intersects_bounds(placement, bounds):
                continue
            if "vertices" in placement:
                axis.add_patch(
                    Polygon(
                        placement["vertices"],
                        closed=True,
                        fill=False,
                        edgecolor="0.2",
                        linewidth=1.2,
                        label="Đường cắt biên (nét liền)" if not boundary_labeled else None,
                    )
                )
            else:
                axis.add_patch(
                    Circle(
                        placement["center"],
                        circle_radius(placement),
                        fill=False,
                        edgecolor="0.2",
                        linewidth=1.2,
                        label="Đường cắt biên (nét liền)" if not boundary_labeled else None,
                    )
                )
            boundary_labeled = True

        rapid_labeled = False
        pierce_labeled = False
        color = "tab:blue" if title.startswith("Thứ tự gốc") else "tab:orange"
        for segment in segments:
            if not segment_intersects_bounds(segment, bounds):
                continue
            start, end = segment
            axis.plot(
                [start[0], end[0]],
                [start[1], end[1]],
                "--",
                color=color,
                linewidth=0.8,
                label="Di chuyển không tải (nét đứt)" if not rapid_labeled else None,
            )
            rapid_labeled = True
            axis.scatter(
                [start[0], end[0]],
                [start[1], end[1]],
                color=color,
                s=8,
                zorder=4,
                label="Điểm vào/ra dao" if not pierce_labeled else None,
            )
            pierce_labeled = True

        axis.set_xlim(min_x, max_x)
        axis.set_ylim(min_y, max_y)
        axis.set_aspect("equal", adjustable="box")
        axis.set_title(title)
        axis.set_xlabel("X (mm)")
        axis.set_ylabel("Y (mm)")
        axis.grid(True, alpha=0.2)
        axis.legend(loc="best", fontsize="small")

    figure.suptitle("run-1.json: đường dao trên tấm vải 6000 × 1500 mm")
    RUN1_PLOT_PATH.parent.mkdir(parents=True, exist_ok=True)
    figure.savefig(RUN1_PLOT_PATH, dpi=180)
    plt.close(figure)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "input_dir",
        nargs="?",
        type=Path,
        default=DEFAULT_INPUT,
        help=f"directory containing placement JSON files (default: {DEFAULT_INPUT})",
    )
    parser.add_argument(
        "--run1-source",
        type=Path,
        help="optional run-1 JSON to use for the comparison image",
    )
    args = parser.parse_args()
    if not args.input_dir.is_dir():
        parser.error(f"input directory does not exist: {args.input_dir}")

    layout_files = sorted(args.input_dir.glob("*.json"))
    if not layout_files:
        parser.error(f"no .json files found in {args.input_dir}")

    results = [analyze_file(path) for path in layout_files]
    write_report(results)
    plot_source = next((result for result in results if result["name"] == "run-4.json"), None)
    if plot_source is not None:
        plot_comparison(plot_source)
    else:
        print("Warning: run-4.json not found; comparison plot was not generated.")
    run1_source_path = args.run1_source
    run1_plot_source = next((result for result in results if result["name"] == "run-1.json"), None)
    if run1_source_path is not None:
        if not run1_source_path.is_file():
            parser.error(f"run-1 source does not exist: {run1_source_path}")
        run1_plot_source = analyze_file(run1_source_path)
    elif args.input_dir.resolve() == DEFAULT_INPUT.resolve():
        contest_layouts = sorted(
            (ROOT / "results").glob("contest_input-*.csv.layouts/run-1.json")
        )
        if len(contest_layouts) != 1:
            parser.error(
                "expected exactly one contest_input run-1 layout; pass --run1-source to select one"
            )
        run1_source_path = contest_layouts[0]
        run1_plot_source = analyze_file(run1_source_path)
    elif run1_plot_source is not None:
        run1_source_path = args.input_dir / "run-1.json"
    if run1_plot_source is not None:
        plot_run1_comparison(run1_plot_source)
    else:
        print("Warning: run-1.json not found; run-1 comparison plot was not generated.")

    print("| File | Pieces | Original (mm) | Nearest Neighbor (mm) | NN reduction | 2-opt (mm) | 2-opt reduction |")
    print("|---|---:|---:|---:|---:|---:|---:|")
    for result in results:
        original = result["original_length"]
        nn_length = result["nn_length"]
        optimized = result["optimized_length"]
        print(
            f"| {result['name']} | {len(result['points'])} | {original:.2f} | "
            f"{nn_length:.2f} | {percent_reduction(original, nn_length)} | "
            f"{optimized:.2f} | {percent_reduction(original, optimized)} |"
        )
    print(f"\nMarkdown: {REPORT_PATH.relative_to(ROOT)}")
    if plot_source is not None:
        print(f"Plot: {PLOT_PATH.relative_to(ROOT)}")
    if run1_plot_source is not None:
        print(f"Run-1 plot input: {run1_source_path}")
        print(f"Run-1 plot: {RUN1_PLOT_PATH.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
