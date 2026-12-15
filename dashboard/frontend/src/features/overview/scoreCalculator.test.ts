import { describe, expect, it } from "vitest";
import type { SolverRankingEntry } from "@gltech/shared";
import { computePairwiseDelta, computeSheetWhatIf } from "./scoreCalculator.js";

function makeRank(overrides: Partial<SolverRankingEntry>): SolverRankingEntry {
  return {
    rank: 1,
    tiedWithPrevious: false,
    solver: "sparrow",
    runsCount: 3,
    scoredInputs: 3,
    okCount: 3,
    timeoutCount: 0,
    errorCount: 0,
    totalCompleteSets: 58,
    totalWasteAreaMm2: 7_559_500.12,
    meanUtilizationRatio: 0.72,
    solveMsMean: 2100,
    solveMsMedian: 2000,
    solveMsMax: 2300,
    strictValidRate: 1,
    timeoutRate: 0,
    overrunRuns: 0,
    ...overrides,
  };
}

describe("scoreCalculator", () => {
  it("computes pairwise delta and official < 0.01 mm2 tie flag", () => {
    const a = makeRank({ solver: "sparrow", totalCompleteSets: 58, totalWasteAreaMm2: 7_559_500.004, solveMsMedian: 2000 });
    const b = makeRank({ solver: "maxrects_bssf", totalCompleteSets: 58, totalWasteAreaMm2: 7_559_500.009, solveMsMedian: 4 });

    const tied = computePairwiseDelta(a, b);
    expect(tied.isTiedOfficial).toBe(true);
    expect(tied.deltaSets).toBe(0);
    expect(tied.speedupRatio).toBeCloseTo(0.002, 4);

    const c = makeRank({ solver: "shelf", totalCompleteSets: 26, totalWasteAreaMm2: 18_757_447.8, meanUtilizationRatio: 0.305, solveMsMedian: 0.1 });
    const diff = computePairwiseDelta(a, c);
    expect(diff.isTiedOfficial).toBe(false);
    expect(diff.deltaSets).toBe(32);
    expect(diff.deltaWaMm2).toBeCloseTo(7_559_500.004 - 18_757_447.8, 4);
    expect(diff.deltaUtilPctPoints).toBeCloseTo(41.5, 4);
  });

  it("computes sheet upper bound, WA, utilization, and target sets accurately", () => {
    const res = computeSheetWhatIf({
      sheetL: 6000,
      sheetW: 1500,
      setAreaMm2: 250_000,
      completeSets: 30,
      targetUtilPct: 85,
    });

    expect(res.sheetAreaMm2).toBe(9_000_000);
    expect(res.upperBoundSets).toBe(36);
    expect(res.wasteAreaMm2).toBe(1_500_000);
    expect(res.utilizationPct).toBeCloseTo(83.333333, 4);
    expect(res.gapSetsToUpper).toBe(6);
    expect(res.requiredSetsForTarget).toBe(31);
    expect(res.exceedsSheetArea).toBe(false);
  });

  it("handles zero setArea and over-capacity Nf safely", () => {
    const zero = computeSheetWhatIf({
      sheetL: 6000,
      sheetW: 1500,
      setAreaMm2: 0,
      completeSets: 5,
      targetUtilPct: 80,
    });
    expect(zero.upperBoundSets).toBe(0);
    expect(zero.requiredSetsForTarget).toBeNull();

    const over = computeSheetWhatIf({
      sheetL: 6000,
      sheetW: 1500,
      setAreaMm2: 1_000_000,
      completeSets: 10,
      targetUtilPct: 90,
    });
    expect(over.exceedsSheetArea).toBe(true);
    expect(over.wasteAreaMm2).toBe(0);
  });
});
