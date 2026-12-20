#!/usr/bin/env python3
"""Compare and visualize travel-order heuristics for placement layout JSON."""

from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
from typing import Any


ROOT = Path(__file__).resolve().parent.parent
DEFAULT_LAYOUT_DIR = ROOT / "results" / "local_hybrid.csv.layouts"
DEFAULT_DEFINITION_INPUT = ROOT / "examples" / "contest_input.json"
REPORT_PATH = ROOT / "docs" / "toolpath_results.md"
PLOT_PATH = ROOT / "docs" / "toolpath_comparison.png"
RUN1_PLOT_PATH = ROOT / "docs" / "toolpath_run1_comparison.png"
TOOLPATH_DIR = ROOT / "results" / "toolpath"
RUN1_SHEET_WIDTH = 6_000.0
RUN1_SHEET_HEIGHT = 1_500.0
MAX_POLYGON_CANDIDATES = 24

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


def circle_radius(placement: dict[str, Any], circle_radii: dict[Any, Any]) -> float:
    radius = placement.get("radius")
    if radius is None:
        radius = circle_radii.get(placement.get("piece_id"))
    if radius is None:
        raise ValueError(
            f"circle piece_id {placement.get('piece_id')!r} has no radius in placement or input"
        )
    radius_value = float(radius)
    if not math.isfinite(radius_value) or radius_value <= 0:
        raise ValueError(f"no positive radius available for circle {placement.get('piece_id')!r}")
    return radius_value


def boundary_candidates(
    placement: dict[str, Any], circle_radii: dict[Any, Any]
) -> list[Point]:
    if "vertices" in placement:
        vertices = placement["vertices"]
        points = [finite_point(point[0], point[1]) for point in vertices]
        if not points:
            raise ValueError(f"polygon piece_id {placement.get('piece_id')!r} has no vertices")
        if len(points) > MAX_POLYGON_CANDIDATES:
            step = len(points) / MAX_POLYGON_CANDIDATES
            points = [points[int(index * step)] for index in range(MAX_POLYGON_CANDIDATES)]
        return points

    center = representative_point(placement)
    radius = circle_radius(placement, circle_radii)
    return [
        finite_point(
            center[0] + radius * math.cos(2.0 * math.pi * index / 12),
            center[1] + radius * math.sin(2.0 * math.pi * index / 12),
        )
        for index in range(12)
    ]


def distance(first: Point, second: Point) -> float:
    return math.hypot(first[0] - second[0], first[1] - second[1])


def boundary_distance(first: list[Point], second: list[Point]) -> float:
    return min(distance(a, b) for a in first for b in second)


def choose_pierce_points(
    route: list[int], candidates: list[list[Point]], home: Point, passes: int = 2
) -> list[Point]:
    if not route:
        return []
    pierce = [candidates[index][0] for index in route]
    for _ in range(passes):
        for position, piece_index in enumerate(route):
            previous = home if position == 0 else pierce[position - 1]
            following = pierce[position + 1] if position + 1 < len(route) else None
            pierce[position] = min(
                candidates[piece_index],
                key=lambda point: distance(previous, point)
                + (distance(point, following) if following is not None else 0.0),
            )
    return pierce


def segments_between(points: list[Point]) -> tuple[list[tuple[Point, Point]], float]:
    segments = list(zip(points, points[1:]))
    return segments, sum(distance(start, end) for start, end in segments)


def assert_route_sane(route: list[int], segments: list[tuple[Point, Point]], count: int) -> None:
    if len(route) != count or sorted(route) != list(range(count)):
        raise ValueError("optimized cut order must contain every piece exactly once")
    if len(segments) != max(0, count - 1):
        raise ValueError("rapid segment count must be piece_count - 1")
    if any(segments[index][1] != segments[index + 1][0] for index in range(len(segments) - 1)):
        raise ValueError("rapid segments must form one continuous polyline")


def nearest_neighbor(
    points: list[Point], start: int | None = None, home: Point = (0.0, 0.0),
) -> list[int]:
    if not points:
        return []
    import numpy as np

    coordinates = np.asarray(points, dtype=float)
    remaining = np.ones(len(points), dtype=bool)
    current = (
        min(range(len(points)), key=lambda index: distance(home, points[index]))
        if start is None
        else start
    )
    route = [current]
    remaining[current] = False
    while remaining.any():
        delta = coordinates - coordinates[current]
        available_distances = np.hypot(delta[:, 0], delta[:, 1])
        available_distances[~remaining] = np.inf
        current = int(np.argmin(available_distances))
        route.append(current)
        remaining[current] = False
    return route


def two_opt(
    route: list[int],
    edge_distance: Any,
    home_distances: list[float],
    candidate_neighbors: list[list[int]] | None = None,
) -> list[int]:
    """Improve the open path using actual boundary-to-boundary costs."""
    if len(route) < 2:
        return route.copy()

    route = route.copy()
    exact = len(route) <= 200
    max_iterations = math.inf if exact else 40
    home_starts = sorted(range(len(route)), key=home_distances.__getitem__)[:16]
    iteration = 0
    while iteration < max_iterations:
        iteration += 1
        best_gain = 1e-9
        best_pair: tuple[int, int] | None = None
        positions = {piece: position for position, piece in enumerate(route)}
        for left in range(-1, len(route) - 1):
            if exact:
                rights = range(left + 2, len(route))
            else:
                anchor = route[0] if left < 0 else route[left]
                candidate_rights = {
                    positions[piece]
                    for piece in (candidate_neighbors[anchor] if candidate_neighbors else [])
                }
                if left < 0:
                    candidate_rights.update(positions[piece] for piece in home_starts)
                elif candidate_neighbors:
                    candidate_rights.update(
                        positions[piece] - 1 for piece in candidate_neighbors[route[left + 1]]
                    )
                rights = sorted(
                    right for right in candidate_rights
                    if left + 2 <= right < len(route)
                )
            for right in rights:
                first = route[0] if left < 0 else route[left]
                reversed_first = route[right]
                if left < 0:
                    old_distance = home_distances[route[0]]
                    new_distance = home_distances[reversed_first]
                else:
                    old_distance = edge_distance(first, route[left + 1])
                    new_distance = edge_distance(first, reversed_first)
                if right + 1 < len(route):
                    old_distance += edge_distance(route[right], route[right + 1])
                    new_distance += edge_distance(route[left + 1], route[right + 1])
                gain = old_distance - new_distance
                if gain > best_gain:
                    best_gain = gain
                    best_pair = (left, right)
        if best_pair is None:
            break
        left, right = best_pair
        route[left + 1 : right + 1] = reversed(route[left + 1 : right + 1])
    return route


def read_layout(
    path: Path, circle_radii: dict[Any, Any]
) -> tuple[list[dict[str, Any]], list[Point], list[list[Point]]]:
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError(f"{path.name}: expected a top-level JSON object")
    placements = data.get("placements")
    if not isinstance(placements, list):
        raise ValueError(f"{path.name}: expected a top-level 'placements' array")
    points = []
    candidates = []
    for index, placement in enumerate(placements):
        if not isinstance(placement, dict):
            raise ValueError(f"{path.name}: placement at index {index} must be an object")
        piece_id = placement.get("piece_id")
        try:
            points.append(representative_point(placement))
            candidates.append(boundary_candidates(placement, circle_radii))
        except (IndexError, TypeError, ValueError) as error:
            raise ValueError(
                f"{path.name}: invalid placement piece_id {piece_id!r}: {error}"
            ) from error
    return placements, points, candidates


def nearest_boundary_point(point: Point, candidates: list[Point]) -> tuple[Point, float]:
    nearest = min(candidates, key=lambda candidate: distance(point, candidate))
    return nearest, distance(point, nearest)


def start_candidates(candidates: list[list[Point]], home: Point) -> list[int]:
    count = len(candidates)
    if count <= 200:
        return list(range(count))
    return sorted(
        range(count), key=lambda index: nearest_boundary_point(home, candidates[index])[1]
    )[:16]


def optimize_route(
    points: list[Point], candidates: list[list[Point]], home: Point = (0.0, 0.0)
) -> dict[str, Any]:
    if not points:
        return {
            "route": [], "pierce_points": [], "segments": [], "start_point": None,
            "end_point": None, "origin_to_start": 0.0, "inter_piece_distance": 0.0,
        }

    edge_cache: dict[tuple[int, int], float] = {}

    def edge_distance(first: int, second: int) -> float:
        key = (min(first, second), max(first, second))
        if key not in edge_cache:
            edge_cache[key] = boundary_distance(candidates[key[0]], candidates[key[1]])
        return edge_cache[key]

    home_distances = [nearest_boundary_point(home, piece)[1] for piece in candidates]
    candidate_neighbors = None
    if len(points) > 200:
        import numpy as np

        coordinates = np.asarray(points, dtype=float)
        candidate_neighbors = []
        for index, (x, y) in enumerate(points):
            dx = coordinates[:, 0] - x
            dy = coordinates[:, 1] - y
            nearest = np.argpartition(dx * dx + dy * dy, min(16, len(points) - 1))[:17]
            candidate_neighbors.append([int(other) for other in nearest if int(other) != index])

    start_routes: list[tuple[float, list[int]]] = []
    for start in start_candidates(candidates, home):
        route = nearest_neighbor(points, start, home=home)
        rough_cost = home_distances[route[0]] + sum(
            edge_distance(a, b) for a, b in zip(route, route[1:])
        )
        start_routes.append((rough_cost, route))
    start_routes.sort(key=lambda item: item[0])

    best: tuple[float, list[int], list[Point], float, list[tuple[Point, Point]], float] | None = None
    for _, initial_route in start_routes[: min(8, len(start_routes))]:
        improved_route = two_opt(
            initial_route, edge_distance, home_distances, candidate_neighbors
        )
        for route_candidate in (improved_route, list(reversed(improved_route))):
            pierce_points = choose_pierce_points(route_candidate, candidates, home)
            segments, inter_piece_distance = segments_between(pierce_points)
            start_point = pierce_points[0]
            origin_distance = distance(home, start_point)
            total_distance = origin_distance + inter_piece_distance
            if best is None or total_distance < best[0]:
                best = (
                    total_distance, route_candidate, pierce_points, origin_distance,
                    segments, inter_piece_distance,
                )

    assert best is not None
    _, route, pierce_points, origin_distance, segments, inter_piece_distance = best
    assert_route_sane(route, segments, len(points))
    return {
        "route": route,
        "pierce_points": pierce_points,
        "segments": segments,
        "start_point": pierce_points[0],
        "end_point": pierce_points[-1],
        "origin_to_start": origin_distance,
        "inter_piece_distance": inter_piece_distance,
    }


def write_toolpath_json(result: dict[str, Any]) -> None:
    payload = {
        "start_point": result["start_point"],
        "end_point": result["end_point"],
        "origin_to_start_mm": result["origin_to_start"],
        "inter_piece_rapid_mm": result["inter_piece_distance"],
        "total_rapid_mm": result["origin_to_start"] + result["inter_piece_distance"],
        "cut_order": result["optimized_route"],
        "rapid_segments": [],
    }
    if result["start_point"] is not None:
        payload["rapid_segments"] = [
            [list(start), list(end)] for start, end in result["optimized_segments"]
        ]
    TOOLPATH_DIR.mkdir(parents=True, exist_ok=True)
    output_path = TOOLPATH_DIR / f"{Path(result['name']).stem}.toolpath.json"
    output_path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def draw_toolpath_markers(
    axis: Any,
    result: dict[str, Any],
    bounds: tuple[float, float, float, float] | None = None,
) -> None:
    start = result["start_point"]
    end = result["end_point"]
    if start is None:
        return

    home = result["home"]
    origin_segment = (home, start)
    if bounds is None or segment_intersects_bounds(origin_segment, bounds):
        axis.plot(
            [home[0], start[0]], [home[1], start[1]], linestyle="--", color="tab:green",
            linewidth=0.8, alpha=0.8, label="Gốc → Start",
        )
    for point, marker, color, label in (
        (start, "*", "tab:green", "Start"),
        (end, "s", "tab:red", "End"),
    ):
        if point is None:
            continue
        if bounds is not None:
            min_x, max_x, min_y, max_y = bounds
            if not (min_x <= point[0] <= max_x and min_y <= point[1] <= max_y):
                continue
        axis.scatter(
            [point[0]], [point[1]], marker=marker, color=color,
            s=220 if marker == "*" else 70, edgecolors="black", linewidths=0.7,
            zorder=8, label=label,
        )


def add_direction_arrows(axis: Any, segments: list[tuple[Point, Point]], color: str) -> None:
    if not segments:
        return
    import numpy as np

    starts = np.asarray([segment[0] for segment in segments], dtype=float)
    vectors = np.asarray([segment[1] for segment in segments], dtype=float) - starts
    arrow_starts = starts + 0.55 * vectors
    axis.quiver(
        arrow_starts[:, 0], arrow_starts[:, 1], 0.4 * vectors[:, 0], 0.4 * vectors[:, 1],
        angles="xy", scale_units="xy", scale=1, color=color, width=0.0012,
        headwidth=4, headlength=5, zorder=5,
    )


def percent_reduction(original: float, optimized: float) -> str:
    if original <= 0:
        return "—"
    return f"{100.0 * (original - optimized) / original:.2f}%"


def format_start_details(result: dict[str, Any]) -> tuple[str, str]:
    start_point = result["start_point"]
    if start_point is None:
        return "-", "-"
    return (
        f"({start_point[0]:.2f}, {start_point[1]:.2f})",
        f"{result['origin_to_start']:.2f}",
    )


def analyze_file(
    path: Path,
    circle_radii: dict[Any, Any],
    home: Point = (0.0, 0.0),
    export_json: bool = True,
) -> dict[str, Any]:
    placements, points, candidates = read_layout(path, circle_radii)
    original_route = list(range(len(points)))
    nn_route = nearest_neighbor(points, home=home)
    original_pierce = choose_pierce_points(original_route, candidates, home)
    nn_pierce = choose_pierce_points(nn_route, candidates, home)
    original_segments, original_length = segments_between(original_pierce)
    nn_segments, nn_length = segments_between(nn_pierce)
    optimized = optimize_route(points, candidates, home)
    result = {
        "name": path.name,
        "placements": placements,
        "points": points,
        "boundary_candidates": candidates,
        "original_route": original_route,
        "nn_route": nn_route,
        "optimized_route": optimized["route"],
        "original_segments": original_segments,
        "nn_segments": nn_segments,
        "optimized_segments": optimized["segments"],
        "pierce_points": optimized["pierce_points"],
        "original_length": original_length,
        "nn_length": nn_length,
        "optimized_length": optimized["inter_piece_distance"],
        "start_point": optimized["start_point"],
        "end_point": optimized["end_point"],
        "origin_to_start": optimized["origin_to_start"],
        "inter_piece_distance": optimized["inter_piece_distance"],
        "circle_radii": circle_radii,
        "home": home,
        "source_path": str(path),
    }
    if export_json:
        write_toolpath_json(result)
    return result


def display_path(path: str | Path) -> str:
    resolved = Path(path).resolve()
    try:
        return resolved.relative_to(ROOT).as_posix()
    except ValueError:
        return str(resolved)


def write_report(results: list[dict[str, Any]], plot_source: dict[str, Any] | None) -> None:
    rows = [
        "| Tên file | Số mảnh | Quãng chạy không tải gốc (mm) | Sau Nearest Neighbor (mm) | Giảm NN (%) | Sau 2-opt (mm) | Giảm 2-opt (%) | Điểm hạ dao đầu (x, y) | Home → Start (mm) |",
        "|---|---:|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for result in results:
        original = result["original_length"]
        nn_length = result["nn_length"]
        optimized = result["optimized_length"]
        start_point, origin_distance = format_start_details(result)
        rows.append(
            f"| {result['name']} | {len(result['points'])} | {original:.2f} | "
            f"{nn_length:.2f} | {percent_reduction(original, nn_length)} | "
            f"{optimized:.2f} | {percent_reduction(original, optimized)} | "
            f"{start_point} | {origin_distance} |"
        )
    content = "# Toolpath travel-distance comparison\n\n"
    content += (
        "Mỗi mảnh dùng một pierce point duy nhất; coordinate descent cập nhật pierce point "
        "theo hai láng giềng. 2-opt tối ưu chi phí khoảng cách biên thực tế, hội tụ hoàn toàn "
        "với tối đa 200 mảnh và dùng danh sách láng giềng cục bộ cho layout lớn hơn. "
        "Cột Sau 2-opt chỉ tính rapid giữa các mảnh; chặng từ home được báo riêng. "
        "Hình tròn lấy 12 điểm đều trên chu vi; bán kính lấy từ file input. "
        "Phần trăm giảm tính so với thứ tự gốc.\n\n"
    )
    if plot_source is not None:
        content += (
            f"Ảnh `docs/toolpath_run1_comparison.png` dùng layout "
            f"`{display_path(plot_source['source_path'])}` với {len(plot_source['points'])} mảnh.\n\n"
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
                        circle_radius(placement, result["circle_radii"]),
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
        add_direction_arrows(
            axis, segments, "tab:blue" if title.startswith("Original") else "tab:orange"
        )
        if not title.startswith("Original"):
            draw_toolpath_markers(axis, result)
            for order, point in enumerate(result["pierce_points"], start=1):
                axis.annotate(
                    str(order), point, xytext=(4, 4), textcoords="offset points",
                    fontsize=6, color="tab:orange", zorder=9,
                )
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
    placement: dict[str, Any],
    bounds: tuple[float, float, float, float],
    circle_radii: dict[Any, Any],
) -> bool:
    min_x, max_x, min_y, max_y = bounds
    if "vertices" in placement:
        xs = [point[0] for point in placement["vertices"]]
        ys = [point[1] for point in placement["vertices"]]
        piece_bounds = (min(xs), max(xs), min(ys), max(ys))
    else:
        center_x, center_y = placement["center"]
        radius = circle_radius(placement, circle_radii)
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
            if not placement_intersects_bounds(
                placement, bounds, result["circle_radii"]
            ):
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
                        circle_radius(placement, result["circle_radii"]),
                        fill=False,
                        edgecolor="0.2",
                        linewidth=1.2,
                        label="Đường cắt biên (nét liền)" if not boundary_labeled else None,
                    )
                )
            boundary_labeled = True

        rapid_labeled = False
        pierce_labeled = False
        visible_segments: list[tuple[Point, Point]] = []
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
            visible_segments.append(segment)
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

        add_direction_arrows(axis, visible_segments, color)
        if title.startswith("NN + 2-opt"):
            draw_toolpath_markers(axis, result, bounds)
        axis.set_xlim(min_x, max_x)
        axis.set_ylim(min_y, max_y)
        axis.set_aspect("equal", adjustable="box")
        axis.set_title(title)
        axis.set_xlabel("X (mm)")
        axis.set_ylabel("Y (mm)")
        axis.grid(True, alpha=0.2)
        axis.legend(loc="best", fontsize="small")

    figure.suptitle(
        f"{display_path(result['source_path'])} ({len(result['points'])} mảnh): "
        "đường dao trên tấm vải 6000 × 1500 mm"
    )
    RUN1_PLOT_PATH.parent.mkdir(parents=True, exist_ok=True)
    figure.savefig(RUN1_PLOT_PATH, dpi=180)
    plt.close(figure)


def read_circle_radii(path: Path) -> dict[Any, float]:
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError(f"{path}: expected a top-level JSON object")
    pieces = data.get("pieces")
    if not isinstance(pieces, list):
        raise ValueError(f"{path}: expected a top-level 'pieces' array")

    radii = {}
    for piece in pieces:
        if not isinstance(piece, dict) or "id" not in piece or "radius" not in piece:
            continue
        try:
            radius = float(piece["radius"])
        except (TypeError, ValueError) as error:
            raise ValueError(f"{path}: piece {piece['id']!r} has an invalid radius") from error
        if not math.isfinite(radius) or radius <= 0:
            raise ValueError(f"{path}: piece {piece['id']!r} has an invalid radius")
        radii[piece["id"]] = radius
    return radii


def parse_home(value: str) -> Point:
    coordinates = value.split(",")
    if len(coordinates) != 2:
        raise ValueError("home must be two comma-separated coordinates: x,y")
    return finite_point(float(coordinates[0]), float(coordinates[1]))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "input_dir",
        nargs="?",
        type=Path,
        default=None,
        help=f"directory containing placement JSON files (default: {DEFAULT_LAYOUT_DIR})",
    )
    parser.add_argument(
        "--input",
        type=Path,
        default=DEFAULT_DEFINITION_INPUT,
        help=f"piece definitions JSON (default: {DEFAULT_DEFINITION_INPUT})",
    )
    parser.add_argument(
        "--home",
        type=parse_home,
        default=(0.0, 0.0),
        metavar="X,Y",
        help="CNC machine home coordinates (default: 0,0)",
    )
    parser.add_argument(
        "--run1-source",
        type=Path,
        help="optional run-1 JSON to use for the comparison image",
    )
    args = parser.parse_args()
    layout_dir = args.input_dir or DEFAULT_LAYOUT_DIR
    if args.input_dir is None and not layout_dir.is_dir():
        available_layouts = sorted(
            (ROOT / "results").glob("contest_input-*.csv.layouts"),
            key=lambda path: path.stat().st_mtime,
        )
        if available_layouts:
            layout_dir = available_layouts[-1]
            print(f"Default layout directory missing; using latest available: {display_path(layout_dir)}")
    if not layout_dir.is_dir():
        parser.error(f"input directory does not exist: {layout_dir}")
    if not args.input.is_file():
        parser.error(f"piece-definition input does not exist: {args.input}")
    try:
        circle_radii = read_circle_radii(args.input)
    except (OSError, json.JSONDecodeError, TypeError, ValueError) as error:
        parser.error(str(error))

    layout_files = sorted(layout_dir.glob("*.json"))
    if not layout_files:
        parser.error(f"no .json files found in {layout_dir}")

    try:
        results = [analyze_file(path, circle_radii, args.home) for path in layout_files]
    except (OSError, json.JSONDecodeError, ValueError) as error:
        parser.error(str(error))
    plot_source = next((result for result in results if result["name"] == "run-4.json"), None)
    if plot_source is None and results:
        plot_source = results[0]
        print(f"Warning: run-4.json not found; comparison plot uses {plot_source['name']} instead.")
    if plot_source is not None:
        plot_comparison(plot_source)
    run1_source_path = args.run1_source
    if run1_source_path is not None:
        if not run1_source_path.is_file():
            parser.error(f"run-1 source does not exist: {run1_source_path}")
        try:
            run1_plot_source = analyze_file(
                run1_source_path, circle_radii, args.home, export_json=False
            )
        except (OSError, json.JSONDecodeError, ValueError) as error:
            parser.error(str(error))
    else:
        if args.input_dir is None:
            contest_layouts = list(
                (ROOT / "results").glob("contest_input-*.csv.layouts/run-1.json")
            )
            run1_source_path = (
                max(contest_layouts, key=lambda path: path.stat().st_mtime)
                if contest_layouts
                else layout_dir / "run-1.json"
            )
        else:
            run1_source_path = layout_dir / "run-1.json"
        if run1_source_path.is_file():
            try:
                run1_plot_source = analyze_file(
                    run1_source_path, circle_radii, args.home, export_json=False
                )
            except (OSError, json.JSONDecodeError, ValueError) as error:
                parser.error(str(error))
        else:
            run1_plot_source = None
    if run1_plot_source is not None:
        plot_run1_comparison(run1_plot_source)
    else:
        print("Warning: run-1.json not found; run-1 comparison plot was not generated.")
    table_results = results.copy()
    if run1_plot_source is not None and all(
        Path(result["source_path"]).resolve() != Path(run1_plot_source["source_path"]).resolve()
        for result in results
    ):
        plot_table_row = run1_plot_source.copy()
        plot_table_row["name"] = display_path(plot_table_row["source_path"])
        table_results.append(plot_table_row)
    write_report(table_results, run1_plot_source)

    print("| File | Pieces | Original (mm) | Nearest Neighbor (mm) | NN reduction | Inter-piece 2-opt (mm) | 2-opt reduction | Start point (x, y) | Home -> start (mm) |")
    print("|---|---:|---:|---:|---:|---:|---:|---:|---:|")
    for result in table_results:
        original = result["original_length"]
        nn_length = result["nn_length"]
        optimized = result["optimized_length"]
        start_point, origin_distance = format_start_details(result)
        print(
            f"| {result['name']} | {len(result['points'])} | {original:.2f} | "
            f"{nn_length:.2f} | {percent_reduction(original, nn_length)} | "
            f"{optimized:.2f} | {percent_reduction(original, optimized)} | "
            f"{start_point} | {origin_distance} |"
        )
    print(f"\nMarkdown: {REPORT_PATH.relative_to(ROOT)}")
    if plot_source is not None:
        print(f"Plot: {PLOT_PATH.relative_to(ROOT)}")
    if run1_plot_source is not None:
        print(
            f"Run-1 plot input: {display_path(run1_source_path)} "
            f"({len(run1_plot_source['points'])} pieces)"
        )
        print(f"Run-1 plot: {RUN1_PLOT_PATH.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
