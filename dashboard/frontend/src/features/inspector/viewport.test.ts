import { describe, expect, it } from "vitest";
import type { NormalizedPiece } from "@gltech/shared";
import {
  fitViewportToSheet,
  hitTestPiece,
  screenToWorld,
  worldToScreen,
  zoomViewportAroundPoint,
} from "./viewport.js";

describe("2D sheet viewport coordinate math", () => {
  it("maps bottom-left origin (0,0) below top-left sheet points", () => {
    const vp = fitViewportToSheet(6000, 1500, 1000, 400);
    const origin = worldToScreen([0, 0], vp);
    const topRight = worldToScreen([6000, 1500], vp);

    expect(origin[0]).toBeLessThan(topRight[0]);
    expect(origin[1]).toBeGreaterThan(topRight[1]);

    const roundTrip = screenToWorld(topRight, vp);
    expect(roundTrip[0]).toBeCloseTo(6000, 6);
    expect(roundTrip[1]).toBeCloseTo(1500, 6);
  });

  it("keeps the world point stationary under zoomViewportAroundPoint", () => {
    const vp = fitViewportToSheet(6000, 1500, 1000, 400);
    const cursor: [number, number] = [420, 210];
    const worldBefore = screenToWorld(cursor, vp);
    const zoomed = zoomViewportAroundPoint(vp, cursor, 1.5);
    const worldAfter = screenToWorld(cursor, zoomed);

    expect(worldAfter[0]).toBeCloseTo(worldBefore[0], 6);
    expect(worldAfter[1]).toBeCloseTo(worldBefore[1], 6);
  });

  it("hit-tests polygons and circles accurately", () => {
    const pieces: NormalizedPiece[] = [
      {
        index: 0,
        setId: 1,
        pieceId: "P1",
        kind: "polygon",
        vertices: [[0, 0], [100, 0], [100, 100], [0, 100]],
        areaMm2: 10000,
        rotationDeg: 0,
        bbox: { minX: 0, minY: 0, maxX: 100, maxY: 100 },
        minGapMm: 2,
        outOfBounds: false,
      },
      {
        index: 1,
        setId: 2,
        pieceId: "C1",
        kind: "circle",
        center: [250, 50],
        radius: 25,
        areaMm2: Math.PI * 625,
        rotationDeg: 0,
        bbox: { minX: 225, minY: 25, maxX: 275, maxY: 75 },
        minGapMm: 2,
        outOfBounds: false,
      },
    ];

    expect(hitTestPiece([50, 50], pieces)?.pieceId).toBe("P1");
    expect(hitTestPiece([250, 50], pieces)?.pieceId).toBe("C1");
    expect(hitTestPiece([150, 50], pieces)).toBeNull();
    expect(hitTestPiece([50, 50], pieces, new Set([1]))).toBeNull();
  });
});
