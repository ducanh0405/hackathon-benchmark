import { ArrowDown, ArrowUp, Columns2, Eye, Play, RefreshCw, Table2 } from "lucide-react";
import { useMemo, useState } from "react";
import {
  CONTEST_MAX_WALL_TIME_MS,
  type BenchmarkRow,
  type SolverRankingEntry,
  type SourceDescriptor,
} from "@gltech/shared";
import { formatInt, formatNumber, Panel, StatusPill } from "../../components/ui/Primitives.js";
import { fmt, type Dictionary } from "../../i18n/index.js";

function isTimeoutRow(row: BenchmarkRow): boolean {
  if (row.status === "timeout") return true;
  if (row.profile !== "contest") return false;
  const maxMs = Math.max(
    row.attributedLocalMs,
    row.wallTimeMs,
    row.solverElapsedMs ?? 0,
    row.solveMs ?? 0,
  );
  return maxMs > CONTEST_MAX_WALL_TIME_MS;
}

function isBetterRowForDisplay(candidate: BenchmarkRow, existing: BenchmarkRow): boolean {
  const cOk = !isTimeoutRow(candidate) && candidate.status === "ok" ? 1 : 0;
  const eOk = !isTimeoutRow(existing) && existing.status === "ok" ? 1 : 0;
  if (cOk !== eOk) return cOk > eOk;

  const cSets = candidate.completeSets ?? -1;
  const eSets = existing.completeSets ?? -1;
  if (cSets !== eSets) return cSets > eSets;

  const cLayout = candidate.layoutId ? 2 : candidate.incumbentLayoutId ? 1 : 0;
  const eLayout = existing.layoutId ? 2 : existing.incumbentLayoutId ? 1 : 0;
  if (cLayout !== eLayout) return cLayout > eLayout;

  return (
    (candidate.wasteAreaMm2 ?? Number.POSITIVE_INFINITY) <
    (existing.wasteAreaMm2 ?? Number.POSITIVE_INFINITY)
  );
}

type SortKey =
  | "rank"
  | "solver"
  | "totalCompleteSets"
  | "totalWasteAreaMm2"
  | "meanUtilizationRatio"
  | "solveMsMedian"
  | "strictValidRate";

interface OverviewViewProps {
  t: Dictionary;
  rows: BenchmarkRow[];
  ranking: SolverRankingEntry[];
  sources: SourceDescriptor[];
  selectedSource: string;
  loading: boolean;
  onSelectSource: (id: string) => void;
  onRefresh: () => void;
  onGoToRunner: () => void;
  onInspectLayout: (layoutId: string) => void;
  onCompareLayouts: (layoutA: string, layoutB: string) => void;
}

export function OverviewView({
  t,
  rows,
  ranking,
  sources,
  selectedSource,
  loading,
  onSelectSource,
  onRefresh,
  onGoToRunner,
  onInspectLayout,
  onCompareLayouts,
}: OverviewViewProps) {
  const [sortKey, setSortKey] = useState<SortKey>("rank");
  const [sortAsc, setSortAsc] = useState(true);
  const [matrixMetric, setMatrixMetric] = useState<"sets" | "delta">("sets");
  const [pickTwoMode, setPickTwoMode] = useState(false);
  const [pickedIds, setPickedIds] = useState<string[]>([]);
  const [showChartTable, setShowChartTable] = useState(false);
  const [hoveredChartSolver, setHoveredChartSolver] = useState<string | null>(null);

  const kpi = useMemo(() => {
    const timeoutCount = rows.filter((r) => isTimeoutRow(r)).length;
    const okCount = rows.filter((r) => !isTimeoutRow(r) && r.status === "ok").length;
    const errCount = rows.length - okCount - timeoutCount;
    const best = ranking[0] ?? null;

    const validUtils = rows
      .filter((r) => !isTimeoutRow(r) && r.status === "ok" && r.utilizationPct !== null)
      .map((r) => r.utilizationPct as number);
    const meanUtil =
      validUtils.length > 0 ? validUtils.reduce((a, b) => a + b, 0) / validUtils.length : null;
    const totalSets = rows
      .filter((r) => !isTimeoutRow(r) && r.status === "ok")
      .reduce((acc, r) => acc + (r.completeSets ?? 0), 0);

    const solveTimes = rows
      .map((r) => r.solveMs)
      .filter((v): v is number => v !== null && Number.isFinite(v))
      .sort((a, b) => a - b);
    const medianSolve =
      solveTimes.length === 0
        ? null
        : solveTimes.length % 2 === 1
          ? solveTimes[Math.floor(solveTimes.length / 2)]
          : (solveTimes[solveTimes.length / 2 - 1] + solveTimes[solveTimes.length / 2]) / 2;
    const maxBudget = rows.reduce((m, r) => Math.max(m, r.budgetMs), 0);

    return {
      total: rows.length,
      okCount,
      timeoutCount,
      errCount,
      best,
      meanUtil,
      totalSets,
      medianSolve,
      maxBudget,
    };
  }, [rows, ranking]);

  const bestLayoutBySolver = useMemo(() => {
    const bestRowMap = new Map<string, BenchmarkRow>();
    for (const r of rows) {
      const id = r.layoutId ?? r.incumbentLayoutId;
      if (!id) continue;
      const prev = bestRowMap.get(r.solver);
      if (!prev || isBetterRowForDisplay(r, prev)) {
        bestRowMap.set(r.solver, r);
      }
    }
    const map = new Map<string, string>();
    for (const [solver, r] of bestRowMap.entries()) {
      const id = r.layoutId ?? r.incumbentLayoutId;
      if (id) map.set(solver, id);
    }
    return map;
  }, [rows]);

  const sortedRanking = useMemo(() => {
    const copy = [...ranking];
    copy.sort((a, b) => {
      const mul = sortAsc ? 1 : -1;
      if (sortKey === "solver") return a.solver.localeCompare(b.solver) * mul;
      const va = a[sortKey];
      const vb = b[sortKey];
      if (va === null && vb === null) return a.solver.localeCompare(b.solver);
      if (va === null) return 1;
      if (vb === null) return -1;
      return ((va as number) - (vb as number)) * mul || a.rank - b.rank;
    });
    return copy;
  }, [ranking, sortKey, sortAsc]);

  const barData = useMemo(
    () =>
      ranking
        .filter((r) => r.totalWasteAreaMm2 !== null)
        .map((r) => ({
          solver: r.solver,
          wasteM2: Number(((r.totalWasteAreaMm2 ?? 0) / 1_000_000).toFixed(4)),
          utilPct:
            r.meanUtilizationRatio !== null
              ? Number((r.meanUtilizationRatio * 100).toFixed(2))
              : null,
          solveMs: Number((r.solveMsMedian ?? 0).toFixed(1)),
          rank: r.rank,
        })),
    [ranking],
  );

  const maxWasteM2 = useMemo(
    () => Math.max(0.0001, ...barData.map((d) => d.wasteM2)),
    [barData],
  );
  const hoveredBar = useMemo(
    () => barData.find((d) => d.solver === hoveredChartSolver) ?? null,
    [barData, hoveredChartSolver],
  );

  const matrix = useMemo(() => {
    const inputNames = Array.from(new Set(rows.map((r) => r.inputName))).sort();
    // Same column order as the ranking table, so the leader sits in the first column.
    const rankOf = new Map(ranking.map((r) => [r.solver, r.rank]));
    const solverNames = Array.from(new Set(rows.map((r) => r.solver))).sort(
      (a, b) =>
        (rankOf.get(a) ?? Number.MAX_SAFE_INTEGER) - (rankOf.get(b) ?? Number.MAX_SAFE_INTEGER) ||
        a.localeCompare(b),
    );
    const cellMap = new Map<string, BenchmarkRow>();
    const bestSetsByInput = new Map<string, number>();

    for (const r of rows) {
      const key = `${r.inputName}::${r.solver}`;
      const existing = cellMap.get(key);
      if (!existing || isBetterRowForDisplay(r, existing)) {
        cellMap.set(key, r);
      }
      if (!isTimeoutRow(r) && r.status === "ok" && r.completeSets !== null) {
        const prev = bestSetsByInput.get(r.inputName) ?? -1;
        if (r.completeSets > prev) bestSetsByInput.set(r.inputName, r.completeSets);
      }
    }
    return { inputNames, solverNames, cellMap, bestSetsByInput };
  }, [rows, ranking]);

  const toggleSort = (key: SortKey) => {
    if (sortKey === key) {
      setSortAsc(!sortAsc);
    } else {
      setSortKey(key);
      setSortAsc(key === "rank" || key === "totalWasteAreaMm2" || key === "solveMsMedian");
    }
  };

  const handleCellClick = (layoutId: string | null) => {
    if (!layoutId) return;
    if (!pickTwoMode) {
      onInspectLayout(layoutId);
      return;
    }
    setPickedIds((prev) => {
      if (prev.includes(layoutId)) return prev.filter((id) => id !== layoutId);
      const next = [...prev, layoutId].slice(-2);
      if (next.length === 2) {
        onCompareLayouts(next[0], next[1]);
        setPickTwoMode(false);
        return [];
      }
      return next;
    });
  };

  const renderSortIcon = (key: SortKey) => {
    if (sortKey !== key) return null;
    return sortAsc ? (
      <ArrowUp className="ml-1 inline h-3.5 w-3.5" aria-hidden="true" />
    ) : (
      <ArrowDown className="ml-1 inline h-3.5 w-3.5" aria-hidden="true" />
    );
  };

  return (
    <div className="space-y-4">
      {/* Compact Results Toolbar */}
      <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
        <div className="flex w-full items-center gap-2 sm:w-auto">
          <label className="flex min-w-0 flex-1 items-center gap-2 text-xs sm:flex-initial">
            <span className="shrink-0 font-medium text-[var(--fg-muted)]">{t.overview.datasetLabel}</span>
            <select
              aria-label={t.overview.datasetLabel}
              value={selectedSource}
              onChange={(e) => onSelectSource(e.target.value)}
              className="h-10 min-w-0 flex-1 rounded border border-[var(--border-strong)] bg-[var(--surface)] px-2.5 text-xs font-medium sm:h-9 sm:w-auto sm:flex-initial"
            >
              <option value="">{t.common.allSources}</option>
              {sources.map((src) => (
                <option key={src.id} value={src.id}>
                  {src.label} ({src.runCount})
                </option>
              ))}
            </select>
          </label>
          <button
            type="button"
            onClick={onRefresh}
            className="inline-flex h-10 shrink-0 cursor-pointer items-center gap-1.5 rounded border border-[var(--border-strong)] bg-[var(--surface)] px-2.5 text-xs font-medium hover:bg-[var(--surface-muted)] sm:h-9"
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`}
              aria-hidden="true"
            />
            {t.common.refresh}
          </button>
        </div>

        {/* The nav already links to the runner; only promote it when there is nothing to show. */}
        {!loading && rows.length === 0 && (
          <button
            type="button"
            onClick={onGoToRunner}
            className="inline-flex h-10 w-full cursor-pointer items-center justify-center gap-1.5 rounded bg-[var(--primary)] px-3 text-xs font-semibold text-[var(--on-primary)] hover:bg-[var(--primary-hover)] sm:h-9 sm:w-auto"
          >
            <Play className="h-3.5 w-3.5" aria-hidden="true" />
            {t.overview.runNewCta}
          </button>
        )}
      </div>

      {/* KPI Strip */}
      <div className="grid grid-cols-2 gap-2.5 sm:gap-3 xl:grid-cols-4">
        <Panel className="p-3 sm:p-4">
          <div className="text-xs font-medium text-[var(--fg-muted)]">{t.overview.totalRuns}</div>
          <div className="mt-1 truncate text-lg font-bold font-mono-num sm:text-2xl">{formatInt(kpi.total)}</div>
          <div className="mt-1 text-xs text-[var(--fg-subtle)] font-mono-num">
            {fmt(t.overview.validTimeoutFmt, {
              ok: kpi.okCount,
              timeout: kpi.timeoutCount,
              err: kpi.errCount,
            })}
          </div>
        </Panel>

        <Panel className="p-3 sm:p-4">
          <div className="text-xs font-medium text-[var(--fg-muted)]">{t.overview.bestSolver}</div>
          <div className="mt-1 flex min-w-0 items-center gap-1.5 text-lg font-bold sm:gap-2 sm:text-2xl">
            <span className="truncate font-mono-num">{kpi.best ? kpi.best.solver : "—"}</span>
            {kpi.best && (
              <span className="shrink-0 rounded bg-[var(--accent-soft)] px-1.5 py-0.5 text-xs font-semibold text-[var(--accent)]">
                #{kpi.best.rank}
              </span>
            )}
          </div>
          <div className="mt-1 truncate text-xs text-[var(--fg-subtle)] font-mono-num">
            {kpi.best?.totalWasteAreaMm2 !== null && kpi.best?.totalWasteAreaMm2 !== undefined
              ? `${formatNumber(kpi.best.totalWasteAreaMm2 / 1_000_000, 3)} m² · ${formatNumber(kpi.best.totalWasteAreaMm2, 2)} mm²`
              : "—"}
          </div>
        </Panel>

        <Panel className="p-3 sm:p-4">
          <div className="text-xs font-medium text-[var(--fg-muted)]">{t.overview.meanUtil}</div>
          <div className="mt-1 truncate text-lg font-bold font-mono-num sm:text-2xl">
            {kpi.meanUtil !== null ? `${formatNumber(kpi.meanUtil, 2)}%` : "—"}
          </div>
          <div className="mt-1 text-xs text-[var(--fg-subtle)] font-mono-num">
            {fmt(t.overview.completeSetsSub, { sets: formatInt(kpi.totalSets) })}
          </div>
        </Panel>

        <Panel className="p-3 sm:p-4">
          <div className="text-xs font-medium text-[var(--fg-muted)]">{t.overview.medianSolve}</div>
          <div className="mt-1 truncate text-lg font-bold font-mono-num sm:text-2xl">
            {kpi.medianSolve !== null ? `${formatNumber(kpi.medianSolve, 1)} ms` : "—"}
          </div>
          <div className="mt-1 text-xs text-[var(--fg-subtle)] font-mono-num">
            {fmt(t.overview.budgetSub, { budget: formatInt(kpi.maxBudget) })}
          </div>
        </Panel>
      </div>

      {/* Ranking Table + Charts */}
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-12">
        <Panel className="overflow-hidden xl:col-span-7">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border)] px-4 py-3">
            <div>
              <h2 className="text-base font-semibold">{t.overview.rankingTitle}</h2>
              <p className="text-xs text-[var(--fg-subtle)]">{t.overview.rankingSub}</p>
            </div>
            <span className="text-xs text-[var(--fg-subtle)]">{t.common.tieNote}</span>
          </div>

          {/* Mobile Ranking Cards (< md) */}
          <div className="divide-y divide-[var(--border)] md:hidden">
            {sortedRanking.length === 0 ? (
              <div className="px-4 py-8 text-center text-xs text-[var(--fg-subtle)]">
                {t.common.noData}
              </div>
            ) : (
              sortedRanking.map((r) => {
                const layoutId = bestLayoutBySolver.get(r.solver) ?? null;
                return (
                  <div key={`mob-${r.solver}`} data-testid="mobile-ranking-card" className="space-y-2 p-3">
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex min-w-0 items-center gap-2">
                        <span className="shrink-0 font-mono-num text-sm font-bold">#{r.rank}</span>
                        <span className="truncate font-mono-num text-sm font-semibold">{r.solver}</span>
                        {r.tiedWithPrevious && (
                          <span className="shrink-0 text-xs font-semibold text-[var(--accent)]">
                            {t.overview.tie}
                          </span>
                        )}
                      </div>
                      <div className="flex shrink-0 items-center gap-1.5">
                        <StatusPill
                          status={
                            r.strictValidRate === 1
                              ? "OK"
                              : `${Math.round(r.strictValidRate * 100)}%`
                          }
                        />
                        {layoutId && (
                          <button
                            type="button"
                            onClick={() => onInspectLayout(layoutId)}
                            className="inline-flex h-8 cursor-pointer items-center gap-1 rounded border border-[var(--border-strong)] px-2 text-xs font-medium text-[var(--primary)] hover:bg-[var(--primary-soft)]"
                          >
                            <Eye className="h-3.5 w-3.5" aria-hidden="true" />
                            {t.common.openInspector}
                          </button>
                        )}
                      </div>
                    </div>
                    <div className="grid grid-cols-3 gap-2 text-xs font-mono-num">
                      <div>
                        <div className="text-[var(--fg-subtle)]">{t.overview.totalSets}</div>
                        <div className="font-semibold">{formatInt(r.totalCompleteSets)}</div>
                      </div>
                      <div>
                        <div className="text-[var(--fg-subtle)]">{t.overview.totalWaMm2}</div>
                        <div className="truncate">{formatNumber(r.totalWasteAreaMm2, 0)}</div>
                      </div>
                      <div>
                        <div className="text-[var(--fg-subtle)]">{t.overview.utilPct}</div>
                        <div>
                          {r.meanUtilizationRatio !== null
                            ? `${formatNumber(r.meanUtilizationRatio * 100, 1)}%`
                            : "—"}
                        </div>
                      </div>
                    </div>
                  </div>
                );
              })
            )}
          </div>

          <div className="hidden overflow-x-auto md:block">
            <table className="w-full border-collapse text-left text-sm">
              <thead>
                <tr className="border-b border-[var(--border)] bg-[var(--surface-muted)] text-xs font-semibold text-[var(--fg-muted)]">
                  <th className="px-3 py-2.5">
                    <button type="button" onClick={() => toggleSort("rank")} className="cursor-pointer hover:text-[var(--fg)]">
                      {t.overview.rank}
                      {renderSortIcon("rank")}
                    </button>
                  </th>
                  <th className="px-3 py-2.5">
                    <button type="button" onClick={() => toggleSort("solver")} className="cursor-pointer hover:text-[var(--fg)]">
                      {t.overview.solver}
                      {renderSortIcon("solver")}
                    </button>
                  </th>
                  <th className="px-3 py-2.5 text-right">{t.overview.runs}</th>
                  <th className="px-3 py-2.5 text-right">
                    <button type="button" onClick={() => toggleSort("totalCompleteSets")} className="cursor-pointer hover:text-[var(--fg)]">
                      {t.overview.totalSets}
                      {renderSortIcon("totalCompleteSets")}
                    </button>
                  </th>
                  <th className="px-3 py-2.5 text-right">
                    <button type="button" onClick={() => toggleSort("totalWasteAreaMm2")} className="cursor-pointer hover:text-[var(--fg)]">
                      {t.overview.totalWaMm2}
                      {renderSortIcon("totalWasteAreaMm2")}
                    </button>
                  </th>
                  <th className="px-3 py-2.5 text-right">
                    <button type="button" onClick={() => toggleSort("meanUtilizationRatio")} className="cursor-pointer hover:text-[var(--fg)]">
                      {t.overview.utilPct}
                      {renderSortIcon("meanUtilizationRatio")}
                    </button>
                  </th>
                  <th className="px-3 py-2.5 text-right">
                    <button type="button" onClick={() => toggleSort("solveMsMedian")} className="cursor-pointer hover:text-[var(--fg)]">
                      {t.overview.medianMs}
                      {renderSortIcon("solveMsMedian")}
                    </button>
                  </th>
                  <th className="px-3 py-2.5 text-right">
                    <button type="button" onClick={() => toggleSort("strictValidRate")} className="cursor-pointer hover:text-[var(--fg)]">
                      {t.overview.validRate}
                      {renderSortIcon("strictValidRate")}
                    </button>
                  </th>
                  <th className="px-3 py-2.5 text-right">{t.overview.action}</th>
                </tr>
              </thead>
              <tbody>
                {sortedRanking.length === 0 ? (
                  <tr>
                    <td colSpan={9} className="px-4 py-8 text-center text-[var(--fg-subtle)]">
                      {t.common.noData}
                    </td>
                  </tr>
                ) : (
                  sortedRanking.map((r) => {
                    const layoutId = bestLayoutBySolver.get(r.solver) ?? null;
                    return (
                      <tr
                        key={r.solver}
                        className="border-b border-[var(--border)] last:border-b-0 hover:bg-[var(--surface-muted)]/60"
                      >
                        <td className="px-3 py-2.5 font-mono-num font-semibold">
                          #{r.rank}
                          {r.tiedWithPrevious && (
                            <span className="ml-1 text-xs font-semibold text-[var(--accent)]">
                              {t.overview.tie}
                            </span>
                          )}
                        </td>
                        <td className="px-3 py-2.5 font-mono-num font-medium">{r.solver}</td>
                        <td className="px-3 py-2.5 text-right font-mono-num">{r.runsCount}</td>
                        <td className="px-3 py-2.5 text-right font-mono-num font-semibold">
                          {formatInt(r.totalCompleteSets)}
                        </td>
                        <td className="px-3 py-2.5 text-right font-mono-num">
                          {formatNumber(r.totalWasteAreaMm2, 2)}
                        </td>
                        <td className="px-3 py-2.5 text-right font-mono-num">
                          {r.meanUtilizationRatio !== null
                            ? `${formatNumber(r.meanUtilizationRatio * 100, 2)}%`
                            : "—"}
                        </td>
                        <td className="px-3 py-2.5 text-right font-mono-num">
                          {formatNumber(r.solveMsMedian, 1)}
                        </td>
                        <td className="px-3 py-2.5 text-right">
                          <StatusPill
                            status={
                              r.strictValidRate === 1
                                ? "OK"
                                : `${Math.round(r.strictValidRate * 100)}%`
                            }
                          />
                        </td>
                        <td className="px-3 py-2.5 text-right">
                          {layoutId ? (
                            <button
                              type="button"
                              onClick={() => onInspectLayout(layoutId)}
                              className="inline-flex cursor-pointer items-center gap-1 rounded border border-[var(--border-strong)] px-2 py-1 text-xs font-medium text-[var(--primary)] hover:bg-[var(--primary-soft)]"
                            >
                              <Eye className="h-3.5 w-3.5" aria-hidden="true" />
                              {t.common.openInspector}
                            </button>
                          ) : (
                            "—"
                          )}
                        </td>
                      </tr>
                    );
                  })
                )}
              </tbody>
            </table>
          </div>
        </Panel>

        <Panel className="overflow-hidden xl:col-span-5 p-4">
          <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-sm font-semibold">{t.overview.wasteChartTitle}</h2>
            <button
              type="button"
              onClick={() => setShowChartTable((v) => !v)}
              aria-expanded={showChartTable}
              className="inline-flex cursor-pointer items-center gap-1 rounded border border-[var(--border)] px-2.5 py-1 text-xs text-[var(--fg-muted)] hover:bg-[var(--surface-muted)]"
            >
              <Table2 className="h-3.5 w-3.5" aria-hidden="true" />
              {t.overview.accessibleData}
            </button>
          </div>
          {barData.length === 0 ? (
            <div className="flex h-52 items-center justify-center text-xs text-[var(--fg-subtle)]">
              {t.common.noData}
            </div>
          ) : (
            <div>
              {(() => {
                const rowH = 34;
                const padTop = 8;
                const padBottom = 26;
                const labelW = 114;
                const plotW = 264;
                const valuePad = 82;
                const svgW = labelW + plotW + valuePad;
                const svgH = padTop + barData.length * rowH + padBottom;
                const ticks = [0, 0.25, 0.5, 0.75, 1];
                return (
                  <svg
                    viewBox={`0 0 ${svgW} ${svgH}`}
                    role="img"
                    aria-label={t.overview.wasteChartTitle}
                    data-testid="waste-bar-chart"
                    className="block h-auto w-full"
                  >
                    {ticks.map((frac) => {
                      const x = labelW + frac * plotW;
                      const val = maxWasteM2 * frac;
                      return (
                        <g key={frac}>
                          <line
                            x1={x}
                            y1={padTop}
                            x2={x}
                            y2={svgH - padBottom}
                            stroke="var(--border)"
                            strokeDasharray="3 3"
                          />
                          <text
                            x={x}
                            y={svgH - 8}
                            textAnchor="middle"
                            fontSize="11"
                            fill="var(--fg-subtle)"
                            className="font-mono-num"
                          >
                            {val === 0 ? "0" : val.toFixed(1)}
                          </text>
                        </g>
                      );
                    })}
                    <text
                      x={labelW + plotW + 24}
                      y={svgH - 8}
                      fontSize="11"
                      fill="var(--fg-subtle)"
                    >
                      m²
                    </text>

                    {barData.map((entry, idx) => {
                      const y = padTop + idx * rowH;
                      const barW = Math.max(3, (entry.wasteM2 / maxWasteM2) * plotW);
                      const isFirst = entry.rank === 1;
                      const isHovered = hoveredChartSolver === entry.solver;
                      return (
                        <g
                          key={entry.solver}
                          onMouseEnter={() => setHoveredChartSolver(entry.solver)}
                          onMouseLeave={() => setHoveredChartSolver(null)}
                        >
                          <title>
                            {`${entry.solver}: ${entry.wasteM2.toFixed(4)} m²`}
                          </title>
                          <rect
                            x={0}
                            y={y}
                            width={svgW}
                            height={rowH}
                            rx="4"
                            fill={isHovered ? "var(--surface-muted)" : "transparent"}
                          />
                          <text
                            x={labelW - 8}
                            y={y + rowH / 2 + 4}
                            textAnchor="end"
                            fontSize="12"
                            fontWeight={isFirst ? "600" : "400"}
                            fill="var(--fg)"
                            className="font-mono-num"
                          >
                            <tspan>{entry.solver}</tspan>
                          </text>
                          <rect
                            x={labelW}
                            y={y + 6}
                            width={barW}
                            height={rowH - 12}
                            rx="4"
                            fill={isFirst ? "var(--primary)" : "#94A3B8"}
                            opacity={isHovered ? 0.9 : 1}
                          />
                          <text
                            x={labelW + barW + 6}
                            y={y + rowH / 2 + 4}
                            fontSize="11"
                            fill="var(--fg-muted)"
                            className="font-mono-num"
                          >
                            {formatNumber(entry.wasteM2, 2)} m²
                          </text>
                        </g>
                      );
                    })}
                  </svg>
                );
              })()}
              {hoveredBar && (
                <div className="mt-1 flex items-center justify-between rounded bg-[var(--surface-muted)] px-2.5 py-1 text-xs font-mono-num text-[var(--fg)]">
                  <span className="font-semibold">
                    #{hoveredBar.rank} {hoveredBar.solver}
                  </span>
                  <span>
                    {hoveredBar.wasteM2.toFixed(4)} m²
                    {hoveredBar.utilPct !== null ? ` · ${hoveredBar.utilPct}%` : ""}
                    {` · ${hoveredBar.solveMs} ms`}
                  </span>
                </div>
              )}
            </div>
          )}
          {showChartTable && (
            <div className="mt-3 overflow-x-auto border-t border-[var(--border)] pt-2">
              <table className="w-full text-xs font-mono-num">
                <thead>
                  <tr className="text-[var(--fg-subtle)]">
                    <th className="py-1 text-left">{t.overview.solver}</th>
                    <th className="py-1 text-right">{t.overview.chartWa}</th>
                    <th className="py-1 text-right">{t.overview.chartUtil}</th>
                    <th className="py-1 text-right">{t.overview.chartMedian}</th>
                  </tr>
                </thead>
                <tbody>
                  {barData.map((d) => (
                    <tr key={d.solver} className="border-t border-[var(--border)]">
                      <td className="py-1">{d.solver}</td>
                      <td className="py-1 text-right">{formatNumber(d.wasteM2, 3)}</td>
                      <td className="py-1 text-right">
                        {d.utilPct !== null ? `${d.utilPct}%` : "—"}
                      </td>
                      <td className="py-1 text-right">{d.solveMs}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Panel>
      </div>

      {/* Input x Solver Matrix */}
      <Panel className="overflow-hidden">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border)] px-4 py-3">
          <div>
            <h2 className="text-base font-semibold">{t.overview.matrixTitle}</h2>
            <p className="text-xs text-[var(--fg-subtle)]">{t.overview.matrixSub}</p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <div className="inline-flex rounded border border-[var(--border)] bg-[var(--surface-muted)] p-0.5 text-xs">
              <button
                type="button"
                onClick={() => setMatrixMetric("sets")}
                aria-pressed={matrixMetric === "sets"}
                className={`cursor-pointer rounded px-2.5 py-1 font-medium ${
                  matrixMetric === "sets"
                    ? "bg-[var(--surface)] text-[var(--fg)]"
                    : "text-[var(--fg-muted)]"
                }`}
              >
                {t.overview.metricSets}
              </button>
              <button
                type="button"
                onClick={() => setMatrixMetric("delta")}
                aria-pressed={matrixMetric === "delta"}
                className={`cursor-pointer rounded px-2.5 py-1 font-medium ${
                  matrixMetric === "delta"
                    ? "bg-[var(--surface)] text-[var(--fg)]"
                    : "text-[var(--fg-muted)]"
                }`}
              >
                {t.overview.metricDeltaBest}
              </button>
            </div>
            <button
              type="button"
              onClick={() => {
                setPickTwoMode((v) => !v);
                setPickedIds([]);
              }}
              aria-pressed={pickTwoMode}
              className={`inline-flex cursor-pointer items-center gap-1.5 rounded border px-2.5 py-1.5 text-xs font-medium ${
                pickTwoMode
                  ? "border-[var(--primary)] bg-[var(--primary-soft)] text-[var(--primary)]"
                  : "border-[var(--border)] bg-[var(--surface)] text-[var(--fg)] hover:bg-[var(--surface-muted)]"
              }`}
            >
              <Columns2 className="h-3.5 w-3.5" aria-hidden="true" />
              {t.overview.pickTwoMode}
              {pickedIds.length > 0 && ` (${pickedIds.length}/2)`}
            </button>
          </div>
        </div>

        <div className="overflow-x-auto">
          <table className="w-full min-w-[640px] table-fixed border-collapse text-sm">
            <thead>
              <tr className="border-b border-[var(--border)] bg-[var(--surface-muted)] text-xs font-semibold text-[var(--fg-muted)]">
                <th className="sticky left-0 z-10 w-32 bg-[var(--surface-muted)] px-3 py-2 text-left sm:w-40">
                  {t.overview.inputCol}
                </th>
                {matrix.solverNames.map((s) => (
                  <th key={s} className="truncate px-1 py-2 text-center font-mono-num" title={s}>
                    {s}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {matrix.inputNames.map((inp) => {
                const best = matrix.bestSetsByInput.get(inp) ?? 0;
                return (
                  <tr key={inp} className="border-b border-[var(--border)] last:border-b-0">
                    <td className="sticky left-0 z-10 bg-[var(--surface)] px-3 py-2 font-mono-num text-xs font-medium">
                      {inp}
                    </td>
                    {matrix.solverNames.map((solver) => {
                      const cell = matrix.cellMap.get(`${inp}::${solver}`);
                      if (!cell) {
                        return (
                          <td
                            key={solver}
                            className="px-3 py-2 text-center font-mono-num text-xs text-[var(--fg-subtle)]"
                          >
                            —
                          </td>
                        );
                      }
                      const timedOut = isTimeoutRow(cell);
                      const isOk = !timedOut && cell.status === "ok";
                      const util = cell.utilizationRatio ?? 0;
                      const isBest = isOk && cell.completeSets === best;
                      const cellId = cell.layoutId ?? cell.incumbentLayoutId;
                      const isPicked = cellId !== null && pickedIds.includes(cellId);
                      const delta =
                        isOk && cell.completeSets !== null
                          ? cell.completeSets - best
                          : null;
                      const displayLabel = timedOut
                        ? "timeout"
                        : matrixMetric === "sets"
                          ? isOk
                            ? cell.completeSets
                            : cell.status
                          : delta !== null
                            ? delta === 0
                              ? "0"
                              : String(delta)
                            : cell.status;
                      const elapsedSec =
                        Math.max(
                          cell.attributedLocalMs,
                          cell.wallTimeMs,
                          cell.solverElapsedMs ?? 0,
                          cell.solveMs ?? 0,
                        ) / 1000;

                      return (
                        <td key={solver} className="p-1 text-center">
                          <button
                            type="button"
                            disabled={!cellId}
                            onClick={() => handleCellClick(cellId)}
                            title={
                              timedOut
                                ? `${cell.inputName} · ${cell.solver} · timeout (${elapsedSec.toFixed(1)}s)`
                                : cellId
                                  ? `${cell.inputName} · ${cell.solver} · ${cell.status}`
                                  : `${cell.status} (${t.overview.noLayout})`
                            }
                            style={{
                              backgroundColor: isOk
                                ? `rgba(30, 64, 175, ${0.06 + util * 0.22})`
                                : "var(--danger-soft)",
                            }}
                            className={`w-full rounded px-2 py-2 font-mono-num text-xs transition-colors ${
                              cellId
                                ? "cursor-pointer hover:ring-1 hover:ring-[var(--primary)]"
                                : timedOut
                                  ? "opacity-90"
                                  : "opacity-60"
                            } ${isPicked ? "ring-2 ring-[var(--accent)]" : ""} ${
                              timedOut
                                ? "font-semibold text-[var(--danger)]"
                                : isBest
                                  ? "font-bold text-[var(--primary)]"
                                  : "text-[var(--fg)]"
                            }`}
                          >
                            <span className="inline-flex items-center gap-1">
                              {displayLabel}
                              {cellId && <Eye className="h-3 w-3 opacity-45" aria-hidden="true" />}
                            </span>
                          </button>
                        </td>
                      );
                    })}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </Panel>
    </div>
  );
}
