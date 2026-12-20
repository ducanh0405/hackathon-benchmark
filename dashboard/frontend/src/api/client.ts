import type {
  BenchJobRequest,
  BenchJobSnapshot,
  CapabilityDescriptor,
  InputFileDescriptor,
  InspectedLayout,
  RunPreset,
  RunsResponse,
  SourceDescriptor,
  ToolpathOptimizationRequest,
  ToolpathResult,
} from "@gltech/shared";

async function requestJson<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, init);
  const text = await res.text();
  let data: unknown = null;
  try {
    data = text ? JSON.parse(text) : null;
  } catch {
    throw new Error(text || `HTTP ${res.status}`);
  }
  if (!res.ok) {
    const msg =
      data && typeof data === "object" && "error" in data
        ? String((data as { error: unknown }).error)
        : `HTTP ${res.status}`;
    throw new Error(msg);
  }
  return data as T;
}

export const api = {
  health: () =>
    requestJson<{
      ok: boolean;
      rustBinaryExists: boolean;
      rustBinaryPath: string;
      activeJobId: string | null;
      resultsDir: string;
    }>("/api/health"),

  capabilities: () =>
    requestJson<{ capabilities: CapabilityDescriptor[] }>("/api/capabilities"),

  solvers: () => requestJson<{ solvers: string[] }>("/api/solvers"),

  inputs: () => requestJson<{ inputs: InputFileDescriptor[] }>("/api/inputs"),

  uploadInput: (fileName: string, content: string) =>
    requestJson<{
      inputPath: string;
      relativePath: string;
      name: string;
      sheetL: number;
      sheetW: number;
      pieceTypes: number;
      totalPieces: number;
    }>("/api/inputs/upload", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ fileName, content }),
    }),

  presets: () => requestJson<{ presets: RunPreset[] }>("/api/presets"),

  runs: (
    params?: { source?: string; solver?: string; status?: string; q?: string },
    signal?: AbortSignal,
  ) => {
    const qs = new URLSearchParams();
    if (params?.source) qs.set("source", params.source);
    if (params?.solver) qs.set("solver", params.solver);
    if (params?.status) qs.set("status", params.status);
    if (params?.q) qs.set("q", params.q);
    const suffix = qs.toString() ? `?${qs.toString()}` : "";
    return requestJson<RunsResponse>(`/api/runs${suffix}`, { signal });
  },

  refresh: () =>
    requestJson<{ sources: SourceDescriptor[]; totalRuns: number }>("/api/refresh", {
      method: "POST",
    }),

  mountSource: (dirPath: string) =>
    requestJson<{ sources: SourceDescriptor[]; totalRuns: number }>("/api/sources/mount", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ path: dirPath }),
    }),

  uploadCsv: (filename: string, content: string) =>
    requestJson<{ source: SourceDescriptor | null; sources: SourceDescriptor[] }>(
      "/api/sources/upload",
      {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ filename, content }),
      },
    ),

  getLayout: (id: string) => requestJson<InspectedLayout>(`/api/layouts/${encodeURIComponent(id)}`),

  downloadLayoutUrl: (id: string) => `/api/layouts/${encodeURIComponent(id)}/raw`,

  inspectLayout: (payload: { inputJson: string; solutionJson: string; label?: string }) =>
    requestJson<InspectedLayout>("/api/layouts/inspect", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }),

  optimizeToolpath: (payload: ToolpathOptimizationRequest) =>
    requestJson<ToolpathResult>("/api/toolpath/optimize", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }),

  getSavedToolpath: (filename: string) =>
    requestJson<ToolpathResult>(`/api/toolpath/files/${encodeURIComponent(filename)}`),

  jobs: () =>
    requestJson<{ activeJobId: string | null; jobs: BenchJobSnapshot[] }>("/api/bench/jobs"),

  startBench: (req: BenchJobRequest) =>
    requestJson<{ job: BenchJobSnapshot }>("/api/bench/run", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(req),
    }),

  cancelBench: (jobId: string) =>
    requestJson<{ job: BenchJobSnapshot }>(`/api/bench/jobs/${encodeURIComponent(jobId)}/cancel`, {
      method: "POST",
    }),

  validate: (payload: {
    inputPath?: string;
    inputJson?: string;
    solutionPath?: string;
    solutionJson?: string;
    profile: "contest" | "generic";
    format: "official" | "internal";
  }) =>
    requestJson<{ exitCode: number | null; report: unknown; stderr: string | null }>(
      "/api/validate",
      {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      },
    ),

  evaluate: (payload: {
    inputPath?: string;
    inputJson?: string;
    solutionPath?: string;
    solutionJson?: string;
    profile: "contest" | "generic";
    format: "official" | "internal";
    scoringMode: "strict" | "drop-invalid";
  }) =>
    requestJson<{ exitCode: number | null; report: unknown; stderr: string | null }>(
      "/api/evaluate",
      {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      },
    ),

  normalize: (payload: { inputPath?: string; inputJson?: string; profile: "contest" | "generic" }) =>
    requestJson<{ exitCode: number | null; normalized: unknown; error: string | null }>(
      "/api/normalize",
      {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      },
    ),

  exportOfficial: (payload: {
    inputPath?: string;
    inputJson?: string;
    solutionPath?: string;
    solutionJson?: string;
  }) =>
    requestJson<{ exitCode: number; officialJson: unknown; rawText: string }>(
      "/api/export-official",
      {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      },
    ),
};
