import crypto from "node:crypto";
import fs from "node:fs";
import fsp from "node:fs/promises";
import path from "node:path";
import { parse } from "csv-parse/sync";
import {
  CONTEST_MAX_WALL_TIME_MS,
  type BenchmarkRow,
  type SolverRankingEntry,
  type SourceDescriptor,
  type SourceKind,
} from "@gltech/shared";
import type { AppPaths } from "../config/paths.js";

export const TIE_TOLERANCE_MM2 = 0.01;

export interface LayoutRef {
  layoutId: string;
  layoutPath: string;
  inputPath: string;
  sourceId: string;
  sourceLabel: string;
  row: BenchmarkRow;
}

export interface CsvStoreSnapshot {
  sources: SourceDescriptor[];
  rows: BenchmarkRow[];
  ranking: SolverRankingEntry[];
  layoutsById: Map<string, LayoutRef>;
}

function parseOptionalNumber(raw: string | undefined): number | null {
  if (raw === undefined || raw === null) return null;
  const trimmed = String(raw).trim();
  if (trimmed === "") return null;
  const num = Number(trimmed);
  return Number.isFinite(num) ? num : null;
}

function parseOptionalBoolean(raw: string | undefined): boolean | null {
  if (raw === undefined || raw === null) return null;
  const trimmed = String(raw).trim().toLowerCase();
  if (trimmed === "true") return true;
  if (trimmed === "false") return false;
  return null;
}

function parseOptionalString(raw: string | undefined): string | null {
  if (raw === undefined || raw === null) return null;
  const trimmed = String(raw).trim();
  return trimmed === "" ? null : trimmed;
}

function makeHashId(input: string): string {
  return crypto.createHash("sha1").update(input).digest("hex").slice(0, 12);
}

export function resolveInputFullPath(rawInput: string, repoRoot: string): string {
  if (path.isAbsolute(rawInput)) {
    return rawInput;
  }
  return path.resolve(repoRoot, rawInput);
}

export function parseBenchmarkCsvContent(
  csvText: string,
  meta: {
    sourceId: string;
    sourceLabel: string;
    csvPath: string;
    repoRoot: string;
    ordinalOffset?: number;
  },
): { rows: BenchmarkRow[]; layoutRefs: LayoutRef[] } {
  const records = parse(csvText, {
    columns: true,
    skip_empty_lines: true,
    relax_column_count: true,
    bom: true,
  }) as Record<string, string>[];

  const rows: BenchmarkRow[] = [];
  const layoutRefs: LayoutRef[] = [];
  const baseDir = path.dirname(meta.csvPath);

  records.forEach((rec, idx) => {
    const ordinal = (meta.ordinalOffset ?? 0) + idx + 1;
    const rawInput = rec.input ?? "";
    const resolvedInput = resolveInputFullPath(rawInput, meta.repoRoot);
    const inputName = path.basename(rawInput) || rawInput;

    const candidateLayout = `${meta.csvPath}.layouts${path.sep}run-${ordinal}.json`;
    let layoutId: string | null = null;
    if (fs.existsSync(candidateLayout)) {
      layoutId = makeHashId(`layout:${candidateLayout}`);
    }

    const rawIncumbent = parseOptionalString(rec.incumbent_path);
    const candidateIncumbent = rawIncumbent
      ? path.isAbsolute(rawIncumbent)
        ? rawIncumbent
        : path.resolve(meta.repoRoot, rawIncumbent)
      : path.join(baseDir, `${path.basename(meta.csvPath)}.incumbents`, `run-${ordinal}.json`);
    let incumbentLayoutId: string | null = null;
    if (candidateIncumbent && fs.existsSync(candidateIncumbent)) {
      incumbentLayoutId = makeHashId(`incumbent:${candidateIncumbent}`);
    }

    const parseMs = parseOptionalNumber(rec.parse_ms) ?? 0;
    const solveMs = parseOptionalNumber(rec.solve_ms);
    const solverElapsedMs = parseOptionalNumber(rec.solver_elapsed_ms);
    const wallTimeMs = parseOptionalNumber(rec.wall_time_ms) ?? 0;
    const attributedLocalMs = parseOptionalNumber(rec.attributed_local_ms) ?? 0;
    const maxObservedMs = Math.max(
      attributedLocalMs,
      wallTimeMs,
      solverElapsedMs ?? 0,
      solveMs ?? 0,
    );
    const profile = rec.profile ?? "contest";
    const rawStatus = rec.status ?? "unknown";
    const exceeded120s = profile === "contest" && maxObservedMs > CONTEST_MAX_WALL_TIME_MS;
    const normalizedStatus = exceeded120s ? "timeout" : rawStatus;
    const forcedTimeoutFromOk = exceeded120s && rawStatus === "ok";
    const rawCompleteSets = parseOptionalNumber(rec.complete_sets);
    const rawSetArea = parseOptionalNumber(rec.set_area_mm2);
    const rawWasteArea = parseOptionalNumber(rec.waste_area_mm2);
    const inferredSheetAreaMm2 =
      rawCompleteSets !== null && rawSetArea !== null && rawWasteArea !== null
        ? rawWasteArea + rawCompleteSets * rawSetArea
        : null;

    const row: BenchmarkRow = {
      rowIndex: ordinal,
      sourceId: meta.sourceId,
      sourceLabel: meta.sourceLabel,
      input: rawInput,
      inputName,
      solver: rec.solver ?? "unknown",
      seed: parseOptionalNumber(rec.seed),
      budgetMs: parseOptionalNumber(rec.budget_ms) ?? 0,
      safetyOverheadMs: parseOptionalNumber(rec.safety_overhead_ms) ?? 0,
      solverBudgetMs: parseOptionalNumber(rec.solver_budget_ms),
      profile,
      timingMode: rec.timing_mode ?? "shared_input_local",
      packageVersion: rec.package_version ?? "",
      buildMode: rec.build_mode ?? "release",
      commit: parseOptionalString(rec.commit),
      runLabel: parseOptionalString(rec.run_label),
      parseMs,
      solveMs,
      solverElapsedMs,
      validateMs: parseOptionalNumber(rec.validate_ms),
      serializeMs: parseOptionalNumber(rec.serialize_ms),
      evaluateMs: parseOptionalNumber(rec.evaluate_ms),
      wallTimeMs,
      attributedLocalMs,
      completeSets: forcedTimeoutFromOk ? null : rawCompleteSets,
      setAreaMm2: rawSetArea,
      wasteAreaMm2: forcedTimeoutFromOk ? null : rawWasteArea,
      utilizationRatio: forcedTimeoutFromOk ? null : parseOptionalNumber(rec.utilization_ratio),
      utilizationPct: forcedTimeoutFromOk ? null : parseOptionalNumber(rec.utilization_pct),
      usedLengthMm: parseOptionalNumber(rec.used_length_mm),
      endRemnantAreaMm2: parseOptionalNumber(rec.end_remnant_area_mm2),
      scorePolicy: rec.score_policy ?? "conservative_whole_test",
      scoreWasteAreaMm2: forcedTimeoutFromOk
        ? inferredSheetAreaMm2
        : parseOptionalNumber(rec.score_waste_area_mm2),
      submittedSets: parseOptionalNumber(rec.submitted_sets),
      setsWithoutDetectedViolations: parseOptionalNumber(rec.sets_without_detected_violations),
      incumbentCompleteSets: parseOptionalNumber(rec.incumbent_complete_sets),
      incumbentPath: rawIncumbent,
      incumbentSaveError: parseOptionalString(rec.incumbent_save_error),
      firstValidMs: parseOptionalNumber(rec.first_valid_ms),
      incumbentFoundMs: parseOptionalNumber(rec.incumbent_found_ms),
      overrunMs:
        parseOptionalNumber(rec.overrun_ms) ??
        (exceeded120s ? maxObservedMs - CONTEST_MAX_WALL_TIME_MS : null),
      lateValid: parseOptionalBoolean(rec.late_valid),
      lateCompleteSets: parseOptionalNumber(rec.late_complete_sets),
      lateWasteAreaMm2: parseOptionalNumber(rec.late_waste_area_mm2),
      status: normalizedStatus,
      validationStatus: rec.validation_status ?? "skipped",
      errorCode: parseOptionalString(rec.error_code) ?? (exceeded120s ? "deadline_exceeded" : null),
      errorMessage:
        parseOptionalString(rec.error_message) ??
        (exceeded120s ? `Exceeded 120s limit (${(maxObservedMs / 1000).toFixed(2)}s)` : null),
      layoutId,
      incumbentLayoutId,
    };

    rows.push(row);

    if (layoutId) {
      layoutRefs.push({
        layoutId,
        layoutPath: candidateLayout,
        inputPath: resolvedInput,
        sourceId: meta.sourceId,
        sourceLabel: meta.sourceLabel,
        row,
      });
    }
    if (incumbentLayoutId && candidateIncumbent) {
      layoutRefs.push({
        layoutId: incumbentLayoutId,
        layoutPath: candidateIncumbent,
        inputPath: resolvedInput,
        sourceId: meta.sourceId,
        sourceLabel: meta.sourceLabel,
        row,
      });
    }
  });

  return { rows, layoutRefs };
}

export function computeRanking(
  rows: BenchmarkRow[],
  tieToleranceMm2 = TIE_TOLERANCE_MM2,
): SolverRankingEntry[] {
  const bySolver = new Map<string, BenchmarkRow[]>();
  for (const row of rows) {
    const list = bySolver.get(row.solver) ?? [];
    list.push(row);
    bySolver.set(row.solver, list);
  }

  const summaries: Omit<SolverRankingEntry, "rank" | "tiedWithPrevious">[] = [];
  for (const [solver, solverRows] of bySolver.entries()) {
    const runsCount = solverRows.length;
    let okCount = 0;
    let timeoutCount = 0;
    let errorCount = 0;
    let totalCompleteSets = 0;
    let scoredInputs = 0;
    let totalWaste = 0;
    let hasScored = false;
    let utilSum = 0;
    let overrunRuns = 0;
    const solveMsList: number[] = [];

    for (const r of solverRows) {
      if (r.status === "ok") {
        okCount++;
        totalCompleteSets += r.completeSets ?? 0;
        utilSum += r.utilizationRatio ?? 0;
      } else if (r.status === "timeout") {
        timeoutCount++;
      } else if (r.status !== "in_progress") {
        errorCount++;
      }

      // Strictly use scoreWasteAreaMm2; never fold lateWasteAreaMm2 into official score.
      if (r.scoreWasteAreaMm2 !== null) {
        totalWaste += r.scoreWasteAreaMm2;
        scoredInputs++;
        hasScored = true;
      }
      if (r.overrunMs !== null && r.overrunMs > 0) {
        overrunRuns++;
      }
      if (r.solveMs !== null) {
        solveMsList.push(r.solveMs);
      }
    }

    solveMsList.sort((a, b) => a - b);
    const solveMsCount = solveMsList.length;
    const solveMsMax = solveMsCount > 0 ? solveMsList[solveMsCount - 1] : null;
    const solveMsMean =
      solveMsCount > 0 ? solveMsList.reduce((acc, v) => acc + v, 0) / solveMsCount : null;
    const solveMsMedian =
      solveMsCount === 0
        ? null
        : solveMsCount % 2 === 1
          ? solveMsList[Math.floor(solveMsCount / 2)]
          : (solveMsList[solveMsCount / 2 - 1] + solveMsList[solveMsCount / 2]) / 2;

    summaries.push({
      solver,
      runsCount,
      scoredInputs,
      okCount,
      timeoutCount,
      errorCount,
      totalCompleteSets,
      totalWasteAreaMm2: hasScored ? totalWaste : null,
      meanUtilizationRatio: scoredInputs > 0 ? utilSum / scoredInputs : null,
      solveMsMean,
      solveMsMedian,
      solveMsMax,
      strictValidRate: runsCount > 0 ? okCount / runsCount : 0,
      timeoutRate: runsCount > 0 ? timeoutCount / runsCount : 0,
      overrunRuns,
    });
  }

  summaries.sort((a, b) => {
    if (a.totalWasteAreaMm2 === null && b.totalWasteAreaMm2 === null) {
      return a.solver.localeCompare(b.solver);
    }
    if (a.totalWasteAreaMm2 === null) return 1;
    if (b.totalWasteAreaMm2 === null) return -1;
    if (a.totalWasteAreaMm2 !== b.totalWasteAreaMm2) {
      return a.totalWasteAreaMm2 - b.totalWasteAreaMm2;
    }
    return b.totalCompleteSets - a.totalCompleteSets || a.solver.localeCompare(b.solver);
  });

  const ranked: SolverRankingEntry[] = [];
  let groupAnchorWaste: number | null = null;
  let groupRank = 1;
  for (let i = 0; i < summaries.length; i++) {
    const curr = summaries[i];
    const tied =
      i > 0 &&
      groupAnchorWaste !== null &&
      curr.totalWasteAreaMm2 !== null &&
      Math.abs(curr.totalWasteAreaMm2 - groupAnchorWaste) < tieToleranceMm2;

    if (!tied) {
      groupAnchorWaste = curr.totalWasteAreaMm2;
      groupRank = i + 1;
    }

    ranked.push({
      ...curr,
      rank: tied ? groupRank : i + 1,
      tiedWithPrevious: tied,
    });
  }
  return ranked;
}

async function scanCsvFiles(dir: string): Promise<string[]> {
  if (!fs.existsSync(dir)) return [];
  const results: string[] = [];
  const entries = await fsp.readdir(dir, { withFileTypes: true });
  for (const entry of entries) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (
        entry.name.endsWith(".layouts") ||
        entry.name.endsWith(".incumbents") ||
        entry.name === "node_modules"
      ) {
        continue;
      }
      results.push(...(await scanCsvFiles(full)));
    } else if (entry.isFile() && entry.name.toLowerCase().endsWith(".csv")) {
      results.push(full);
    }
  }
  return results;
}

async function loadPhucSessionReadOnly(
  sessionDir: string,
  repoRoot: string,
): Promise<{
  source: SourceDescriptor;
  rows: BenchmarkRow[];
  layoutRefs: LayoutRef[];
} | null> {
  const runsDir = path.join(sessionDir, "runs");
  if (!fs.existsSync(runsDir)) return null;

  const sessionName = path.basename(sessionDir);
  const sourceId = makeHashId(`phuc:${sessionDir}`);
  const sourceLabel = `${sessionName} (read-only mount)`;
  const rows: BenchmarkRow[] = [];
  const layoutRefs: LayoutRef[] = [];

  const entries = await fsp.readdir(runsDir, { withFileTypes: true });
  let idx = 0;
  let latestMtime = 0;

  for (const entry of entries) {
    if (!entry.isDirectory()) continue;
    const metaPath = path.join(runsDir, entry.name, "run_meta.json");
    if (!fs.existsSync(metaPath)) continue;
    idx++;
    try {
      const stat = await fsp.stat(metaPath);
      latestMtime = Math.max(latestMtime, stat.mtimeMs);
      const raw = JSON.parse(await fsp.readFile(metaPath, "utf8")) as Record<string, unknown>;
      const rec = (raw.record ?? {}) as Record<string, unknown>;
      const rawStatus = String(rec.run_status ?? "IN_PROGRESS").toLowerCase();
      const baseStatus =
        rawStatus === "ok"
          ? "ok"
          : rawStatus === "timeout"
            ? "timeout"
            : rawStatus === "in_progress"
              ? "in_progress"
              : rawStatus;

      const outputPath = typeof rec.output_path === "string" ? rec.output_path : null;
      const checkpointPath = typeof rec.checkpoint_path === "string" ? rec.checkpoint_path : null;
      const chosenLayout =
        outputPath && fs.existsSync(outputPath)
          ? outputPath
          : checkpointPath && fs.existsSync(checkpointPath)
            ? checkpointPath
            : null;
      const layoutId = chosenLayout ? makeHashId(`phuc-layout:${chosenLayout}`) : null;
      const inputPath =
        typeof raw.input_path === "string"
          ? raw.input_path
          : resolveInputFullPath(String(raw.file ?? ""), repoRoot);
      const util = typeof rec.utilization === "number" ? rec.utilization : null;
      const elapsedMs = typeof rec.elapsed_s === "number" ? rec.elapsed_s * 1000 : null;
      const exceeded120s = elapsedMs !== null && elapsedMs > CONTEST_MAX_WALL_TIME_MS;
      const status = exceeded120s ? "timeout" : baseStatus;
      const forcedTimeoutFromOk = exceeded120s && baseStatus === "ok";
      const sheetL = typeof raw.sheet_l === "number" ? raw.sheet_l : 6000;
      const sheetW = typeof raw.sheet_w === "number" ? raw.sheet_w : 1500;
      const scoredWa = typeof rec.scored_wa_mm2 === "number" ? rec.scored_wa_mm2 : null;

      const row: BenchmarkRow = {
        rowIndex: idx,
        sourceId,
        sourceLabel,
        input: String(raw.file ?? ""),
        inputName: path.basename(String(raw.file ?? "")),
        solver: `${String(raw.solver ?? "unknown")} (${String(raw.config_id ?? "")})`.trim(),
        seed: typeof raw.seed === "number" ? raw.seed : null,
        budgetMs: raw.key && (raw.key as Record<string, unknown>).phase === "calibrate" ? 30_000 : 120_000,
        safetyOverheadMs: 0,
        solverBudgetMs: null,
        profile: "contest",
        timingMode: String(raw.cpu_policy ?? "CPU"),
        packageVersion: String(raw.solver_version ?? ""),
        buildMode: String(raw.rotation_mode ?? ""),
        commit: null,
        runLabel: `${String(raw.group ?? "")}/${String(raw.config_id ?? "")}`,
        parseMs: 0,
        solveMs: elapsedMs,
        solverElapsedMs: elapsedMs,
        validateMs: null,
        serializeMs: null,
        evaluateMs: null,
        wallTimeMs: elapsedMs ?? 0,
        attributedLocalMs: elapsedMs ?? 0,
        completeSets: forcedTimeoutFromOk ? null : typeof rec.sets === "number" ? rec.sets : null,
        setAreaMm2: null,
        wasteAreaMm2: forcedTimeoutFromOk ? null : typeof rec.wa_mm2 === "number" ? rec.wa_mm2 : null,
        utilizationRatio: forcedTimeoutFromOk ? null : util,
        utilizationPct: forcedTimeoutFromOk ? null : util !== null ? util * 100 : null,
        usedLengthMm: null,
        endRemnantAreaMm2: null,
        scorePolicy: "conservative_whole_test",
        scoreWasteAreaMm2:
          status === "in_progress"
            ? null
            : forcedTimeoutFromOk
              ? sheetL * sheetW
              : (scoredWa ?? sheetL * sheetW),
        submittedSets: typeof rec.sets === "number" ? rec.sets : null,
        setsWithoutDetectedViolations: typeof rec.scored_sets === "number" ? rec.scored_sets : null,
        incumbentCompleteSets: null,
        incumbentPath: null,
        incumbentSaveError: null,
        firstValidMs:
          typeof rec.first_improvement_s === "number" ? rec.first_improvement_s * 1000 : null,
        incumbentFoundMs:
          typeof rec.last_improvement_s === "number" ? rec.last_improvement_s * 1000 : null,
        overrunMs: exceeded120s && elapsedMs !== null ? elapsedMs - CONTEST_MAX_WALL_TIME_MS : null,
        lateValid: null,
        lateCompleteSets: null,
        lateWasteAreaMm2: null,
        status,
        validationStatus: rec.final_valid === true ? "valid" : "invalid",
        errorCode: rawStatus === "fallback" ? "fallback" : exceeded120s ? "deadline_exceeded" : null,
        errorMessage: exceeded120s && elapsedMs !== null
          ? `Exceeded 120s limit (${(elapsedMs / 1000).toFixed(2)}s)`
          : null,
        layoutId,
        incumbentLayoutId: null,
      };
      rows.push(row);

      if (layoutId && chosenLayout) {
        layoutRefs.push({
          layoutId,
          layoutPath: chosenLayout,
          inputPath,
          sourceId,
          sourceLabel,
          row,
        });
      }
    } catch {
      // Resilient to half-written JSON from an active external run.
      rows.push({
        rowIndex: idx,
        sourceId,
        sourceLabel,
        input: entry.name,
        inputName: entry.name,
        solver: "unknown",
        seed: null,
        budgetMs: 0,
        safetyOverheadMs: 0,
        solverBudgetMs: null,
        profile: "contest",
        timingMode: "external",
        packageVersion: "",
        buildMode: "",
        commit: null,
        runLabel: null,
        parseMs: 0,
        solveMs: null,
        solverElapsedMs: null,
        validateMs: null,
        serializeMs: null,
        evaluateMs: null,
        wallTimeMs: 0,
        attributedLocalMs: 0,
        completeSets: null,
        setAreaMm2: null,
        wasteAreaMm2: null,
        utilizationRatio: null,
        utilizationPct: null,
        usedLengthMm: null,
        endRemnantAreaMm2: null,
        scorePolicy: "conservative_whole_test",
        scoreWasteAreaMm2: null,
        submittedSets: null,
        setsWithoutDetectedViolations: null,
        incumbentCompleteSets: null,
        incumbentPath: null,
        incumbentSaveError: null,
        firstValidMs: null,
        incumbentFoundMs: null,
        overrunMs: null,
        lateValid: null,
        lateCompleteSets: null,
        lateWasteAreaMm2: null,
        status: "in_progress",
        validationStatus: "skipped",
        errorCode: null,
        errorMessage: "Run metadata unreadable or still writing",
        layoutId: null,
        incumbentLayoutId: null,
      });
    }
  }

  return {
    source: {
      id: sourceId,
      label: sourceLabel,
      kind: "phuc_session",
      path: sessionDir,
      runCount: rows.length,
      updatedAt: new Date(latestMtime || Date.now()).toISOString(),
      readOnly: true,
    },
    rows,
    layoutRefs,
  };
}

export class CsvStore {
  private cache: CsvStoreSnapshot | null = null;
  private lastFingerprint: string | null = null;
  private mountedDirs = new Set<string>();

  constructor(private readonly paths: AppPaths) {
    for (const dir of paths.extraResultsDirs) {
      this.mountedDirs.add(path.resolve(dir));
    }
  }

  mountReadOnlyDir(dirPath: string): void {
    const resolved = path.resolve(dirPath);
    if (!fs.existsSync(resolved)) {
      throw new Error(`Directory not found: ${resolved}`);
    }
    this.mountedDirs.add(resolved);
    this.invalidate();
  }

  invalidate(): void {
    this.cache = null;
    this.lastFingerprint = null;
  }

  private async computeFingerprint(
    scanTargets: Array<{ dir: string; readOnly: boolean }>,
  ): Promise<string> {
    const parts: string[] = [];
    for (const target of scanTargets) {
      if (!fs.existsSync(target.dir)) {
        parts.push(`missing:${target.dir}`);
        continue;
      }
      const csvs = await scanCsvFiles(target.dir);
      csvs.sort();
      for (const file of csvs) {
        try {
          const st = await fsp.stat(file);
          parts.push(`${file}:${st.size}:${Math.trunc(st.mtimeMs)}`);
        } catch {
          parts.push(`${file}:gone`);
        }
      }
      if (target.readOnly) {
        try {
          const st = await fsp.stat(target.dir);
          parts.push(`ro:${target.dir}:${Math.trunc(st.mtimeMs)}`);
          const runsDir = path.join(target.dir, "runs");
          if (fs.existsSync(runsDir)) {
            const runsStat = await fsp.stat(runsDir);
            parts.push(`ro-runs:${Math.trunc(runsStat.mtimeMs)}`);
            const entries = await fsp.readdir(runsDir, { withFileTypes: true });
            entries.sort((a, b) => a.name.localeCompare(b.name));
            for (const entry of entries) {
              if (!entry.isDirectory()) continue;
              const metaPath = path.join(runsDir, entry.name, "run_meta.json");
              try {
                const metaStat = await fsp.stat(metaPath);
                parts.push(`meta:${entry.name}:${metaStat.size}:${Math.trunc(metaStat.mtimeMs)}`);
              } catch {
                // Ignore transient missing run_meta.json
              }
            }
          }
        } catch {
          // Ignore unreadable external stat.
        }
      }
    }
    return parts.join("|");
  }

  async getSnapshot(forceRefresh = false): Promise<CsvStoreSnapshot> {
    const scanTargets: Array<{ dir: string; readOnly: boolean }> = [
      { dir: this.paths.resultsDir, readOnly: false },
      ...Array.from(this.mountedDirs).map((dir) => ({ dir, readOnly: true })),
    ];
    const fingerprint = await this.computeFingerprint(scanTargets);
    if (this.cache && !forceRefresh && fingerprint === this.lastFingerprint) {
      return this.cache;
    }

    const sources: SourceDescriptor[] = [];
    const rows: BenchmarkRow[] = [];
    const layoutsById = new Map<string, LayoutRef>();

    for (const target of scanTargets) {
      if (!fs.existsSync(target.dir)) continue;

      if (target.readOnly) {
        const phucSession = await loadPhucSessionReadOnly(target.dir, this.paths.repoRoot);
        if (phucSession) {
          sources.push(phucSession.source);
          rows.push(...phucSession.rows);
          for (const ref of phucSession.layoutRefs) {
            layoutsById.set(ref.layoutId, ref);
          }
          continue;
        }
      }

      const csvFiles = await scanCsvFiles(target.dir);
      const sparrowBatches = new Map<string, string[]>();
      const standaloneCsvs: string[] = [];

      for (const file of csvFiles) {
        const parentName = path.basename(path.dirname(file));
        if (parentName.startsWith("sparrow-")) {
          const list = sparrowBatches.get(path.dirname(file)) ?? [];
          list.push(file);
          sparrowBatches.set(path.dirname(file), list);
        } else {
          standaloneCsvs.push(file);
        }
      }

      for (const file of standaloneCsvs) {
        const stat = await fsp.stat(file);
        const isUploaded = file
          .toLowerCase()
          .startsWith(this.paths.uploadsDir.toLowerCase() + path.sep);
        const kind: SourceKind = isUploaded ? "uploaded" : "csv";
        const rel = path.relative(this.paths.repoRoot, file);
        const label = rel.startsWith("..") ? path.basename(file) : rel.replace(/\\/g, "/");
        const sourceId = makeHashId(`csv:${file}`);
        const content = await fsp.readFile(file, "utf8");
        const parsed = parseBenchmarkCsvContent(content, {
          sourceId,
          sourceLabel: label,
          csvPath: file,
          repoRoot: this.paths.repoRoot,
        });

        sources.push({
          id: sourceId,
          label,
          kind,
          path: file,
          runCount: parsed.rows.length,
          updatedAt: stat.mtime.toISOString(),
          readOnly: target.readOnly,
        });
        rows.push(...parsed.rows);
        for (const ref of parsed.layoutRefs) {
          layoutsById.set(ref.layoutId, ref);
        }
      }

      for (const [batchDir, files] of sparrowBatches.entries()) {
        files.sort();
        const sourceId = makeHashId(`batch:${batchDir}`);
        const label = path.relative(this.paths.repoRoot, batchDir).replace(/\\/g, "/");
        let latestMtime = 0;
        let count = 0;
        for (const file of files) {
          const stat = await fsp.stat(file);
          latestMtime = Math.max(latestMtime, stat.mtimeMs);
          const content = await fsp.readFile(file, "utf8");
          const parsed = parseBenchmarkCsvContent(content, {
            sourceId,
            sourceLabel: label,
            csvPath: file,
            repoRoot: this.paths.repoRoot,
          });
          count += parsed.rows.length;
          rows.push(...parsed.rows);
          for (const ref of parsed.layoutRefs) {
            layoutsById.set(ref.layoutId, ref);
          }
        }
        sources.push({
          id: sourceId,
          label,
          kind: "batch_dir",
          path: batchDir,
          runCount: count,
          updatedAt: new Date(latestMtime || Date.now()).toISOString(),
          readOnly: target.readOnly,
        });
      }
    }

    sources.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
    const ranking = computeRanking(rows);

    this.lastFingerprint = fingerprint;
    this.cache = { sources, rows, ranking, layoutsById };
    return this.cache;
  }
}
