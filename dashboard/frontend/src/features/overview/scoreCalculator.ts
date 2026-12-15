import type { SolverRankingEntry } from "@gltech/shared";

export const TIE_TOLERANCE_MM2 = 0.01;

export interface PairwiseDeltaResult {
  deltaSets: number;
  deltaWaMm2: number | null;
  deltaWaM2: number | null;
  deltaUtilPctPoints: number | null;
  speedupRatio: number | null;
  isTiedOfficial: boolean;
}

export interface SheetWhatIfResult {
  sheetAreaMm2: number;
  sheetAreaM2: number;
  upperBoundSets: number;
  occupiedAreaMm2: number;
  wasteAreaMm2: number;
  wasteAreaM2: number;
  utilizationPct: number;
  gapSetsToUpper: number;
  maxAchievableUtilPct: number;
  requiredSetsForTarget: number | null;
  exceedsSheetArea: boolean;
}

export function computePairwiseDelta(
  solverA: SolverRankingEntry,
  solverB: SolverRankingEntry,
): PairwiseDeltaResult {
  const deltaSets = solverA.totalCompleteSets - solverB.totalCompleteSets;
  const waA = solverA.totalWasteAreaMm2;
  const waB = solverB.totalWasteAreaMm2;
  const deltaWaMm2 = waA !== null && waB !== null ? waA - waB : null;
  const deltaWaM2 = deltaWaMm2 !== null ? deltaWaMm2 / 1_000_000 : null;
  const isTiedOfficial = deltaWaMm2 !== null && Math.abs(deltaWaMm2) < TIE_TOLERANCE_MM2;

  const uA = solverA.meanUtilizationRatio;
  const uB = solverB.meanUtilizationRatio;
  const deltaUtilPctPoints = uA !== null && uB !== null ? (uA - uB) * 100 : null;

  const msA = solverA.solveMsMedian;
  const msB = solverB.solveMsMedian;
  const speedupRatio =
    msA !== null && msB !== null && msA > 0 ? msB / msA : null;

  return {
    deltaSets,
    deltaWaMm2,
    deltaWaM2,
    deltaUtilPctPoints,
    speedupRatio,
    isTiedOfficial,
  };
}

export function computeSheetWhatIf(params: {
  sheetL: number;
  sheetW: number;
  setAreaMm2: number;
  completeSets: number;
  targetUtilPct: number;
}): SheetWhatIfResult {
  const sheetL = Math.max(0, Number.isFinite(params.sheetL) ? params.sheetL : 0);
  const sheetW = Math.max(0, Number.isFinite(params.sheetW) ? params.sheetW : 0);
  const setAreaMm2 = Math.max(0, Number.isFinite(params.setAreaMm2) ? params.setAreaMm2 : 0);
  const completeSets = Math.max(0, Math.floor(Number.isFinite(params.completeSets) ? params.completeSets : 0));
  const targetUtilPct = Math.max(
    0,
    Math.min(100, Number.isFinite(params.targetUtilPct) ? params.targetUtilPct : 0),
  );

  const sheetAreaMm2 = sheetL * sheetW;
  const sheetAreaM2 = sheetAreaMm2 / 1_000_000;
  const upperBoundSets =
    setAreaMm2 > 0 && sheetAreaMm2 > 0 ? Math.floor(sheetAreaMm2 / setAreaMm2) : 0;

  const rawOccupied = completeSets * setAreaMm2;
  const exceedsSheetArea = sheetAreaMm2 > 0 && rawOccupied > sheetAreaMm2;
  const occupiedAreaMm2 = Math.min(sheetAreaMm2, rawOccupied);
  const wasteAreaMm2 = Math.max(0, sheetAreaMm2 - occupiedAreaMm2);
  const wasteAreaM2 = wasteAreaMm2 / 1_000_000;
  const utilizationPct = sheetAreaMm2 > 0 ? (occupiedAreaMm2 / sheetAreaMm2) * 100 : 0;
  const gapSetsToUpper = upperBoundSets - completeSets;
  const maxAchievableUtilPct =
    sheetAreaMm2 > 0 ? ((upperBoundSets * setAreaMm2) / sheetAreaMm2) * 100 : 0;

  const requiredSetsForTarget =
    setAreaMm2 > 0 && sheetAreaMm2 > 0
      ? Math.ceil(((targetUtilPct / 100) * sheetAreaMm2) / setAreaMm2)
      : null;

  return {
    sheetAreaMm2,
    sheetAreaM2,
    upperBoundSets,
    occupiedAreaMm2,
    wasteAreaMm2,
    wasteAreaM2,
    utilizationPct,
    gapSetsToUpper,
    maxAchievableUtilPct,
    requiredSetsForTarget,
    exceedsSheetArea,
  };
}
