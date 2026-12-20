import {
  Columns2,
  Download,
  Eye,
  EyeOff,
  Maximize2,
  Play,
  Upload,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type {
  BenchmarkRow,
  DefectRect,
  InspectedLayout,
  NormalizedPiece,
  ToolpathResult,
} from "@gltech/shared";
import { api } from "../../api/client.js";
import { formatInt, formatNumber, Panel, StatusPill } from "../../components/ui/Primitives.js";
import { fmt, type Dictionary } from "../../i18n/index.js";
import { NestingCanvas, SET_PALETTE } from "./NestingCanvas.js";
import { PieceCatalogGrid } from "./PieceCatalogGrid.js";
import { fitViewportToSheet, type SheetViewport, zoomViewportAroundPoint } from "./viewport.js";

interface InspectorViewProps {
  t: Dictionary;
  rows: BenchmarkRow[];
  activeLayoutId: string | null;
  compareLayoutId: string | null;
  onSelectLayoutId: (id: string | null) => void;
  onSelectCompareLayoutId: (id: string | null) => void;
  onClearCompare: () => void;
  onGoToRunner: () => void;
  darkMode: boolean;
  toolpathOpenRequest?: { requestId: number; outputPath: string; home: [number, number] } | null;
  onToolpathOpenHandled?: (requestId: number) => void;
}

function inputDefects(inputText: string, sheetL: number, sheetW: number): DefectRect[] {
  const parsed: unknown = JSON.parse(inputText);
  if (typeof parsed !== "object" || parsed === null || !("defects" in parsed)) return [];
  const source = (parsed as { defects?: unknown }).defects;
  if (!Array.isArray(source)) return [];

  return source.flatMap((item): DefectRect[] => {
    if (typeof item !== "object" || item === null) return [];
    const { x, y, w, h } = item as Record<string, unknown>;
    if (![x, y, w, h].every((value) => typeof value === "number" && Number.isFinite(value))) return [];
    if ((w as number) <= 0 || (h as number) <= 0) return [];
    const left = Math.max(0, Math.min(sheetL, x as number));
    const bottom = Math.max(0, Math.min(sheetW, y as number));
    const right = Math.max(0, Math.min(sheetL, (x as number) + (w as number)));
    const top = Math.max(0, Math.min(sheetW, (y as number) + (h as number)));
    return right > left && top > bottom
      ? [{ x: left, y: bottom, w: right - left, h: top - bottom }]
      : [];
  });
}

export function InspectorView({
  t,
  rows,
  activeLayoutId,
  compareLayoutId,
  onSelectLayoutId,
  onSelectCompareLayoutId,
  onClearCompare,
  onGoToRunner,
  darkMode,
  toolpathOpenRequest = null,
  onToolpathOpenHandled,
}: InspectorViewProps) {
  const [layoutA, setLayoutA] = useState<InspectedLayout | null>(null);
  const [layoutB, setLayoutB] = useState<InspectedLayout | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [colorMode, setColorMode] = useState<"set" | "piece">("set");
  const [showGrid, setShowGrid] = useState(true);
  const [showGapOverlay, setShowGapOverlay] = useState(false);
  const [diffMode, setDiffMode] = useState(Boolean(compareLayoutId));
  const [hiddenSets, setHiddenSets] = useState<Set<number>>(new Set());
  const [selectedPiece, setSelectedPiece] = useState<NormalizedPiece | null>(null);
  const [viewport, setViewport] = useState<SheetViewport | null>(null);
  const [compareViewport, setCompareViewport] = useState<SheetViewport | null>(null);
  const [adHocMode, setAdHocMode] = useState(false);
  const [defects, setDefects] = useState<DefectRect[]>([]);
  const [drawDefects, setDrawDefects] = useState(false);
  const [toolpathResult, setToolpathResult] = useState<ToolpathResult | null>(null);
  const [toolpathMode, setToolpathMode] = useState<"off" | "original" | "nearestNeighbor" | "twoOpt">("off");
  const [toolpathLoading, setToolpathLoading] = useState(false);
  const toolpathRequestRef = useRef(0);
  const inspectRequestRef = useRef(0);
  const handledToolpathOpenRequestRef = useRef(0);

  const [uploadOpen, setUploadOpen] = useState(false);
  const [inputText, setInputText] = useState("");
  const [solutionText, setSolutionText] = useState("");

  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  const availableLayoutRows = useMemo(
    () => rows.filter((r) => r.layoutId !== null || r.incumbentLayoutId !== null),
    [rows],
  );

  // Group available layouts by inputName so switching solvers on the same sheet is 1 click.
  const groupedByInput = useMemo(() => {
    const map = new Map<string, BenchmarkRow[]>();
    for (const r of availableLayoutRows) {
      const list = map.get(r.inputName) ?? [];
      list.push(r);
      map.set(r.inputName, list);
    }
    for (const list of map.values()) {
      list.sort((a, b) => (b.completeSets ?? 0) - (a.completeSets ?? 0));
    }
    return map;
  }, [availableLayoutRows]);

  const inputNames = useMemo(
    () => Array.from(groupedByInput.keys()).sort(),
    [groupedByInput],
  );

  const activeRow = useMemo(
    () =>
      availableLayoutRows.find(
        (r) => (r.layoutId ?? r.incumbentLayoutId) === activeLayoutId,
      ) ?? null,
    [availableLayoutRows, activeLayoutId],
  );

  const selectedInputName = activeRow?.inputName ?? inputNames[0] ?? "";
  const solversForInput = useMemo(
    () => groupedByInput.get(selectedInputName) ?? [],
    [groupedByInput, selectedInputName],
  );

  // Default to the highest-scoring solver layout for the first available sheet.
  useEffect(() => {
    if (!adHocMode && !activeLayoutId && availableLayoutRows.length > 0) {
      const preferredInput = inputNames[0];
      const candidates = groupedByInput.get(preferredInput) ?? availableLayoutRows;
      const preferred = candidates[0];
      onSelectLayoutId(preferred.layoutId ?? preferred.incumbentLayoutId);
    }
  }, [adHocMode, activeLayoutId, availableLayoutRows, groupedByInput, inputNames, onSelectLayoutId]);

  useEffect(() => {
    if (!adHocMode) inspectRequestRef.current += 1;
    if (adHocMode) return;
    toolpathRequestRef.current += 1;
    setToolpathLoading(false);
    if (!activeLayoutId) {
      setLoading(false);
      setLayoutA(null);
      setToolpathResult(null);
      setToolpathMode("off");
      setDefects([]);
      setDrawDefects(false);
      return;
    }
    let cancelled = false;
    setLoading(true);
    setError(null);
    setToolpathResult(null);
    setToolpathMode("off");
    setDefects([]);
    setDrawDefects(false);
    api
      .getLayout(activeLayoutId)
      .then((res) => {
        if (!cancelled) {
          toolpathRequestRef.current += 1;
          setToolpathLoading(false);
          setToolpathResult(null);
          setToolpathMode("off");
          setLayoutA(res);
          setSelectedPiece(null);
          setHiddenSets(new Set());
          setViewport(null);
          setShowGapOverlay(res.violationCount > 0);
        }
      })
      .catch((err) => {
        if (!cancelled) setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [activeLayoutId, adHocMode]);

  useEffect(() => {
    if (
      !toolpathOpenRequest ||
      toolpathOpenRequest.requestId === handledToolpathOpenRequestRef.current ||
      loading ||
      !layoutA ||
      layoutA.id !== activeLayoutId
    ) return;
    handledToolpathOpenRequestRef.current = toolpathOpenRequest.requestId;
    onToolpathOpenHandled?.(toolpathOpenRequest.requestId);
    const filename = toolpathOpenRequest.outputPath.split(/[\\/]/).pop();
    if (!filename) {
      setError("Saved toolpath filename is invalid.");
      return;
    }
    const requestId = ++toolpathRequestRef.current;
    setToolpathLoading(true);
    setError(null);
    api.getSavedToolpath(filename)
      .then((result) => {
        if (toolpathRequestRef.current !== requestId) return;
        setToolpathResult({ ...result, home: toolpathOpenRequest.home });
        setToolpathMode("twoOpt");
      })
      .catch((err) => {
        if (toolpathRequestRef.current === requestId) setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (toolpathRequestRef.current === requestId) setToolpathLoading(false);
      });
  }, [toolpathOpenRequest, loading, layoutA, activeLayoutId, onToolpathOpenHandled]);

  useEffect(() => {
    if (!compareLayoutId) {
      setLayoutB(null);
      setCompareViewport(null);
      return;
    }
    setDiffMode(true);
    let cancelled = false;
    api
      .getLayout(compareLayoutId)
      .then((res) => {
        if (!cancelled) setLayoutB(res);
      })
      .catch(() => {
        if (!cancelled) setLayoutB(null);
      });
    return () => {
      cancelled = true;
    };
  }, [compareLayoutId]);

  const distinctSetIds = useMemo(() => {
    if (!layoutA) return [];
    return Array.from(new Set(layoutA.pieces.map((p) => p.setId))).sort((a, b) => a - b);
  }, [layoutA]);

  const handleFit = () => {
    if (!layoutA || !viewport) return;
    setViewport(
      fitViewportToSheet(
        layoutA.sheetL,
        layoutA.sheetW,
        viewport.canvasWidth,
        viewport.canvasHeight,
      ),
    );
  };

  const handleZoom = (factor: number) => {
    if (!viewport) return;
    setViewport(
      zoomViewportAroundPoint(
        viewport,
        [viewport.canvasWidth * 0.5, viewport.canvasHeight * 0.5],
        factor,
      ),
    );
  };

  const handleExportPng = () => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const link = document.createElement("a");
    link.download = `nesting-${layoutA?.label?.replace(/[^a-zA-Z0-9_-]+/g, "_") || "sheet"}.png`;
    link.href = canvas.toDataURL("image/png");
    link.click();
  };

  const selectToolpath = async (mode: "off" | "original" | "nearestNeighbor" | "twoOpt") => {
    if (mode === "off") {
      toolpathRequestRef.current += 1;
      setToolpathLoading(false);
      setToolpathMode("off");
      return;
    }
    if (toolpathResult) {
      setToolpathMode(mode);
      return;
    }
    const layout = layoutA;
    const source = layout?.toolpathSource;
    if (!layout || !source) {
      setError("CNC toolpath source is unavailable for this layout.");
      return;
    }
    const requestId = ++toolpathRequestRef.current;
    setToolpathLoading(true);
    setError(null);
    try {
      const result = await api.optimizeToolpath({
        inputJson: source.inputJson,
        solutionJson: source.solutionJson,
        format: layout.format,
        home: [0, 0],
      });
      if (toolpathRequestRef.current === requestId) {
        setToolpathResult(result);
        setToolpathMode(mode);
      }
    } catch (err) {
      if (toolpathRequestRef.current === requestId) {
        setError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      if (toolpathRequestRef.current === requestId) setToolpathLoading(false);
    }
  };

  const handleInspectUpload = async () => {
    const requestId = ++inspectRequestRef.current;
    toolpathRequestRef.current += 1;
    setToolpathLoading(false);
    try {
      setLoading(true);
      setError(null);
      const inspected = await api.inspectLayout({
        inputJson: inputText,
        solutionJson: solutionText,
        label: "Uploaded JSON",
      });
      if (inspectRequestRef.current === requestId) {
        setDefects(inputDefects(inputText, inspected.sheetL, inspected.sheetW));
        setLayoutA(inspected);
        setToolpathResult(null);
        setToolpathMode("off");
        setAdHocMode(true);
        onSelectCompareLayoutId(null);
        setSelectedPiece(null);
        setHiddenSets(new Set());
        setViewport(null);
        setCompareViewport(null);
        setShowGapOverlay(inspected.violationCount > 0);
        setUploadOpen(false);
      }
    } catch (err) {
      if (inspectRequestRef.current === requestId) {
        setError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      if (inspectRequestRef.current === requestId) setLoading(false);
    }
  };

  const readFileInto = (file: File | undefined, setter: (v: string) => void) => {
    if (!file) return;
    file.text().then(setter);
  };

  // Canvas box follows the sheet's aspect ratio (fit padding is 44px per side) so a 4:1 sheet fills it.
  const canvasBoxStyle = {
    height: `clamp(150px, calc((100cqw - 88px) * ${layoutA ? layoutA.sheetW / Math.max(1, layoutA.sheetL) : 0.25} + 88px), 560px)`,
  };
  const compareSameSheet =
    !layoutA || !layoutB || (layoutA.sheetL === layoutB.sheetL && layoutA.sheetW === layoutB.sheetW);
  const compareBoxStyle = compareSameSheet
    ? canvasBoxStyle
    : {
        height: `clamp(150px, calc((100cqw - 88px) * ${layoutB.sheetW / Math.max(1, layoutB.sheetL)} + 88px), 560px)`,
      };

  const zoomPct =
    viewport && layoutA
      ? Math.round(
          (viewport.scale /
            fitViewportToSheet(
              layoutA.sheetL,
              layoutA.sheetW,
              viewport.canvasWidth,
              viewport.canvasHeight,
            ).scale) *
            100,
        )
      : 100;

  return (
    <div className="space-y-3">
      {/* Input + 1-Click Solver Selector Bar */}
      <Panel className="space-y-2.5 px-3 py-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex w-full flex-wrap items-center gap-2 sm:w-auto">
            <label className="flex w-full items-center gap-2 text-xs sm:inline-flex sm:w-auto">
              <span className="shrink-0 font-medium text-[var(--fg-muted)]">{t.inspector.selectInput}:</span>
              <select
                aria-label={t.inspector.selectInput}
                value={selectedInputName}
                onChange={(e) => {
                  const list = groupedByInput.get(e.target.value) ?? [];
                  const pick = list[0];
                  if (pick) {
                    setAdHocMode(false);
                    onSelectLayoutId(pick.layoutId ?? pick.incumbentLayoutId);
                  }
                }}
                className="h-9 min-w-0 flex-1 rounded border border-[var(--border-strong)] bg-[var(--surface)] px-2.5 font-mono-num text-xs font-medium sm:flex-initial"
              >
                {inputNames.length === 0 && <option value="">{t.common.noData}</option>}
                {inputNames.map((name) => (
                  <option key={name} value={name}>
                    {name}
                  </option>
                ))}
              </select>
            </label>

            <div className="inline-flex rounded border border-[var(--border)] bg-[var(--surface-muted)] p-0.5 text-xs">
              <button
                type="button"
                onClick={() => setColorMode("set")}
                aria-pressed={colorMode === "set"}
                className={`cursor-pointer rounded px-2.5 py-1.5 ${
                  colorMode === "set" ? "bg-[var(--surface)] font-semibold" : "text-[var(--fg-muted)]"
                }`}
              >
                {t.inspector.colorBySet}
              </button>
              <button
                type="button"
                onClick={() => setColorMode("piece")}
                aria-pressed={colorMode === "piece"}
                className={`cursor-pointer rounded px-2.5 py-1.5 ${
                  colorMode === "piece" ? "bg-[var(--surface)] font-semibold" : "text-[var(--fg-muted)]"
                }`}
              >
                {t.inspector.colorByPiece}
              </button>
            </div>

            <label className="inline-flex h-9 cursor-pointer items-center gap-1.5 rounded border border-[var(--border)] px-2.5 text-xs">
              <input
                type="checkbox"
                checked={showGrid}
                onChange={(e) => setShowGrid(e.target.checked)}
              />
              {t.inspector.grid100}
            </label>

            <label className="inline-flex h-9 cursor-pointer items-center gap-1.5 rounded border border-[var(--border)] px-2.5 text-xs">
              <input
                type="checkbox"
                checked={showGapOverlay}
                onChange={(e) => setShowGapOverlay(e.target.checked)}
              />
              {t.inspector.gapOverlay}
            </label>

            <button
              type="button"
              onClick={() => {
                if (diffMode) {
                  setDiffMode(false);
                  onClearCompare();
                } else {
                  setDiffMode(true);
                  if (!compareLayoutId && solversForInput.length > 1) {
                    const second = solversForInput.find(
                      (r) => (r.layoutId ?? r.incumbentLayoutId) !== activeLayoutId,
                    );
                    if (second) onSelectCompareLayoutId(second.layoutId ?? second.incumbentLayoutId);
                  }
                }
              }}
              aria-pressed={diffMode}
              className={`inline-flex h-9 cursor-pointer items-center gap-1.5 rounded border px-2.5 text-xs font-medium ${
                diffMode
                  ? "border-[var(--primary)] bg-[var(--primary-soft)] text-[var(--primary)]"
                  : "border-[var(--border)] hover:bg-[var(--surface-muted)]"
              }`}
            >
              <Columns2 className="h-3.5 w-3.5" aria-hidden="true" />
              {t.inspector.diffMode}
            </button>
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              onClick={() => handleZoom(1 / 1.25)}
              aria-label={t.inspector.zoomOut}
              title={t.inspector.zoomOut}
              className="inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded border border-[var(--border)] hover:bg-[var(--surface-muted)]"
            >
              <ZoomOut className="h-4 w-4" aria-hidden="true" />
            </button>
            <span className="w-12 text-center font-mono-num text-xs">{zoomPct}%</span>
            <button
              type="button"
              onClick={() => handleZoom(1.25)}
              aria-label={t.inspector.zoomIn}
              title={t.inspector.zoomIn}
              className="inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded border border-[var(--border)] hover:bg-[var(--surface-muted)]"
            >
              <ZoomIn className="h-4 w-4" aria-hidden="true" />
            </button>
            <button
              type="button"
              onClick={handleFit}
              className="inline-flex h-9 cursor-pointer items-center gap-1 rounded border border-[var(--border)] px-2.5 text-xs hover:bg-[var(--surface-muted)]"
            >
              <Maximize2 className="h-3.5 w-3.5" aria-hidden="true" />
              {t.inspector.fitSheet}
            </button>
            <button
              type="button"
              onClick={handleExportPng}
              disabled={!layoutA}
              className="inline-flex h-9 cursor-pointer items-center gap-1 rounded border border-[var(--border)] px-2.5 text-xs hover:bg-[var(--surface-muted)] disabled:opacity-50"
            >
              <Download className="h-3.5 w-3.5" aria-hidden="true" />
              {t.inspector.exportPng}
            </button>
            {activeLayoutId && !adHocMode && (
              <a
                href={api.downloadLayoutUrl(activeLayoutId)}
                download
                className="inline-flex h-9 items-center gap-1 rounded border border-[var(--border)] px-2.5 text-xs hover:bg-[var(--surface-muted)]"
              >
                <Download className="h-3.5 w-3.5" aria-hidden="true" />
                {t.inspector.downloadJson}
              </a>
            )}
            <button
              type="button"
              onClick={() => setUploadOpen((v) => !v)}
              aria-expanded={uploadOpen}
              className={`inline-flex h-9 cursor-pointer items-center gap-1 rounded border px-2.5 text-xs ${
                uploadOpen
                  ? "border-[var(--primary)] bg-[var(--primary-soft)] text-[var(--primary)]"
                  : "border-[var(--border)] hover:bg-[var(--surface-muted)]"
              }`}
            >
              <Upload className="h-3.5 w-3.5" aria-hidden="true" />
              {t.inspector.uploadJson}
            </button>
          </div>
        </div>

        {/* 1-Click Solver Pills for the selected sheet */}
        {solversForInput.length > 0 && (
          <div className="flex flex-nowrap items-center gap-1.5 overflow-x-auto border-t border-[var(--border)] pt-2 pb-1 sm:flex-wrap sm:overflow-visible sm:pb-0">
            <span className="mr-1 shrink-0 text-xs font-medium text-[var(--fg-muted)]">
              {t.inspector.selectSolver}:
            </span>
            {solversForInput.map((r) => {
              const id = (r.layoutId ?? r.incumbentLayoutId) as string;
              const active = id === activeLayoutId;
              return (
                <button
                  key={`pill-${id}`}
                  type="button"
                  onClick={() => {
                    setAdHocMode(false);
                    onSelectLayoutId(id);
                  }}
                  aria-pressed={!adHocMode && active}
                  className={`shrink-0 cursor-pointer rounded border px-2.5 py-1 font-mono-num text-xs ${
                    active
                      ? "border-[var(--primary)] bg-[var(--primary)] font-semibold text-[var(--on-primary)]"
                      : "border-[var(--border-strong)] bg-[var(--surface)] text-[var(--fg)] hover:bg-[var(--surface-muted)]"
                  }`}
                >
                  {r.solver} ({r.completeSets ?? r.incumbentCompleteSets ?? 0})
                </button>
              );
            })}
          </div>
        )}
      </Panel>

      {/* Inline Upload JSON Drawer */}
      {uploadOpen && (
        <Panel className="p-4">
          <div className="mb-3 flex items-center justify-between">
            <h2 className="text-sm font-semibold">{t.inspector.uploadModalTitle}</h2>
            <button
              type="button"
              onClick={() => setUploadOpen(false)}
              className="cursor-pointer text-xs text-[var(--fg-muted)] hover:text-[var(--fg)]"
            >
              {t.common.close}
            </button>
          </div>
          <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
            <div>
              <div className="mb-1 flex flex-wrap items-center justify-between gap-2 text-xs font-medium">
                <span>{t.inspector.inputJsonLabel}</span>
                <input
                  type="file"
                  accept=".json"
                  onChange={(e) => readFileInto(e.target.files?.[0], setInputText)}
                  className="max-w-full text-xs"
                />
              </div>
              <textarea
                rows={4}
                aria-label={t.inspector.inputJsonLabel}
                value={inputText}
                onChange={(e) => setInputText(e.target.value)}
                placeholder='{"L": 6000, "W": 1500, "pieces": [...]}'
                className="w-full rounded border border-[var(--border-strong)] bg-[var(--bg)] p-2 font-mono-num text-xs"
              />
            </div>
            <div>
              <div className="mb-1 flex flex-wrap items-center justify-between gap-2 text-xs font-medium">
                <span>{t.inspector.solutionJsonLabel}</span>
                <input
                  type="file"
                  accept=".json"
                  onChange={(e) => readFileInto(e.target.files?.[0], setSolutionText)}
                  className="max-w-full text-xs"
                />
              </div>
              <textarea
                rows={4}
                aria-label={t.inspector.solutionJsonLabel}
                value={solutionText}
                onChange={(e) => setSolutionText(e.target.value)}
                placeholder='{"placements": [...]}'
                className="w-full rounded border border-[var(--border-strong)] bg-[var(--bg)] p-2 font-mono-num text-xs"
              />
            </div>
          </div>
          <div className="mt-3 flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-3">
              <button
                type="button"
                onClick={() => setDrawDefects((enabled) => !enabled)}
                disabled={!layoutA || !adHocMode}
                aria-pressed={drawDefects}
                className={`rounded border px-2.5 py-1.5 text-xs disabled:opacity-50 ${drawDefects ? "border-[var(--primary)] bg-[var(--primary-soft)] text-[var(--primary)]" : "border-[var(--border)] hover:bg-[var(--surface-muted)]"}`}
              >
                {drawDefects ? "Stop drawing defects" : "Draw defects on canvas"}
              </button>
              <p className="text-xs text-[var(--fg-muted)]">
                Drag on the sheet to add a local defect rectangle. Defects are visual annotations only.
              </p>
            </div>
            <button
              type="button"
              onClick={handleInspectUpload}
              disabled={!inputText.trim() || !solutionText.trim()}
              className="cursor-pointer rounded bg-[var(--primary)] px-3 py-1.5 text-xs font-semibold text-[var(--on-primary)] disabled:opacity-50"
            >
              {t.inspector.inspectNow}
            </button>
          </div>
        </Panel>
      )}

      {error && (
        <div className="rounded border border-[var(--danger)] bg-[var(--danger-soft)] px-3 py-2 text-xs text-[var(--danger)]">
          {error}
        </div>
      )}

      {layoutA && (
        <Panel className="space-y-2 px-3 py-2.5">
          <div className="flex flex-wrap items-center gap-2 text-xs">
            <span className="font-semibold text-[var(--fg-muted)]">CNC rapid moves</span>
            {([
              ["off", "Off"],
              ["original", "Original"],
              ["nearestNeighbor", "NN"],
              ["twoOpt", "NN + 2-opt"],
            ] as const).map(([mode, label]) => (
              <button
                key={mode}
                type="button"
                onClick={() => void selectToolpath(mode)}
                disabled={(toolpathLoading && mode !== "off") || (mode !== "off" && !layoutA.toolpathSource)}
                aria-pressed={toolpathMode === mode}
                className={`rounded border px-2.5 py-1.5 disabled:opacity-50 ${toolpathMode === mode ? "border-[var(--primary)] bg-[var(--primary-soft)] text-[var(--primary)]" : "border-[var(--border)] hover:bg-[var(--surface-muted)]"}`}
              >
                {toolpathLoading && mode !== "off" ? "Optimizing…" : label}
              </button>
            ))}
          </div>
          {toolpathResult && (
            <div className="overflow-x-auto">
              <table className="w-full min-w-[420px] text-left text-xs font-mono-num">
                <thead className="text-[var(--fg-muted)]">
                  <tr>
                    <th className="py-1 pr-3 font-medium">Gốc (mm)</th>
                    <th className="py-1 pr-3 font-medium">NN (mm, %)</th>
                    <th className="py-1 font-medium">2-opt (mm, %)</th>
                    <th className="py-1 pr-3 font-medium">Home → Start (mm)</th>
                    <th className="py-1 font-medium">Start (x, y)</th>
                  </tr>
                </thead>
                <tbody>
                  <tr>
                    <td className="pr-3">{formatNumber(toolpathResult.original.total_rapid_mm, 2)}</td>
                    <td className="pr-3">
                      {formatNumber(toolpathResult.nearestNeighbor.total_rapid_mm, 2)} ({toolpathResult.nearestNeighbor.reduction_pct}%)
                    </td>
                    <td>
                      {formatNumber(toolpathResult.twoOpt.total_rapid_mm, 2)} ({toolpathResult.twoOpt.reduction_pct}%)
                    </td>
                    <td className="pr-3">{formatNumber(toolpathResult.twoOpt.origin_to_start_mm, 2)}</td>
                    <td>{toolpathResult.twoOpt.start_point ? `(${formatNumber(toolpathResult.twoOpt.start_point.x, 2)}, ${formatNumber(toolpathResult.twoOpt.start_point.y, 2)})` : "—"}</td>
                  </tr>
                </tbody>
              </table>
              {toolpathResult.outputPath && (
                <div className="mt-2 flex flex-wrap items-center gap-2 text-xs">
                  <span className="break-all font-mono-num text-[var(--fg-muted)]">{toolpathResult.outputPath}</span>
                  <button
                    type="button"
                    onClick={() => {
                      const blob = new Blob([JSON.stringify(toolpathResult, null, 2)], { type: "application/json" });
                      const url = URL.createObjectURL(blob);
                      const link = document.createElement("a");
                      link.href = url;
                      link.download = toolpathResult.outputPath?.split(/[\\/]/).pop() ?? "toolpath.json";
                      link.click();
                      URL.revokeObjectURL(url);
                    }}
                    className="inline-flex items-center gap-1 rounded border border-[var(--border-strong)] bg-[var(--surface)] px-2 py-1 font-medium hover:bg-[var(--surface-muted)]"
                  >
                    <Download className="h-3.5 w-3.5" aria-hidden="true" /> Download JSON
                  </button>
                </div>
              )}
            </div>
          )}
        </Panel>
      )}

      {/* Main Split: Canvas / Sidebar */}
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-12">
        <div className="space-y-3 lg:col-span-8">
          <Panel className="overflow-hidden [container-type:inline-size]">
            <div className="flex items-center justify-between border-b border-[var(--border)] px-3 py-2 text-xs">
              <span className="font-mono-num font-semibold">
                {layoutA ? `${layoutA.label ?? "Sheet"} (${layoutA.sheetL} × ${layoutA.sheetW} mm)` : "—"}
              </span>
              {layoutA && (
                <StatusPill status={layoutA.validationStatus === "valid" ? "STRICT VALID" : "INVALID"} />
              )}
            </div>
            <div style={canvasBoxStyle}>
              {loading && !layoutA ? (
                <div className="flex h-full items-center justify-center text-xs text-[var(--fg-subtle)]">
                  {t.common.loading}
                </div>
              ) : layoutA ? (
                <NestingCanvas
                  layout={layoutA}
                  defects={adHocMode ? defects : []}
                  drawDefects={drawDefects && adHocMode}
                  onAddDefect={(defect) => {
                    if (adHocMode) setDefects((current) => [...current, defect]);
                  }}
                  colorMode={colorMode}
                  showGrid={showGrid}
                  showGapOverlay={showGapOverlay}
                  hiddenSets={hiddenSets}
                  selectedPieceIndex={selectedPiece?.index ?? null}
                  onSelectPiece={setSelectedPiece}
                  viewport={viewport}
                  onViewportChange={setViewport}
                  canvasRefOut={canvasRef}
                  darkMode={darkMode}
                  toolpathRoute={
                    toolpathMode === "original"
                      ? toolpathResult?.original
                      : toolpathMode === "nearestNeighbor"
                        ? toolpathResult?.nearestNeighbor
                      : toolpathMode === "twoOpt"
                        ? toolpathResult?.twoOpt
                        : null
                  }
                  toolpathHome={toolpathResult?.home ?? [0, 0]}
                />
              ) : (
                <div className="flex h-full flex-col items-center justify-center gap-3 px-4 text-center text-xs text-[var(--fg-subtle)]">
                  <p>{t.inspector.quickRunnerHint}</p>
                  <button
                    type="button"
                    onClick={onGoToRunner}
                    className="inline-flex cursor-pointer items-center gap-1.5 rounded bg-[var(--primary)] px-3 py-1.5 text-xs font-semibold text-[var(--on-primary)] hover:bg-[var(--primary-hover)]"
                  >
                    <Play className="h-3.5 w-3.5" aria-hidden="true" />
                    {t.inspector.goToRunner}
                  </button>
                </div>
              )}
            </div>
          </Panel>

          {diffMode && layoutA && layoutB && (
            <Panel className="flex flex-wrap items-center justify-between gap-3 px-3 py-2 text-xs">
              <span className="font-semibold text-[var(--fg-muted)]">{t.inspector.deltaHeader}</span>
              <div className="flex flex-wrap items-center gap-4 font-mono-num">
                <span>
                  ΔSets:{" "}
                  <strong className="text-[var(--fg)]">
                    {layoutA.completeSets - layoutB.completeSets >= 0 ? "+" : ""}
                    {layoutA.completeSets - layoutB.completeSets}
                  </strong>
                </span>
                <span>
                  ΔWA:{" "}
                  <strong className="text-[var(--fg)]">
                    {layoutA.wasteAreaMm2 - layoutB.wasteAreaMm2 >= 0 ? "+" : ""}
                    {formatNumber(layoutA.wasteAreaMm2 - layoutB.wasteAreaMm2, 2)} mm²
                  </strong>
                </span>
                <span>
                  ΔUtil:{" "}
                  <strong className="text-[var(--fg)]">
                    {layoutA.utilizationPct - layoutB.utilizationPct >= 0 ? "+" : ""}
                    {formatNumber(layoutA.utilizationPct - layoutB.utilizationPct, 2)}%
                  </strong>
                </span>
              </div>
            </Panel>
          )}

          {diffMode && (
            <Panel className="overflow-hidden [container-type:inline-size]">
              <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border)] px-3 py-2 text-xs">
                <span className="shrink-0 font-medium">{t.inspector.secondaryCompare}</span>
                <select
                  aria-label={t.inspector.secondaryCompare}
                  value={compareLayoutId ?? ""}
                  onChange={(e) => onSelectCompareLayoutId(e.target.value || null)}
                  className="h-8 min-w-0 max-w-full flex-1 rounded border border-[var(--border-strong)] bg-[var(--surface)] px-2 font-mono-num text-xs sm:flex-initial"
                >
                  <option value="">--</option>
                  {availableLayoutRows.map((r) => {
                    const id = (r.layoutId ?? r.incumbentLayoutId) as string;
                    return (
                      <option key={`cmp-${id}`} value={id}>
                        {r.inputName} · {r.solver} ({r.completeSets ?? 0} {t.common.sets})
                      </option>
                    );
                  })}
                </select>
              </div>
              <div style={compareBoxStyle}>
                {layoutB ? (
                  <NestingCanvas
                    layout={layoutB}
                    colorMode={colorMode}
                    showGrid={showGrid}
                    showGapOverlay={showGapOverlay}
                    hiddenSets={hiddenSets}
                    selectedPieceIndex={null}
                    onSelectPiece={() => {}}
                    viewport={compareSameSheet ? viewport : compareViewport}
                    onViewportChange={compareSameSheet ? setViewport : setCompareViewport}
                    autoFit={!compareSameSheet}
                    darkMode={darkMode}
                  />
                ) : (
                  <div className="flex h-full items-center justify-center text-xs text-[var(--fg-subtle)]">
                    {t.inspector.selectLayout}
                  </div>
                )}
              </div>
            </Panel>
          )}

        </div>

        {/* Right Sidebar */}
        <div className="grid grid-cols-1 gap-3 md:grid-cols-2 lg:flex lg:flex-col lg:col-span-4">
          <Panel className="p-4">
            <div className="mb-3 flex items-center justify-between">
              <h2 className="text-sm font-semibold">{t.inspector.validationSummary}</h2>
              {layoutA && (
                <StatusPill status={layoutA.validationStatus === "valid" ? "STRICT VALID" : "INVALID"} />
              )}
            </div>
            {layoutA ? (
              <dl className="space-y-2 text-xs">
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.completeSets}</dt>
                  <dd className="font-mono-num font-semibold">{formatInt(layoutA.completeSets)}</dd>
                </div>
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.wasteArea}</dt>
                  <dd className="font-mono-num">{formatNumber(layoutA.wasteAreaMm2, 2)} mm²</dd>
                </div>
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.utilization}</dt>
                  <dd className="font-mono-num font-semibold">
                    {formatNumber(layoutA.utilizationPct, 2)}%
                  </dd>
                </div>
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.usedLength}</dt>
                  <dd className="font-mono-num">{formatNumber(layoutA.usedLengthMm, 2)} mm</dd>
                </div>
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.endRemnant}</dt>
                  <dd className="font-mono-num">{formatNumber(layoutA.endRemnantAreaMm2, 2)} mm²</dd>
                </div>
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.minGap}</dt>
                  <dd className="font-mono-num">
                    {layoutA.minGapMm !== null ? `${formatNumber(layoutA.minGapMm, 4)} mm` : "—"}
                  </dd>
                </div>
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.tightContacts}</dt>
                  <dd className="font-mono-num">{layoutA.tightCount}</dd>
                </div>
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.outOfBounds}</dt>
                  <dd className="font-mono-num">{layoutA.outOfBoundsCount}</dd>
                </div>
                <div className="border-t border-[var(--border)] pt-2 text-xs text-[var(--fg-subtle)]">
                  {t.common.parityBanner}
                </div>
              </dl>
            ) : (
              <p className="text-xs text-[var(--fg-subtle)]">{t.common.noData}</p>
            )}
          </Panel>

          <Panel className="p-4">
            <h2 className="mb-2 text-sm font-semibold">{t.inspector.selectedPiece}</h2>
            {selectedPiece ? (
              <dl className="space-y-1.5 text-xs">
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.pieceId}</dt>
                  <dd className="font-mono-num font-semibold">{selectedPiece.pieceId}</dd>
                </div>
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.setId}</dt>
                  <dd className="font-mono-num">#{selectedPiece.setId}</dd>
                </div>
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.shape}</dt>
                  <dd className="font-mono-num">
                    {selectedPiece.kind === "polygon"
                      ? fmt(t.inspector.polygonVerts, { n: selectedPiece.vertices?.length ?? 0 })
                      : fmt(t.inspector.circleRadius, { r: selectedPiece.radius ?? 0 })}
                  </dd>
                </div>
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.area}</dt>
                  <dd className="font-mono-num">{formatNumber(selectedPiece.areaMm2, 2)} mm²</dd>
                </div>
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.rotation}</dt>
                  <dd className="font-mono-num">{formatNumber(selectedPiece.rotationDeg, 2)}°</dd>
                </div>
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.nearestGap}</dt>
                  <dd className="font-mono-num">
                    {selectedPiece.minGapMm !== null
                      ? `${formatNumber(selectedPiece.minGapMm, 4)} mm`
                      : "—"}
                  </dd>
                </div>
                <div className="flex justify-between">
                  <dt className="text-[var(--fg-muted)]">{t.inspector.boundsStatus}</dt>
                  <dd className="font-mono-num">
                    {selectedPiece.outOfBounds ? "OUT_OF_BOUNDS" : "OK"}
                  </dd>
                </div>
              </dl>
            ) : (
              <p className="text-xs text-[var(--fg-subtle)]">{t.inspector.clickPieceHint}</p>
            )}
          </Panel>

          <Panel className="p-4">
            <div className="mb-2 flex items-center justify-between">
              <h2 className="text-sm font-semibold">
                {fmt(t.inspector.setsLegend, { n: distinctSetIds.length })}
              </h2>
              <div className="flex gap-2 text-xs">
                <button
                  type="button"
                  onClick={() => setHiddenSets(new Set())}
                  className="cursor-pointer text-[var(--primary)] hover:underline"
                >
                  {t.inspector.showAll}
                </button>
                <button
                  type="button"
                  onClick={() => setHiddenSets(new Set(distinctSetIds))}
                  className="cursor-pointer text-[var(--fg-muted)] hover:underline"
                >
                  {t.inspector.hideAll}
                </button>
              </div>
            </div>
            <div className="max-h-44 space-y-1 overflow-y-auto pr-1">
              {distinctSetIds.map((sid) => {
                const hidden = hiddenSets.has(sid);
                return (
                  <button
                    key={sid}
                    type="button"
                    onClick={() => {
                      setHiddenSets((prev) => {
                        const next = new Set(prev);
                        if (next.has(sid)) next.delete(sid);
                        else next.add(sid);
                        return next;
                      });
                    }}
                    aria-pressed={!hidden}
                    className={`flex w-full cursor-pointer items-center justify-between rounded px-2 py-1 text-xs font-mono-num hover:bg-[var(--surface-muted)] ${
                      hidden ? "opacity-45" : ""
                    }`}
                  >
                    <span className="inline-flex items-center gap-2">
                      {colorMode === "set" && (
                        <span
                          aria-hidden="true"
                          className="h-3 w-3 rounded-sm border border-[var(--border-strong)]"
                          style={{ backgroundColor: SET_PALETTE[Math.max(0, sid - 1) % SET_PALETTE.length] }}
                        />
                      )}
                      {fmt(t.inspector.setLabel, { n: sid })}
                    </span>
                    {hidden ? (
                      <EyeOff className="h-3.5 w-3.5" aria-hidden="true" />
                    ) : (
                      <Eye className="h-3.5 w-3.5" aria-hidden="true" />
                    )}
                  </button>
                );
              })}
            </div>
          </Panel>
        </div>
      </div>

      {layoutA && layoutA.pieceCatalog.length > 0 && (
        <PieceCatalogGrid
          t={t}
          items={layoutA.pieceCatalog}
          setAreaMm2={layoutA.setAreaMm2}
          selectedPieceId={selectedPiece?.pieceId ?? null}
          onSelectPieceId={(pieceId) => {
            const match = layoutA.pieces.find((p) => p.pieceId === pieceId) ?? null;
            setSelectedPiece(match);
          }}
        />
      )}
    </div>
  );
}
