import { describe, expect, it } from "vitest";
import type { InputInstance, InternalSolution, OfficialSolution } from "@gltech/shared";
import { inspectLayoutData } from "../services/geometry.js";

const RECT_CIRCLE_INPUT: InputInstance = {
  L: 6000,
  W: 1500,
  pieces: [
    { id: "R1", quantity: 2, vertices: [[0, 0], [60, 0], [60, 80], [0, 80]] },
    { id: "C1", quantity: 1, radius: 50 },
  ],
};

describe("geometry inspection", () => {
  it("validates official placements and computes exact areas and used length", () => {
    const solution: OfficialSolution = {
      placements: [
        { set_id: 1, piece_id: "R1", vertices: [[0, 0], [60, 0], [60, 80], [0, 80]] },
        { set_id: 1, piece_id: "R1", vertices: [[180, 0], [180, 60], [100, 60], [100, 0]] },
        { set_id: 1, piece_id: "C1", center: [260, 50] },
      ],
    };

    const inspected = inspectLayoutData(RECT_CIRCLE_INPUT, solution);
    expect(inspected.format).toBe("official");
    expect(inspected.completeSets).toBe(1);
    expect(inspected.usedLengthMm).toBe(310);
    expect(inspected.outOfBoundsCount).toBe(0);
    expect(inspected.violationCount).toBe(0);
    expect(inspected.validationStatus).toBe("valid");
    expect(inspected.wasteAreaMm2).toBeCloseTo(9_000_000 - (9600 + Math.PI * 2500), 6);
    expect(inspected.pieceCatalog).toHaveLength(2);
    expect(inspected.pieceCatalog[0]).toMatchObject({
      id: "R1",
      quantity: 2,
      kind: "polygon",
      widthMm: 60,
      heightMm: 80,
      areaMm2: 4800,
    });
    expect(inspected.pieceCatalog[1]).toMatchObject({
      id: "C1",
      quantity: 1,
      kind: "circle",
      radius: 50,
      widthMm: 100,
      heightMm: 100,
    });
  });

  it("transforms internal placements accurately and flags gap violations < 1 mm", () => {
    const simpleInput: InputInstance = {
      L: 500,
      W: 200,
      pieces: [{ id: "SQ", quantity: 2, vertices: [[0, 0], [50, 0], [50, 50], [0, 50]] }],
    };

    const tooClose: InternalSolution = {
      sets: [
        {
          placements: [
            { piece_id: "SQ", rotation_deg: 0, translation_mm: [0, 0] },
            // Gap is 0.5 mm (< 1.0 - 1e-6) -> violation
            { piece_id: "SQ", rotation_deg: 0, translation_mm: [50.5, 0] },
          ],
        },
      ],
    };

    const inspected = inspectLayoutData(simpleInput, tooClose);
    expect(inspected.format).toBe("internal");
    expect(inspected.violationCount).toBe(1);
    expect(inspected.validationStatus).toBe("invalid");
    expect(inspected.minGapMm).toBeCloseTo(0.5, 6);
  });

  it("marks gaps between 1.0 and 1.05 mm as tight warnings", () => {
    const simpleInput: InputInstance = {
      L: 500,
      W: 200,
      pieces: [{ id: "SQ", quantity: 2, vertices: [[0, 0], [50, 0], [50, 50], [0, 50]] }],
    };
    const tightSolution: OfficialSolution = {
      placements: [
        { set_id: 1, piece_id: "SQ", vertices: [[0, 0], [50, 0], [50, 50], [0, 50]] },
        { set_id: 1, piece_id: "SQ", vertices: [[51.02, 0], [101.02, 0], [101.02, 50], [51.02, 50]] },
      ],
    };

    const inspected = inspectLayoutData(simpleInput, tightSolution);
    expect(inspected.violationCount).toBe(0);
    expect(inspected.tightCount).toBe(1);
    expect(inspected.validationStatus).toBe("valid");
  });

  it("detects incomplete sets, unknown pieces, and oversized piece gap violations", () => {
    const bigInput: InputInstance = {
      L: 20000,
      W: 20000,
      pieces: [
        { id: "BIG", quantity: 1, vertices: [[0, 0], [10000, 0], [10000, 10000], [0, 10000]] },
        { id: "SMALL", quantity: 1, vertices: [[0, 0], [10, 0], [10, 10], [0, 10]] },
      ],
    };
    const sol: OfficialSolution = {
      placements: [
        { set_id: 1, piece_id: "BIG", vertices: [[0, 0], [10000, 0], [10000, 10000], [0, 10000]] },
        // Overlaps BIG (oversized > 4096 grid cells)
        { set_id: 1, piece_id: "SMALL", vertices: [[5000, 5000], [5010, 5000], [5010, 5010], [5000, 5010]] },
        // Incomplete set 2 (missing SMALL) + unknown piece
        { set_id: 2, piece_id: "BIG", vertices: [[11000, 0], [19000, 0], [19000, 8000], [11000, 8000]] },
        { set_id: 2, piece_id: "UNKNOWN_ID", vertices: [[11000, 9000], [11010, 9000], [11010, 9010], [11000, 9010]] },
      ],
    };

    const inspected = inspectLayoutData(bigInput, sol);
    expect(inspected.completeSets).toBe(1);
    expect(inspected.violationCount).toBeGreaterThanOrEqual(1);
    expect(inspected.validationStatus).toBe("invalid");
  });

  it("handles sparse official placements without index drift and rejects malformed inputs", () => {
    const sparseSol = {
      placements: [
        { set_id: 1, piece_id: "R1" },
        { set_id: 1, piece_id: "R1", vertices: [[0, 0], [60, 0], [60, 80], [0, 80]] },
        { set_id: 1, piece_id: "C1", center: [200, 100] },
      ],
    } as unknown as OfficialSolution;

    const inspected = inspectLayoutData(RECT_CIRCLE_INPUT, sparseSol);
    expect(inspected.pieces).toHaveLength(2);
    expect(inspected.pieces.map((p) => p.index)).toEqual([0, 1]);

    expect(() =>
      inspectLayoutData({ L: 0, W: 1500, pieces: [] }, { placements: [] }),
    ).toThrow(/Input instance must contain/);
  });
});
