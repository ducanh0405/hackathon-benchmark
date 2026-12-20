import {
  CheckCircle2,
  Eye,
  FileJson,
  FolderOpen,
  Play,
  RotateCcw,
  Square,
  Upload,
  X,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import type { BenchJobSnapshot, RunPreset } from "@gltech/shared";
import { api } from "../../api/client.js";
import { Panel, StatusPill } from "../../components/ui/Primitives.js";
import { fmt, type Dictionary } from "../../i18n/index.js";

interface RunnerViewProps {
  t: Dictionary;
  onOpenResults: (sourceId: string | null) => void;
  onOpenInspector: (
    sourceId: string | null,
    toolpath?: { layoutId?: string; outputPath: string; home: [number, number] },
  ) => void;
  onJobCompleted?: () => void;
  onRunningChange?: (running: boolean) => void;
}

interface SelectedFileInfo {
  inputPath: string;
  name: string;
  sheetL?: number;
  sheetW?: number;
  pieceTypes?: number;
  totalPieces?: number;
}

export function RunnerView({
  t,
  onOpenResults,
  onOpenInspector,
  onJobCompleted,
  onRunningChange,
}: RunnerViewProps) {
  const [solvers, setSolvers] = useState<string[]>([]);
  const [presets, setPresets] = useState<RunPreset[]>([]);
  const [resultsDir, setResultsDir] = useState("");

  const [selectedFiles, setSelectedFiles] = useState<SelectedFileInfo[]>([]);
  const [selectedSolvers, setSelectedSolvers] = useState<string[]>([]);
  const [selectedPreset, setSelectedPreset] = useState<RunPreset | null>(null);
  const [selectedProfile, setSelectedProfile] = useState<"contest" | "generic">("contest");
  const [lockAngles, setLockAngles] = useState(false);
  const [defectText, setDefectText] = useState("");
  const [toolpathEnabled, setToolpathEnabled] = useState(false);
  const [homeX, setHomeX] = useState("0");
  const [homeY, setHomeY] = useState("0");

  const [dragOver, setDragOver] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [job, setJob] = useState<BenchJobSnapshot | null>(null);
  const [logOpen, setLogOpen] = useState(false);
  const [elapsedSec, setElapsedSec] = useState(0);
  const [error, setError] = useState<string | null>(null);

  const fileInputRef = useRef<HTMLInputElement>(null);
  const logBoxRef = useRef<HTMLDivElement>(null);
  const esRef = useRef<EventSource | null>(null);
  const onJobCompletedRef = useRef(onJobCompleted);
  onJobCompletedRef.current = onJobCompleted;

  const attachJobStream = useCallback((jobId: string) => {
    esRef.current?.close();
    const es = new EventSource(`/api/bench/jobs/${encodeURIComponent(jobId)}/stream`);
    esRef.current = es;
    const handleJobSnapshotEvent = (ev: Event) => {
      const msg = ev as MessageEvent<string>;
      try {
        const payload = JSON.parse(msg.data) as { job?: BenchJobSnapshot };
        if (payload.job) {
          setJob(payload.job);
          if (payload.job.status !== "running") {
            es.close();
            if (esRef.current === es) {
              esRef.current = null;
            }
            if (payload.job.status === "completed") {
              onJobCompletedRef.current?.();
            }
          }
        }
      } catch {
        // Ignore malformed keepalive frames.
      }
    };
    const handleLogEvent = (ev: Event) => {
      const msg = ev as MessageEvent<string>;
      try {
        const payload = JSON.parse(msg.data) as {
          line?: string;
          replaceIndex?: number | null;
          job?: BenchJobSnapshot;
        };
        if (payload.job) {
          setJob(payload.job);
          return;
        }
        const line = payload.line;
        if (typeof line !== "string") return;
        const replaceIdx = payload.replaceIndex ?? null;
        setJob((prev) => {
          if (!prev) return prev;
          const nextLogs = [...prev.logs];
          if (replaceIdx !== null && replaceIdx >= 0 && replaceIdx < nextLogs.length) {
            nextLogs[replaceIdx] = line;
          } else {
            nextLogs.push(line);
            if (nextLogs.length > 1000) {
              nextLogs.shift();
            }
          }
          return { ...prev, logs: nextLogs };
        });
      } catch {
        // Ignore malformed log frames.
      }
    };
    es.addEventListener("snapshot", handleJobSnapshotEvent);
    es.addEventListener("log", handleLogEvent);
    es.addEventListener("status", handleJobSnapshotEvent);
    es.onerror = () => {
      es.close();
      if (esRef.current === es) {
        esRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    Promise.all([api.solvers(), api.presets(), api.health(), api.jobs()])
      .then(([solRes, preRes, healthRes, jobsRes]) => {
        setSolvers(solRes.solvers);
        setSelectedSolvers([...solRes.solvers]);

        setPresets(preRes.presets);
        const contestPresets = preRes.presets.filter((p) => p.profile === "contest");
        if (contestPresets.length > 0) {
          setSelectedPreset(contestPresets[0]);
        }

        if (healthRes.resultsDir) {
          setResultsDir(healthRes.resultsDir);
        }

        if (jobsRes.activeJobId) {
          const active = jobsRes.jobs.find((j) => j.jobId === jobsRes.activeJobId);
          if (active) {
            setJob(active);
            setLogOpen(true);
            const activePaths =
              active.request.inputPaths && active.request.inputPaths.length > 0
                ? active.request.inputPaths
                : [active.request.inputPath];
            setSelectedFiles(
              activePaths.map((p) => ({
                inputPath: p,
                name: p.split(/[/\\]/).pop() ?? p,
              })),
            );
            attachJobStream(active.jobId);
          }
        }
      })
      .catch((err) => setError(err instanceof Error ? err.message : String(err)));

    return () => {
      esRef.current?.close();
      esRef.current = null;
    };
  }, [attachJobStream]);

  useEffect(() => {
    onRunningChange?.(job?.status === "running");
  }, [job?.status, onRunningChange]);

  useEffect(() => {
    if (job?.status !== "running") return;
    const startMs = Date.parse(job.startedAt) || Date.now();
    const timer = setInterval(() => {
      setElapsedSec(Math.max(0, (Date.now() - startMs) / 1000));
    }, 200);
    return () => clearInterval(timer);
  }, [job?.status, job?.startedAt]);

  useEffect(() => {
    if (logBoxRef.current) {
      logBoxRef.current.scrollTop = logBoxRef.current.scrollHeight;
    }
  }, [job?.logs]);

  const handleImportFiles = async (fileList: FileList | File[] | null | undefined) => {
    const files = fileList ? Array.from(fileList) : [];
    if (files.length === 0 || job?.status === "running") return;
    setError(null);
    setUploading(true);
    try {
      const uploadedItems: SelectedFileInfo[] = [];
      for (const file of files) {
        const content = await file.text();
        const uploaded = await api.uploadInput(file.name, content);
        uploadedItems.push({
          inputPath: uploaded.inputPath,
          name: uploaded.name,
          sheetL: uploaded.sheetL,
          sheetW: uploaded.sheetW,
          pieceTypes: uploaded.pieceTypes,
          totalPieces: uploaded.totalPieces,
        });
      }
      setSelectedFiles((prev) => {
        const next = [...prev];
        for (const item of uploadedItems) {
          const existingIdx = next.findIndex((p) => p.name === item.name);
          if (existingIdx >= 0) next[existingIdx] = item;
          else next.push(item);
        }
        return next;
      });
      setJob(null);
      setLogOpen(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setUploading(false);
    }
  };

  const handleResetForNewSet = () => {
    if (job?.status === "running") return;
    esRef.current?.close();
    esRef.current = null;
    setSelectedFiles([]);
    setJob(null);
    setLogOpen(false);
    setElapsedSec(0);
    setError(null);
  };

  const toggleSolver = (name: string) => {
    setSelectedSolvers((prev) =>
      prev.includes(name) ? prev.filter((s) => s !== name) : [...prev, name],
    );
  };

  const handleRunAndSave = async () => {
    if (selectedFiles.length === 0 || selectedSolvers.length === 0 || !selectedPreset) return;
    setError(null);
    setElapsedSec(0);
    setLogOpen(true);
    try {
      const inputPaths = selectedFiles.map((f) => f.inputPath);
      const defects = defectText
        .split(/\r?\n/)
        .map((line) => line.trim())
        .filter(Boolean)
        .map((line) => {
          const [x, y, w, h] = line.split(/[\s,]+/);
          return { x: Number(x), y: Number(y), w: Number(w), h: Number(h) };
        });
      const { job: started } = await api.startBench({
        inputPath: inputPaths[0],
        inputPaths,
        profile: selectedProfile,
        solvers: selectedSolvers,
        timeLimitMs: selectedPreset.timeLimitMs,
        safetyOverheadMs: selectedPreset.safetyOverheadMs,
        seed: selectedPreset.seed,
        toolpath: { enabled: toolpathEnabled, home: [Number(homeX), Number(homeY)] },
        runLabel:
          selectedFiles.length === 1
            ? selectedFiles[0].name.replace(/\.json$/i, "")
            : `batch-${selectedFiles.length}sets`,
        saveLayouts: selectedPreset.saveLayouts,
        ...(selectedProfile === "generic" && lockAngles ? { allowed_angles: [0, 180] } : {}),
        ...(selectedProfile === "generic" && defects.length > 0 ? { defects } : {}),
      });
      setJob(started);
      attachJobStream(started.jobId);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCancel = async () => {
    if (!job || job.status !== "running") return;
    try {
      const { job: updated } = await api.cancelBench(job.jobId);
      setJob(updated);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const formatBudgetLabel = (ms: number) =>
    ms >= 1000 && ms % 1000 === 0 ? `${ms / 1000}s` : `${ms}ms`;

  const isRunning = job?.status === "running";

  return (
    <div className="mx-auto max-w-3xl space-y-4">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0 flex-1">
          <h2 className="text-lg font-bold tracking-tight">{t.runner.title}</h2>
          <p className="mt-1 text-sm text-[var(--fg-muted)]">{t.runner.subtitle}</p>
        </div>
        {(selectedFiles.length > 0 || job) && !isRunning && (
          <button
            type="button"
            onClick={handleResetForNewSet}
            className="inline-flex h-9 shrink-0 cursor-pointer items-center gap-1.5 rounded border border-[var(--border-strong)] bg-[var(--surface)] px-3 text-xs font-medium text-[var(--fg)] hover:bg-[var(--surface-muted)]"
          >
            <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" />
            {t.runner.resetFormBtn}
          </button>
        )}
      </div>

      {error && (
        <div className="rounded border border-[var(--danger)] bg-[var(--danger-soft)] px-3 py-2 text-xs text-[var(--danger)]">
          {error}
        </div>
      )}

      {/* Step 1: Select or Drop 1 or multiple .json files */}
      <Panel className="p-4">
        <h3 className="text-sm font-semibold">{t.runner.step1Title}</h3>

        <input
          ref={fileInputRef}
          type="file"
          multiple
          accept=".json,application/json"
          aria-label={t.runner.chooseFileBtn}
          className="hidden"
          onChange={(e) => {
            handleImportFiles(e.target.files);
            e.target.value = "";
          }}
        />

        <div
          onDragOver={(e) => {
            if (isRunning) return;
            e.preventDefault();
            setDragOver(true);
          }}
          onDragLeave={() => setDragOver(false)}
          onDrop={(e) => {
            if (isRunning) return;
            e.preventDefault();
            setDragOver(false);
            handleImportFiles(e.dataTransfer.files);
          }}
          className={`mt-3 flex flex-col items-center justify-center rounded-lg border-2 border-dashed p-5 text-center transition-colors ${
            dragOver
              ? "border-[var(--primary)] bg-[var(--primary-soft)]"
              : "border-[var(--border-strong)] bg-[var(--surface-muted)]/60"
          }`}
        >
          <Upload className="h-6 w-6 text-[var(--primary)]" aria-hidden="true" />
          <button
            type="button"
            disabled={uploading || isRunning}
            onClick={() => fileInputRef.current?.click()}
            className="mt-3 inline-flex h-10 cursor-pointer items-center gap-2 rounded bg-[var(--primary)] px-4 text-sm font-semibold text-[var(--on-primary)] hover:bg-[var(--primary-hover)] disabled:cursor-not-allowed disabled:opacity-50"
          >
            <FileJson className="h-4 w-4" aria-hidden="true" />
            {t.runner.chooseFileBtn}
          </button>
          <p className="mt-2 text-xs text-[var(--fg-muted)]">{t.runner.dropHint}</p>
        </div>

        {selectedFiles.length > 0 && (
          <div
            data-testid="selected-input-summary"
            className="mt-3 space-y-2 rounded border border-[var(--primary)]/40 bg-[var(--primary-soft)] px-3 py-2 text-xs font-mono-num text-[var(--fg)]"
          >
            <div className="break-words font-semibold">
              {selectedFiles.length === 1 &&
              selectedFiles[0].sheetL !== undefined &&
              selectedFiles[0].sheetW !== undefined
                ? fmt(t.runner.fileSummaryFmt, {
                    name: selectedFiles[0].name,
                    L: selectedFiles[0].sheetL,
                    W: selectedFiles[0].sheetW,
                    types: selectedFiles[0].pieceTypes ?? 0,
                    pieces: selectedFiles[0].totalPieces ?? 0,
                  })
                : selectedFiles.length === 1
                  ? `${selectedFiles[0].name} (${selectedFiles[0].inputPath})`
                  : fmt(t.runner.multiSummaryFmt, {
                      files: selectedFiles.length,
                      solvers: selectedSolvers.length,
                      runs: selectedFiles.length * selectedSolvers.length,
                    })}
            </div>
            {selectedFiles.length > 1 && (
              <div className="flex max-h-24 flex-wrap gap-1.5 overflow-y-auto">
                {selectedFiles.map((f) => (
                  <span
                    key={f.inputPath}
                    className="inline-flex items-center gap-1 rounded border border-[var(--primary)]/30 bg-[var(--surface)] px-2 py-0.5 text-xs"
                  >
                    <span>{f.name}</span>
                    {!isRunning && (
                      <button
                        type="button"
                        aria-label={`Remove ${f.name}`}
                        onClick={() =>
                          setSelectedFiles((prev) =>
                            prev.filter((item) => item.inputPath !== f.inputPath),
                          )
                        }
                        className="cursor-pointer text-[var(--fg-muted)] hover:text-[var(--danger)]"
                      >
                        <X className="h-3 w-3" aria-hidden="true" />
                      </button>
                    )}
                  </span>
                ))}
              </div>
            )}
          </div>
        )}
      </Panel>

      {/* Step 2: Select Solvers & Budget */}
      <Panel className="space-y-4 p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="text-sm font-semibold">{t.runner.step2Title}</h3>
          <div className="flex items-center gap-3 text-xs">
            <button
              type="button"
              disabled={isRunning}
              onClick={() => setSelectedSolvers([...solvers])}
              className="cursor-pointer font-medium text-[var(--primary)] hover:underline disabled:opacity-50"
            >
              {fmt(t.runner.selectAllSolvers, { n: solvers.length })}
            </button>
            <button
              type="button"
              disabled={isRunning}
              onClick={() => setSelectedSolvers([])}
              className="cursor-pointer font-medium text-[var(--fg-muted)] hover:text-[var(--fg)] hover:underline disabled:opacity-50"
            >
              {t.runner.clearSolvers}
            </button>
          </div>
        </div>

        <div className="flex flex-wrap gap-1.5">
          {solvers.map((solver) => {
            const active = selectedSolvers.includes(solver);
            return (
              <button
                key={solver}
                type="button"
                disabled={isRunning}
                aria-pressed={active}
                onClick={() => toggleSolver(solver)}
                className={`cursor-pointer rounded border px-3 py-1.5 font-mono-num text-xs disabled:cursor-not-allowed disabled:opacity-60 ${
                  active
                    ? "border-[var(--primary)] bg-[var(--primary)] font-semibold text-[var(--on-primary)]"
                    : "border-[var(--border-strong)] bg-[var(--surface)] text-[var(--fg)] hover:bg-[var(--surface-muted)]"
                }`}
              >
                {solver}
              </button>
            );
          })}
        </div>

        <div className="flex flex-wrap items-center gap-2 border-t border-[var(--border)] pt-3 text-xs">
          <span className="font-medium text-[var(--fg-muted)]">{t.runner.profileLabel}</span>
          {(["contest", "generic"] as const).map((profile) => (
            <button
              key={profile}
              type="button"
              disabled={isRunning}
              aria-pressed={selectedProfile === profile}
              onClick={() => {
                setSelectedProfile(profile);
                setSelectedPreset(presets.find((preset) => preset.profile === profile) ?? null);
              }}
              className={`cursor-pointer rounded border px-3 py-1.5 font-medium disabled:opacity-60 ${
                selectedProfile === profile
                  ? "border-[var(--primary)] bg-[var(--primary-soft)] text-[var(--primary)]"
                  : "border-[var(--border-strong)] text-[var(--fg-muted)]"
              }`}
            >
              {profile === "contest" ? t.runner.contestProfile : t.runner.genericProfile}
            </button>
          ))}
        </div>

        {presets.filter((preset) => preset.profile === selectedProfile).length > 0 && (
          <div className="flex flex-col gap-2 border-t border-[var(--border)] pt-3 sm:flex-row sm:items-center sm:justify-between sm:gap-3">
            <span className="text-xs font-medium text-[var(--fg-muted)]">{t.runner.budgetLabel}</span>
            <div className="grid grid-cols-4 rounded border border-[var(--border)] bg-[var(--surface-muted)] p-0.5 text-xs sm:inline-flex">
              {presets.filter((preset) => preset.profile === selectedProfile).map((preset) => {
                const active = selectedPreset?.id === preset.id;
                return (
                  <button
                    key={preset.id}
                    type="button"
                    disabled={isRunning}
                    aria-pressed={active}
                    onClick={() => setSelectedPreset(preset)}
                    className={`cursor-pointer rounded px-2 py-2 font-mono-num font-medium disabled:opacity-60 sm:px-3 sm:py-1.5 ${
                      active
                        ? "bg-[var(--surface)] font-semibold text-[var(--fg)]"
                        : "text-[var(--fg-muted)]"
                    }`}
                  >
                    {formatBudgetLabel(preset.timeLimitMs)}
                  </button>
                );
              })}
            </div>
          </div>
        )}

        {selectedProfile === "generic" && (
          <div className="space-y-3 rounded border border-[var(--border)] bg-[var(--surface-muted)]/50 p-3">
            <h4 className="text-xs font-semibold">{t.runner.genericConstraintsLabel}</h4>
            <label className="flex items-center gap-2 text-xs text-[var(--fg)]">
              <input
                type="checkbox"
                checked={lockAngles}
                disabled={isRunning}
                onChange={(event) => setLockAngles(event.target.checked)}
              />
              {t.runner.lockAnglesLabel}
            </label>
            <label className="block space-y-1 text-xs text-[var(--fg)]">
              <span>{t.runner.defectsLabel}</span>
              <textarea
                value={defectText}
                disabled={isRunning}
                onChange={(event) => setDefectText(event.target.value)}
                placeholder={t.runner.defectsPlaceholder}
                rows={3}
                className="w-full rounded border border-[var(--border-strong)] bg-[var(--surface)] px-2 py-1.5 font-mono-num text-xs text-[var(--fg)]"
              />
              <span className="block text-[var(--fg-muted)]">{t.runner.defectsHint}</span>
            </label>
          </div>
        )}

        <div className="space-y-2 rounded border border-[var(--border)] bg-[var(--surface-muted)]/50 p-3">
          <label className="flex items-start gap-2 text-xs font-medium text-[var(--fg)]">
            <input
              type="checkbox"
              checked={toolpathEnabled}
              disabled={isRunning}
              onChange={(event) => setToolpathEnabled(event.target.checked)}
              className="mt-0.5"
            />
            <span>Tối ưu đường cắt CNC (NN + 2-opt) sau khi chạy solver</span>
          </label>
          {toolpathEnabled && (
            <div className="flex flex-wrap items-center gap-2 pl-6 text-xs text-[var(--fg-muted)]">
              <span>Gốc máy home (mm)</span>
              <label className="flex items-center gap-1">x
                <input type="number" value={homeX} disabled={isRunning} onChange={(event) => setHomeX(event.target.value)}
                  className="w-20 rounded border border-[var(--border-strong)] bg-[var(--surface)] px-2 py-1 font-mono-num text-[var(--fg)]" />
              </label>
              <label className="flex items-center gap-1">y
                <input type="number" value={homeY} disabled={isRunning} onChange={(event) => setHomeY(event.target.value)}
                  className="w-20 rounded border border-[var(--border-strong)] bg-[var(--surface)] px-2 py-1 font-mono-num text-[var(--fg)]" />
              </label>
            </div>
          )}
        </div>

        {resultsDir && (
          <div className="flex flex-col gap-1 rounded border border-[var(--border)] bg-[var(--surface-muted)]/60 px-3 py-2 text-xs text-[var(--fg-muted)] sm:flex-row sm:items-center sm:gap-2">
            <div className="flex shrink-0 items-center gap-2">
              <FolderOpen className="h-4 w-4 shrink-0" aria-hidden="true" />
              <span>{t.runner.saveLocationNote}</span>
            </div>
            <code className="min-w-0 break-all font-mono-num font-semibold text-[var(--fg)] sm:truncate">
              {resultsDir}
            </code>
          </div>
        )}
      </Panel>

      {/* Step 3: Run & Save */}
      <Panel className="space-y-3 p-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h3 className="text-sm font-semibold">{t.runner.step3Title}</h3>
          {job && <StatusPill status={job.status.toUpperCase()} />}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={
              selectedFiles.length === 0 ||
              selectedSolvers.length === 0 ||
              !selectedPreset ||
              (toolpathEnabled && (!homeX.trim() || !homeY.trim() || !Number.isFinite(Number(homeX)) || !Number.isFinite(Number(homeY)))) ||
              isRunning
            }
            onClick={handleRunAndSave}
            className="inline-flex h-10 w-full cursor-pointer items-center justify-center gap-2 rounded bg-[var(--primary)] px-4 text-sm font-semibold text-[var(--on-primary)] hover:bg-[var(--primary-hover)] disabled:cursor-not-allowed disabled:opacity-50 sm:w-auto"
          >
            <Play className="h-4 w-4" aria-hidden="true" />
            {t.runner.runAndSaveBtn}
          </button>

          {(selectedFiles.length === 0 || selectedSolvers.length === 0) && (
            <span className="text-xs text-[var(--fg-muted)]">
              {selectedFiles.length === 0 ? t.runner.needFileHint : t.runner.needSolverHint}
            </span>
          )}

          {isRunning && (
            <>
              <button
                type="button"
                onClick={handleCancel}
                className="inline-flex h-10 cursor-pointer items-center gap-1.5 rounded border border-[var(--danger)] px-3 text-sm font-medium text-[var(--danger)] hover:bg-[var(--danger-soft)]"
              >
                <Square className="h-3.5 w-3.5" aria-hidden="true" />
                {t.runner.cancelBtn}
              </button>
              <span className="font-mono-num text-xs text-[var(--fg-muted)]">
                {fmt(t.runner.elapsedFmt, { sec: elapsedSec.toFixed(1) })}
              </span>
            </>
          )}
        </div>

        {job && job.status === "completed" && (
          <div
            data-testid="runner-completed-card"
            className="space-y-3 rounded-lg border border-[var(--success)]/50 bg-[var(--success-soft)] p-3 text-xs"
          >
            <div className="flex items-center gap-2 font-semibold text-[var(--success)]">
              <CheckCircle2 className="h-4 w-4" aria-hidden="true" />
              <span>{t.runner.doneTitle}</span>
            </div>
            {job.error && (
              <div className="rounded border border-[var(--warning)]/60 bg-[var(--warning-soft)] px-2.5 py-1.5 text-xs text-[var(--warning)]">
                {job.error}
              </div>
            )}
            <div className="space-y-1 font-mono-num text-[var(--fg)]">
              <div>
                <span className="text-[var(--fg-muted)]">{t.runner.csvSavedLabel}: </span>
                <span className="break-all font-semibold">{job.outputCsv}</span>
              </div>
              <div>
                <span className="text-[var(--fg-muted)]">{t.runner.layoutsSavedLabel}: </span>
                <span className="break-all font-semibold">{job.layoutsDir}</span>
              </div>
              {job.toolpathOutputPath && (
                <div>
                  <span className="text-[var(--fg-muted)]">CNC toolpath JSON saved: </span>
                  <span className="break-all font-semibold">{job.toolpathOutputPath}</span>
                </div>
              )}
            </div>
            <div className="flex flex-col gap-2 sm:flex-row sm:flex-wrap">
              <button
                type="button"
                onClick={() => onOpenInspector(job.sourceId)}
                className="inline-flex h-9 w-full cursor-pointer items-center justify-center gap-1.5 rounded bg-[var(--primary)] px-3 text-xs font-semibold text-[var(--on-primary)] hover:bg-[var(--primary-hover)] sm:w-auto"
              >
                <Eye className="h-3.5 w-3.5" aria-hidden="true" />
                {t.runner.open2dNowBtn}
              </button>
              {job.toolpathOutputPath && (
                <button
                  type="button"
                  onClick={() => onOpenInspector(job.sourceId, {
                    layoutId: job.toolpathLayoutId,
                    outputPath: job.toolpathOutputPath!,
                    home: job.request.toolpath?.home ?? [0, 0],
                  })}
                  className="inline-flex h-9 w-full cursor-pointer items-center justify-center gap-1.5 rounded border border-[var(--success)]/50 bg-[var(--surface)] px-3 text-xs font-semibold text-[var(--success)] hover:bg-[var(--success-soft)] sm:w-auto"
                >
                  <Eye className="h-3.5 w-3.5" aria-hidden="true" />
                  Open CNC path in Inspector
                </button>
              )}
              <button
                type="button"
                onClick={() => onOpenResults(job.sourceId)}
                className="inline-flex h-9 w-full cursor-pointer items-center justify-center gap-1.5 rounded border border-[var(--border-strong)] bg-[var(--surface)] px-3 text-xs font-medium text-[var(--fg)] hover:bg-[var(--surface-muted)] sm:w-auto"
              >
                {t.runner.viewResultsBtn}
              </button>
              <button
                type="button"
                onClick={handleResetForNewSet}
                className="inline-flex h-9 w-full cursor-pointer items-center justify-center gap-1.5 rounded border border-[var(--border-strong)] bg-[var(--surface)] px-3 text-xs font-medium text-[var(--fg)] hover:bg-[var(--surface-muted)] sm:w-auto"
              >
                <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" />
                {t.runner.resetFormBtn}
              </button>
            </div>
          </div>
        )}

        {job && job.status === "failed" && job.error && (
          <div className="rounded border border-[var(--danger)] bg-[var(--danger-soft)] px-3 py-2 text-xs text-[var(--danger)]">
            {job.error}
          </div>
        )}

        {job && job.logs.length > 0 && (
          <details
            open={logOpen}
            onToggle={(e) => setLogOpen(e.currentTarget.open)}
            className="rounded border border-[var(--border)] bg-[var(--surface-muted)]/50 p-2 text-xs"
          >
            <summary className="cursor-pointer font-medium text-[var(--fg-muted)]">
              {t.runner.logToggle} ({job.logs.length})
            </summary>
            <div
              ref={logBoxRef}
              data-testid="runner-log-box"
              className="mt-2 max-h-60 overflow-auto rounded bg-[#0F172A] p-2.5 font-mono-num text-xs text-[#E2E8F0]"
            >
              {job.logs.map((line, i) => {
                const isActivePending =
                  isRunning && i === job.logs.length - 1 && line.endsWith(" ...");
                return (
                  <div key={i} className="whitespace-pre-wrap">
                    {line}
                    {isActivePending && (
                      <span
                        aria-hidden="true"
                        className="ml-1 inline-block h-3.5 w-2 align-middle bg-[#E2E8F0] animate-pulse"
                      />
                    )}
                  </div>
                );
              })}
            </div>
          </details>
        )}
      </Panel>
    </div>
  );
}
