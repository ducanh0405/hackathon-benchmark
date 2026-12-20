import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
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
    expect(empty.twoOpt.start_point).toBeNull();
    expect(empty.twoOpt.total_rapid_mm).toBe(0);

    const single = optimizeToolpath(input(), circles([[4, 5]]), "official");
    expect(single.piece_count).toBe(1);
    expect(single.twoOpt.cut_order).toEqual([0]);
    expect(single.twoOpt.inter_piece_rapid_mm).toBe(0);
    expect(single.twoOpt.start_point).not.toBeNull();
    expect(single.twoOpt.rapid_segments).toHaveLength(1);
  });

  it("uses the input radius dynamically for 12-point circle boundaries", () => {
    const result = optimizeToolpath(input(3), circles([[0, 0], [10, 0]]), "official", [0, 0]);
    expect(result.original.inter_piece_rapid_mm).toBeCloseTo(4, 8);
    expect(result.original.origin_to_start_mm).toBeCloseTo(3, 8);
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
    expect(result.twoOpt.rapid_segments).toHaveLength(1);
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
