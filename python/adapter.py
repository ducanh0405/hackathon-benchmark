"""Persistent line-oriented worker for PackingSolver's irregular binding."""

import json
import math
import os
from pathlib import Path
import sys
import time
import traceback

import packingsolver.irregular as psi


ROTATIONS = {
    "R2": [(float(a), float(a), False) for a in range(0, 360, 180)],
    "R4": [(float(a), float(a), False) for a in range(0, 360, 90)],
    "R360D": [(float(a), float(a), False) for a in range(360)],
    "R360D15": [(float(a), float(a), False) for a in range(0, 360, 15)],
    "R360C": [(0.0, 360.0, False)],
}
CIRCLE_SIDES = 64


def send_event(attempt_id, event, **fields):
    print(json.dumps({"attempt_id": attempt_id, "event": event, **fields}), flush=True)


def local_vertices(piece):
    vertices = piece["vertices"]
    x0, y0 = vertices[0]
    return [(x - x0, y - y0) for x, y in vertices]


def item_shape(piece, native_circles):
    if "radius" in piece:
        if native_circles:
            return psi.build_circle(piece["radius"])
        # The circumradius keeps the actual disc inside its packing contour.
        r = piece["radius"] / math.cos(math.pi / CIRCLE_SIDES)
        angles = (2 * math.pi * i / CIRCLE_SIDES for i in range(CIRCLE_SIDES))
        return psi.build_shape([(r * math.cos(a), r * math.sin(a)) for a in angles])

    vertices = local_vertices(piece)
    if vertices[-1] == vertices[0]:
        vertices.pop()
    area2 = sum(
        x * ny - nx * y
        for (x, y), (nx, ny) in zip(vertices, vertices[1:] + vertices[:1])
    )
    if area2 < 0:
        vertices.reverse()
    return psi.build_shape(vertices)


def build_instance(recipe, request, native_circles):
    builder = psi.InstanceBuilder()
    builder.set_objective(psi.Objective.Feasibility)
    builder.set_item_item_minimum_spacing(request["gap_mm"])
    builder.add_bin_type(
        psi.build_rectangle(0.0, recipe["L"], 0.0, recipe["W"]),
        copies=1,
        item_bin_minimum_spacing=0.0,
    )
    rotations = ROTATIONS[request["rotation_mode"]]
    for piece in recipe["pieces"]:
        builder.add_item_type(
            item_shape(piece, native_circles),
            copies=request["target_sets"] * piece["quantity"],
            allowed_rotations=[(0.0, 0.0, False)] if "radius" in piece else rotations,
        )
    return builder.build()


def official_layout(solution, pieces, target):
    if solution.number_of_bins() != 1 or not solution.full() or not solution.feasible():
        return None
    counts = [0] * len(pieces)
    vertices = [local_vertices(piece) if "vertices" in piece else None for piece in pieces]
    placements = []
    for item in solution.bin(0).items:
        i = item.item_type_id
        if item.mirror or not 0 <= i < len(pieces):
            return None
        piece = pieces[i]
        set_id = counts[i] // piece["quantity"] + 1
        if set_id > target:
            return None
        counts[i] += 1
        placement = {"set_id": set_id, "piece_id": piece["id"]}
        tx, ty = item.bl_corner.x, item.bl_corner.y
        if vertices[i] is None:
            placement["center"] = [tx, ty]
        else:
            # The binding supplies the local origin after rotation and translation.
            # Rebuild from the input vertices, including their original order.
            radians = math.radians(item.angle)
            c, s = math.cos(radians), math.sin(radians)
            placement["vertices"] = [
                [x * c - y * s + tx, x * s + y * c + ty]
                for x, y in vertices[i]
            ]
        placements.append(placement)
    if any(count != target * piece["quantity"] for count, piece in zip(counts, pieces)):
        return None
    return {"placements": placements}


def solve_request(recipe, directory, request, mem_limit):
    attempt_id = request["attempt_id"]
    target = request["target_sets"]
    if request["rotation_mode"] not in ROTATIONS or target < 1 or request["budget_ms"] <= 0:
        return "unsupported"
    budget = request["budget_ms"] / 1000
    deadline = time.monotonic() + budget
    written = 0
    last = None

    def publish(output):
        nonlocal written, last
        candidate = official_layout(output.solution, recipe["pieces"], target)
        if candidate is None or candidate == last:
            return
        written += 1
        path = directory / f"candidate-{attempt_id}-{written}.json"
        temporary = path.with_suffix(".tmp")
        with temporary.open("w", encoding="utf-8") as f:
            json.dump(candidate, f, allow_nan=False, separators=(",", ":"))
        temporary.replace(path)
        last = candidate
        send_event(attempt_id, "candidate", target_sets=target, path=path.name)

    def optimize(native_circles):
        instance = build_instance(recipe, request, native_circles)
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            return
        parameters = psi.OptimizeParameters()
        parameters.optimization_mode = psi.OptimizationMode.Anytime
        parameters.linear_programming_solver_name = psi.LinearProgrammingSolver.Highs
        parameters.verbosity_level = 0
        parameters.messages_to_stdout = False
        parameters.log_to_stderr = False
        parameters.memory_limit_megabytes = mem_limit
        parameters.time_limit = remaining
        parameters.new_solution_callback = publish
        publish(psi.optimize(instance, parameters))

    has_circles = any("radius" in piece for piece in recipe["pieces"])
    try:
        optimize(native_circles=True)
    except (AttributeError, NotImplementedError, ValueError, RuntimeError) as error:
        circle_error = isinstance(error, (AttributeError, NotImplementedError)) or any(
            word in str(error).lower() for word in ("circle", "circular arc")
        )
        if not has_circles or not circle_error:
            raise
        print(f"PackingSolver native circle fallback: {error}", file=sys.stderr, flush=True)
        optimize(native_circles=False)

    if written:
        return "target_reached"
    if time.monotonic() >= deadline - min(0.02, budget * 0.02):
        return "search_time_limit"
    return "no_full_layout"


def main():
    with Path(sys.argv[1]).open(encoding="utf-8") as f:
        recipe = json.load(f)
    directory = Path(sys.argv[2]).resolve()
    os.chdir(directory)
    mem_limit = max(0, int(os.environ.get("PACKINGSOLVER_MEM_LIMIT_MB", "0")))
    for line in sys.stdin:
        request = json.loads(line)
        reason = solve_request(recipe, directory, request, mem_limit)
        send_event(request["attempt_id"], "finished", reason=reason)


if __name__ == "__main__":
    try:
        main()
    except Exception:
        traceback.print_exc()
        sys.exit(2)
