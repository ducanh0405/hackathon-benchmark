import { Grid, LayoutDashboard, Moon, Play, Sun } from "lucide-react";
import { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import type { BenchmarkRow, SolverRankingEntry, SourceDescriptor } from "@gltech/shared";
import { api } from "../api/client.js";
import { OverviewView } from "../features/overview/OverviewView.js";
import { DICTIONARIES, type Lang } from "../i18n/index.js";

const InspectorView = lazy(() =>
  import("../features/inspector/InspectorView.js").then((m) => ({ default: m.InspectorView })),
);
const RunnerView = lazy(() =>
  import("../features/runner/RunnerView.js").then((m) => ({ default: m.RunnerView })),
);

type TabId = "results" | "inspector" | "runner";

export function App() {
  const initialParams =
    typeof window !== "undefined" ? new URLSearchParams(window.location.search) : null;

  const [tab, setTab] = useState<TabId>(() => {
    const q = initialParams?.get("tab");
    if (q === "results" || q === "overview") return "results";
    if (q === "inspector" || q === "runner") return q;
    return "results";
  });
  const [lang, setLang] = useState<Lang>(() => {
    const q = initialParams?.get("lang");
    if (q === "en" || q === "vi") return q;
    const saved = localStorage.getItem("gltech-lang");
    return saved === "en" ? "en" : "vi";
  });
  const [darkMode, setDarkMode] = useState<boolean>(() => {
    const q = initialParams?.get("theme");
    if (q === "dark") return true;
    if (q === "light") return false;
    return localStorage.getItem("gltech-theme") === "dark";
  });

  const [sources, setSources] = useState<SourceDescriptor[]>([]);
  const [rows, setRows] = useState<BenchmarkRow[]>([]);
  const [ranking, setRanking] = useState<SolverRankingEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const [selectedSource, setSelectedSource] = useState<string>(
    () => initialParams?.get("source") ?? "",
  );
  const initializedSourceRef = useRef(Boolean(initialParams?.get("source")));
  const skipNextSourceLoadRef = useRef<string | null>(null);
  const runsRequestSeqRef = useRef(0);
  const runsAbortRef = useRef<AbortController | null>(null);

  const [activeLayoutId, setActiveLayoutId] = useState<string | null>(null);
  const [compareLayoutId, setCompareLayoutId] = useState<string | null>(null);
  const [toolpathOpenRequest, setToolpathOpenRequest] = useState<{
    requestId: number;
    outputPath: string;
    home: [number, number];
  } | null>(null);
  const toolpathOpenRequestRef = useRef(0);
  const [runnerBusy, setRunnerBusy] = useState(false);
  const [runnerMounted, setRunnerMounted] = useState(() => initialParams?.get("tab") === "runner");

  const t = DICTIONARIES[lang];

  useEffect(() => {
    if (tab === "runner" && !runnerMounted) {
      setRunnerMounted(true);
    }
  }, [tab, runnerMounted]);

  useEffect(() => {
    localStorage.setItem("gltech-lang", lang);
    document.documentElement.lang = lang;
  }, [lang]);

  useEffect(() => {
    localStorage.setItem("gltech-theme", darkMode ? "dark" : "light");
    document.documentElement.dataset.theme = darkMode ? "dark" : "light";
  }, [darkMode]);

  const loadRuns = useCallback(async (overrideSource?: string) => {
    if (overrideSource === undefined && skipNextSourceLoadRef.current === selectedSource) {
      skipNextSourceLoadRef.current = null;
      return;
    }
    runsAbortRef.current?.abort();
    const controller = new AbortController();
    runsAbortRef.current = controller;
    const reqId = ++runsRequestSeqRef.current;

    setLoading(true);
    setError(null);
    const useAuto = overrideSource === undefined && !initializedSourceRef.current;
    const activeSrc = useAuto ? "auto" : overrideSource !== undefined ? overrideSource : selectedSource;
    try {
      const res = await api.runs(
        {
          source: activeSrc || undefined,
        },
        controller.signal,
      );
      if (reqId !== runsRequestSeqRef.current) return;
      setSources(res.sources);

      if (useAuto) {
        initializedSourceRef.current = true;
        if (res.selectedSourceId && res.selectedSourceId !== selectedSource) {
          skipNextSourceLoadRef.current = res.selectedSourceId;
          setSelectedSource(res.selectedSourceId);
        }
      }

      setRows(res.rows);
      setRanking(res.ranking);
    } catch (err) {
      if (err instanceof DOMException && err.name === "AbortError") return;
      if (reqId !== runsRequestSeqRef.current) return;
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      if (reqId === runsRequestSeqRef.current) {
        setLoading(false);
      }
    }
  }, [selectedSource]);

  useEffect(() => {
    loadRuns();
  }, [loadRuns]);

  const handleRefresh = async () => {
    setLoading(true);
    try {
      await api.refresh();
      await loadRuns();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setLoading(false);
    }
  };

  const handleInspectLayout = (layoutId: string) => {
    setActiveLayoutId(layoutId);
    setCompareLayoutId(null);
    setTab("inspector");
  };

  const handleCompareLayouts = (layoutA: string, layoutB: string) => {
    setActiveLayoutId(layoutA);
    setCompareLayoutId(layoutB);
    setTab("inspector");
  };

  const handleOpenResultsFromRunner = async (sourceId: string | null) => {
    if (sourceId) {
      initializedSourceRef.current = true;
      skipNextSourceLoadRef.current = sourceId;
      setSelectedSource(sourceId);
      await loadRuns(sourceId);
    } else {
      await loadRuns();
    }
    setTab("results");
  };

  const handleOpenInspectorFromRunner = async (
    sourceId: string | null,
    toolpath?: { layoutId?: string; outputPath: string; home: [number, number] },
  ) => {
    runsAbortRef.current?.abort();
    const controller = new AbortController();
    runsAbortRef.current = controller;
    const reqId = ++runsRequestSeqRef.current;

    try {
      await api.refresh();
      const targetSrc = sourceId || selectedSource;
      if (sourceId) {
        initializedSourceRef.current = true;
        skipNextSourceLoadRef.current = sourceId;
        setSelectedSource(sourceId);
      }
      const res = await api.runs({ source: targetSrc || undefined }, controller.signal);
      if (reqId !== runsRequestSeqRef.current) return;
      setSources(res.sources);
      setRows(res.rows);
      setRanking(res.ranking);

      const requestedRow = toolpath?.layoutId
        ? res.rows.find((row) => row.layoutId === toolpath.layoutId || row.incumbentLayoutId === toolpath.layoutId)
        : null;
      const bestRow =
        res.rows
          .filter((r) => (r.layoutId ?? r.incumbentLayoutId) !== null)
          .sort((a, b) => (b.completeSets ?? 0) - (a.completeSets ?? 0))[0] ?? null;

      const selectedRow = requestedRow ?? bestRow;
      if (selectedRow) {
        setActiveLayoutId(requestedRow && toolpath?.layoutId
          ? toolpath.layoutId
          : selectedRow.layoutId ?? selectedRow.incumbentLayoutId);
        setCompareLayoutId(null);
      }
      if (toolpath) {
        setToolpathOpenRequest({ ...toolpath, requestId: ++toolpathOpenRequestRef.current });
      }
    } catch (err) {
      if (err instanceof DOMException && err.name === "AbortError") return;
      if (reqId !== runsRequestSeqRef.current) return;
      setError(err instanceof Error ? err.message : String(err));
    }
    setTab("inspector");
  };

  const navItems: Array<{ id: TabId; label: string; icon: typeof LayoutDashboard }> = [
    { id: "results", label: t.nav.results, icon: LayoutDashboard },
    { id: "inspector", label: t.nav.inspector, icon: Grid },
    { id: "runner", label: t.nav.runner, icon: Play },
  ];

  return (
    <div className="min-h-screen bg-[var(--bg)] text-[var(--fg)]">
      <header className="sticky top-0 z-30 border-b border-[var(--border)] bg-[var(--surface)]">
        <div className="mx-auto flex h-14 max-w-[1440px] items-center justify-between gap-2 px-3 sm:gap-3 sm:px-4">
          <div className="flex min-w-0 items-center gap-2.5 sm:gap-3">
            <svg width="24" height="24" viewBox="0 0 28 28" aria-hidden="true" className="shrink-0">
              <rect x="2" y="2" width="24" height="24" rx="4" fill="var(--primary)" />
              <rect x="5" y="6" width="9" height="8" rx="1" fill="#FFFFFF" opacity="0.92" />
              <rect x="16" y="6" width="7" height="16" rx="1" fill="#F59E0B" opacity="0.95" />
              <circle cx="9.5" cy="18.5" r="3.5" fill="#10B981" />
            </svg>
            <h1 className="truncate whitespace-nowrap text-sm font-bold tracking-tight sm:text-base">{t.appName}</h1>
          </div>

          <nav
            className="fixed inset-x-0 bottom-0 z-30 grid grid-cols-3 border-t border-[var(--border)] bg-[var(--surface)]/95 px-2 py-1.5 backdrop-blur sm:static sm:flex sm:grid-cols-none sm:items-center sm:gap-1 sm:border-0 sm:bg-transparent sm:p-0 sm:backdrop-blur-none"
            aria-label="Primary tabs"
          >
            {navItems.map((item) => {
              const Icon = item.icon;
              const active = tab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setTab(item.id)}
                  aria-label={item.label}
                  aria-current={active ? "page" : undefined}
                  className={`inline-flex cursor-pointer flex-col items-center justify-center gap-0.5 rounded py-1.5 text-xs font-medium sm:h-9 sm:flex-row sm:gap-1.5 sm:px-3 sm:py-0 sm:text-sm ${
                    active
                      ? "bg-[var(--primary)] text-[var(--on-primary)]"
                      : "text-[var(--fg-muted)] hover:bg-[var(--surface-muted)] hover:text-[var(--fg)]"
                  }`}
                >
                  <Icon className="h-4 w-4 shrink-0" aria-hidden="true" />
                  <span className="truncate">{item.label}</span>
                  {item.id === "runner" && runnerBusy && (
                    <span
                      aria-hidden="true"
                      className="h-2 w-2 shrink-0 rounded-full bg-[var(--accent)] animate-pulse"
                    />
                  )}
                </button>
              );
            })}
          </nav>

          <div className="flex items-center gap-2">
            <div
              role="group"
              aria-label={t.common.language}
              className="inline-flex rounded border border-[var(--border)] bg-[var(--surface-muted)] p-0.5 text-xs font-semibold"
            >
              <button
                type="button"
                onClick={() => setLang("vi")}
                aria-pressed={lang === "vi"}
                className={`cursor-pointer rounded px-2 py-1 ${
                  lang === "vi" ? "bg-[var(--surface)] text-[var(--fg)]" : "text-[var(--fg-muted)]"
                }`}
              >
                VI
              </button>
              <button
                type="button"
                onClick={() => setLang("en")}
                aria-pressed={lang === "en"}
                className={`cursor-pointer rounded px-2 py-1 ${
                  lang === "en" ? "bg-[var(--surface)] text-[var(--fg)]" : "text-[var(--fg-muted)]"
                }`}
              >
                EN
              </button>
            </div>

            <button
              type="button"
              onClick={() => setDarkMode((v) => !v)}
              aria-label={darkMode ? t.common.lightMode : t.common.darkMode}
              title={darkMode ? t.common.lightMode : t.common.darkMode}
              className="inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded border border-[var(--border)] bg-[var(--surface)] text-[var(--fg-muted)] hover:bg-[var(--surface-muted)] hover:text-[var(--fg)]"
            >
              {darkMode ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
            </button>
          </div>
        </div>
      </header>

      <main className="mx-auto max-w-[1440px] px-3 pt-4 pb-20 sm:px-4 sm:pb-6">
        {error && (
          <div className="mb-3 rounded border border-[var(--danger)] bg-[var(--danger-soft)] px-3 py-2 text-xs text-[var(--danger)]">
            {error}
          </div>
        )}

        {tab === "results" && (
          <OverviewView
            t={t}
            rows={rows}
            ranking={ranking}
            sources={sources}
            selectedSource={selectedSource}
            loading={loading}
            onSelectSource={setSelectedSource}
            onRefresh={handleRefresh}
            onGoToRunner={() => setTab("runner")}
            onInspectLayout={handleInspectLayout}
            onCompareLayouts={handleCompareLayouts}
          />
        )}

        {tab === "inspector" && (
          <Suspense
            fallback={
              <div className="py-12 text-center text-xs text-[var(--fg-subtle)]">
                {t.common.loading}
              </div>
            }
          >
            <InspectorView
              t={t}
              rows={rows}
              activeLayoutId={activeLayoutId}
              compareLayoutId={compareLayoutId}
              onSelectLayoutId={setActiveLayoutId}
              onSelectCompareLayoutId={setCompareLayoutId}
              onClearCompare={() => setCompareLayoutId(null)}
              onGoToRunner={() => setTab("runner")}
              darkMode={darkMode}
              toolpathOpenRequest={toolpathOpenRequest}
              onToolpathOpenHandled={(requestId) => {
                setToolpathOpenRequest((current) => current?.requestId === requestId ? null : current);
              }}
            />
          </Suspense>
        )}

        {runnerMounted && (
          <div className={tab === "runner" ? undefined : "hidden"}>
            <Suspense
              fallback={
                <div className="py-12 text-center text-xs text-[var(--fg-subtle)]">
                  {t.common.loading}
                </div>
              }
            >
              <RunnerView
                t={t}
                onOpenResults={handleOpenResultsFromRunner}
                onOpenInspector={handleOpenInspectorFromRunner}
                onJobCompleted={() => {
                  void loadRuns();
                }}
                onRunningChange={setRunnerBusy}
              />
            </Suspense>
          </div>
        )}
      </main>
    </div>
  );
}
