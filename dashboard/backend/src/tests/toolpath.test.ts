import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { describe, expect, it, vi } from "vitest";
import { optimizeToolpath, runOptionalToolpath, saveToolpathResult } from "../services/toolpath.js";

const input = (radius = 1) => ({ L: 100, W: 50, pieces: [{ id: "C", quantity: 5, radius }] });
const circles = (centers: number[][]) => ({
  placements: centers.map((center) => ({ set_id: 1, piece_id: "C", center })),
});

describe("optimizeToolpath", () => {
  it("handles zero and one placement without indexing errors", () => {
    const empty = optimizeToolpath(input(), { placements: [] }, "official");
    expect(empty.piece_count).toBe(0);
    expect(empty.twoOpt.cut_order).toHaveLength(0);
    expect(empty.twoOpt.rapid_segments).toHaveLength(0);
    expect(empty.twoOpt.start_point).toBeNull();
    expect(empty.twoOpt.total_rapid_mm).toBe(0);

    const single = optimizeToolpath(input(), circles([[4, 5]]), "official");
    expect(single.piece_count).toBe(1);
    expect(single.twoOpt.cut_order).toEqual([0]);
    expect(single.twoOpt.inter_piece_rapid_mm).toBe(0);
    expect(single.twoOpt.start_point).not.toBeNull();
    expect(single.twoOpt.rapid_segments).toHaveLength(0);
  });

  it("uses the input radius dynamically for 12-point circle boundaries", () => {
    const result = optimizeToolpath(input(3), circles([[0, 0], [10, 0]]), "official", [0, 0]);
    expect(result.original.inter_piece_rapid_mm).toBeCloseTo(4, 8);
    expect(result.original.origin_to_start_mm).toBeCloseTo(3, 8);
  });

  it("uses a placement-level circle radius when supplied", () => {
    const result = optimizeToolpath(input(5), { placements: [
      { set_id: 1, piece_id: "C", center: [0, 0], radius: 1 },
      { set_id: 1, piece_id: "C", center: [10, 0], radius: 1 },
    ] }, "official");
    expect(result.original.inter_piece_rapid_mm).toBeCloseTo(8, 8);
  });

  it("chooses the open-path direction with the cheaper home-to-start leg", () => {
    const result = optimizeToolpath(input(1), circles([[100, 0], [10, 0]]), "official");
    expect(result.twoOpt.cut_order).toEqual([1, 0]);
    expect(result.twoOpt.start_point?.x).toBeCloseTo(11, 8);
    expect(result.twoOpt.total_rapid_mm).toBeCloseTo(99, 8);
  });

  it("supports internal sets and reports a missing circle radius with piece_id", () => {
    const solution = { sets: [{ placements: [
      { piece_id: "C", rotation_deg: 0, translation_mm: [1, 2] },
      { piece_id: "C", rotation_deg: 0, translation_mm: [8, 9] },
    ] }] };
    expect(optimizeToolpath(input(2), solution, "internal").piece_count).toBe(2);
    expect(() => optimizeToolpath({ pieces: [{ id: "C" }] }, circles([[0, 0]]), "official"))
      .toThrow('Circle piece_id "C" is missing a positive radius in inputJson');
  });

  it("samples oversized polygons to at most 24 boundary candidates", () => {
    const vertices = Array.from({ length: 100 }, (_, i) => [Math.cos(i), Math.sin(i)]);
    const result = optimizeToolpath({ L: 10, W: 10, pieces: [{ id: "P" }] }, {
      placements: [{ set_id: 1, piece_id: "P", vertices }],
    }, "official");
    expect(result.twoOpt.rapid_segments).toHaveLength(0);
  });

  it("keeps every route continuous and visits every placement exactly once", () => {
    const result = optimizeToolpath(input(2), circles([[4, 5], [12, 8], [19, 4], [24, 15], [8, 18]]), "official");
    for (const route of [result.original, result.nearestNeighbor, result.twoOpt]) {
      expect(route.cut_order).toHaveLength(result.piece_count);
      expect(new Set(route.cut_order).size).toBe(result.piece_count);
      expect(route.rapid_segments).toHaveLength(Math.max(0, result.piece_count - 1));
      for (let i = 0; i + 1 < route.rapid_segments.length; i++) {
        expect(route.rapid_segments[i].to).toEqual(route.rapid_segments[i + 1].from);
      }
    }
  });

  it("uses local 2-opt candidates and preserves continuity above 200 pieces", () => {
    const centers = Array.from({ length: 201 }, (_, i) => [(i % 20) * 4, Math.floor(i / 20) * 5]);
    const result = optimizeToolpath(input(1), circles(centers), "official");
    expect(result.twoOpt.cut_order).toHaveLength(201);
    expect(new Set(result.twoOpt.cut_order).size).toBe(201);
    expect(result.twoOpt.rapid_segments).toHaveLength(200);
    for (let i = 0; i + 1 < result.twoOpt.rapid_segments.length; i++) {
      expect(result.twoOpt.rapid_segments[i].to).toEqual(result.twoOpt.rapid_segments[i + 1].from);
    }
  });

  it("matches Python rapid distance and start point for the same circle layout", () => {
    const centers = [[4, 5], [12, 8], [19, 4], [24, 15], [8, 18]];
    const tsResult = optimizeToolpath(input(2), circles(centers), "official").twoOpt;
    const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../../../");
    const pythonCode = [
      "import json, sys",
      `sys.path.insert(0, ${JSON.stringify(path.join(repoRoot, "scripts"))})`,
      "from toolpath_opt import boundary_candidates, optimize_route",
      "data = json.load(sys.stdin)",
      "placements = [{'center': c, 'radius': data['radius']} for c in data['centers']]",
      "points = [tuple(p['center']) for p in placements]",
      "candidates = [boundary_candidates(p, {}) for p in placements]",
      "result = optimize_route(points, candidates)",
      "print(json.dumps({'total': result['origin_to_start'] + result['inter_piece_distance'], 'start': result['start_point']}))",
    ].join("\n");
    const pythonResult = JSON.parse(execFileSync(process.env.PYTHON ?? "python", ["-c", pythonCode], {
      input: JSON.stringify({ centers, radius: 2 }), encoding: "utf8",
    })) as { total: number; start: [number, number] };

    expect(tsResult.total_rapid_mm).toBeCloseTo(pythonResult.total, 6);
    expect(tsResult.start_point?.x).toBeCloseTo(pythonResult.start[0], 8);
    expect(tsResult.start_point?.y).toBeCloseTo(pythonResult.start[1], 8);
  });

  it("saves a uniquely named result and returns its outputPath", async () => {
    const directory = await fs.mkdtemp(path.join(os.tmpdir(), "toolpath-test-"));
    try {
      const result = optimizeToolpath(input(), circles([[4, 5]]), "official");
      const first = await saveToolpathResult(result, directory, "layout.json");
      const second = await saveToolpathResult(result, directory, "layout.json");
      expect(first.outputPath).toBeTruthy();
      expect(second.outputPath).not.toBe(first.outputPath);
      expect(JSON.parse(await fs.readFile(first.outputPath!, "utf8")).outputPath).toBe(first.outputPath);
    } finally {
      await fs.rm(directory, { recursive: true, force: true });
    }
  });

  it("does not create a .toolpath.json file when benchmark opt-in is off", async () => {
    const directory = await fs.mkdtemp(path.join(os.tmpdir(), "toolpath-disabled-"));
    try {
      const result = optimizeToolpath(input(), circles([[4, 5]]), "official");
      const writer = vi.fn(async () => {
        const saved = await saveToolpathResult(result, directory, "disabled");
        return saved.outputPath ? { outputPath: saved.outputPath, layoutId: "layout" } : null;
      });
      expect(await runOptionalToolpath(false, writer)).toBeNull();
      expect(writer).not.toHaveBeenCalled();
      expect(await fs.readdir(directory)).toEqual([]);
    } finally {
      await fs.rm(directory, { recursive: true, force: true });
    }
  });
});
