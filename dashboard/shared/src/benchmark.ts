import type { DefectRect } from "./layout.js";

export const CONTEST_MAX_WALL_TIME_MS = 120_000;

export type RunStatus =
  | "ok"
  | "timeout"
  | "invalid_layout"
  | "solver_error"
  | "input_error"
  | "evaluation_error"
  | "in_progress"
  | string;

export type SourceKind = "csv" | "batch_dir" | "phuc_session" | "uploaded";

export interface SourceDescriptor {
  id: string;
  label: string;
  kind: SourceKind;
  path: string;
  runCount: number;
  updatedAt: string;
  readOnly: boolean;
}

export interface BenchmarkRow {
  rowIndex: number;
  sourceId: string;
  sourceLabel: string;
  input: string;
  inputName: string;
  solver: string;
  seed: number | null;
  budgetMs: number;
  safetyOverheadMs: number;
  solverBudgetMs: number | null;
  profile: string;
  timingMode: string;
  packageVersion: string;
  buildMode: string;
  commit: string | null;
  runLabel: string | null;
  parseMs: number;
  solveMs: number | null;
  solverElapsedMs: number | null;
  validateMs: number | null;
  serializeMs: number | null;
  evaluateMs: number | null;
  wallTimeMs: number;
  attributedLocalMs: number;
  completeSets: number | null;
  setAreaMm2: number | null;
  wasteAreaMm2: number | null;
  utilizationRatio: number | null;
  utilizationPct: number | null;
  usedLengthMm: number | null;
  endRemnantAreaMm2: number | null;
  scorePolicy: string;
  scoreWasteAreaMm2: number | null;
  submittedSets: number | null;
  setsWithoutDetectedViolations: number | null;
  incumbentCompleteSets: number | null;
  incumbentPath: string | null;
  incumbentSaveError: string | null;
  firstValidMs: number | null;
  incumbentFoundMs: number | null;
  overrunMs: number | null;
  lateValid: boolean | null;
  lateCompleteSets: number | null;
  lateWasteAreaMm2: number | null;
  status: RunStatus;
  validationStatus: string;
  errorCode: string | null;
  errorMessage: string | null;
  layoutId: string | null;
  incumbentLayoutId: string | null;
}

export interface SolverRankingEntry {
  rank: number;
  tiedWithPrevious: boolean;
  solver: string;
  runsCount: number;
  scoredInputs: number;
  okCount: number;
  timeoutCount: number;
  errorCount: number;
  totalCompleteSets: number;
  totalWasteAreaMm2: number | null;
  meanUtilizationRatio: number | null;
  solveMsMean: number | null;
  solveMsMedian: number | null;
  solveMsMax: number | null;
  strictValidRate: number;
  timeoutRate: number;
  overrunRuns: number;
}

export interface RunsResponse {
  sources: SourceDescriptor[];
  rows: BenchmarkRow[];
  ranking: SolverRankingEntry[];
  selectedSourceId?: string;
  parityVerified: false;
  tieToleranceMm2: number;
}

export interface RunPreset {
  id: string;
  labelEn: string;
  labelVi: string;
  profile: "contest" | "generic";
  timeLimitMs: number;
  safetyOverheadMs: number;
  seed: number;
  saveLayouts: boolean;
  descriptionEn: string;
  descriptionVi: string;
}

export interface BenchJobRequest {
  inputPath: string;
  inputPaths?: string[];
  solvers: string[];
  profile: "contest" | "generic";
  timeLimitMs: number;
  safetyOverheadMs: number;
  seed: number;
  runLabel?: string;
  saveLayouts?: boolean;
  allowed_angles?: number[];
  defects?: DefectRect[];
  toolpath?: { enabled: boolean; home?: [number, number] };
}

export interface BenchJobSnapshot {
  jobId: string;
  status: "running" | "completed" | "failed" | "cancelled";
  startedAt: string;
  finishedAt: string | null;
  outputCsv: string;
  layoutsDir: string;
  sourceId: string | null;
  request: BenchJobRequest;
  logs: string[];
  exitCode: number | null;
  error: string | null;
  toolpathOutputPath?: string;
  toolpathLayoutId?: string;
}

export interface InputFileDescriptor {
  id: string;
  name: string;
  group: "examples" | "train" | "data" | "dir";
  relativePath: string;
  fullPath: string;
  isDirectory: boolean;
}
