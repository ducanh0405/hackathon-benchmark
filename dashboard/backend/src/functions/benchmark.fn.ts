import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import type { BenchJobRequest } from "@gltech/shared";
import { resolveAllowedPath } from "../config/paths.js";
import { getRequestInputPaths, validateBenchRequest } from "../config/runPresets.js";
import { listSolvers } from "../services/rustCli.js";
import { optimizeToolpath, saveToolpathResult } from "../services/toolpath.js";
import { HttpError, type ServerFunctionSpec } from "./types.js";

type JsonInput = Record<string, unknown>;

function validateInputConstraints(input: JsonInput): string | null {
  const angles = input.allowed_angles;
  if (
    angles !== undefined &&
    (!Array.isArray(angles) || angles.length === 0 || angles.some((angle) => !Number.isFinite(angle)))
  ) {
    return "allowed_angles must be a non-empty array of finite numbers";
  }

  const defects = input.defects;
  if (defects === undefined) return null;
  if (!Array.isArray(defects)) return "defects must be an array";
  if (defects.length === 0) return null;
  if (!Number.isFinite(input.L) || !Number.isFinite(input.W)) {
    return "Input L and W must be finite numbers when defects are specified";
  }
  for (const defect of defects) {
    if (
      !defect ||
      typeof defect !== "object" ||
      !Number.isFinite(defect.x) ||
      !Number.isFinite(defect.y) ||
      !Number.isFinite(defect.w) ||
      !Number.isFinite(defect.h) ||
      defect.x < 0 ||
      defect.y < 0 ||
      defect.w <= 0 ||
      defect.h <= 0
    ) {
      return "Each defect must have finite x/y >= 0 and finite w/h > 0";
    }
    if (defect.x + defect.w > Number(input.L) || defect.y + defect.h > Number(input.W)) {
      return "Each defect must fit within the sheet bounds [0, L] × [0, W]";
    }
  }
  return null;
}

async function prepareGenericInputs(
  inputPaths: string[],
  request: BenchJobRequest,
): Promise<{ inputPaths: string[]; tempDir?: string }> {
  const hasRequestConstraints =
    request.allowed_angles !== undefined || request.defects !== undefined;
  let tempDir: string | undefined;
  const preparedPaths: string[] = [];

  try {
    for (let index = 0; index < inputPaths.length; index += 1) {
      const inputPath = inputPaths[index];
      const parsed: unknown = JSON.parse(await fs.readFile(inputPath, "utf8"));
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        throw new Error("Input JSON must be an object");
      }
      const input: JsonInput = { ...parsed };
      if (request.allowed_angles !== undefined) input.allowed_angles = request.allowed_angles;
      if (request.defects !== undefined) input.defects = request.defects;
      const constraintError = validateInputConstraints(input);
      if (constraintError) throw new Error(constraintError);

      if (!hasRequestConstraints) {
        preparedPaths.push(inputPath);
        continue;
      }
      tempDir ??= await fs.mkdtemp(path.join(os.tmpdir(), "gltech-bench-"));
      const tempPath = path.join(tempDir, `input-${index}.json`);
      await fs.writeFile(tempPath, JSON.stringify(input), "utf8");
      preparedPaths.push(tempPath);
    }
    return { inputPaths: preparedPaths, ...(tempDir ? { tempDir } : {}) };
  } catch (error) {
    if (tempDir) await fs.rm(tempDir, { recursive: true, force: true });
    throw error;
  }
}

export const benchmarkFunctions: ServerFunctionSpec[] = [
  {
    id: "benchmark.solvers",
    group: "benchmark",
    method: "GET",
    path: "/api/solvers",
    summary: "List registered Rust solvers via `gltech_rust_check list-solvers`.",
    execute: async (_req, ctx) => {
      const solvers = await listSolvers(ctx.paths);
      return { solvers };
    },
  },
  {
    id: "benchmark.run",
    group: "benchmark",
    method: "POST",
    path: "/api/bench/run",
    summary: "Start a single-locked Rust benchmark job with optional --save-layouts.",
    rawHandler: async (req, res, ctx) => {
      const body = req.body as BenchJobRequest;
      const validationError = validateBenchRequest(body);
      if (validationError) {
        res.status(400).json({ error: validationError });
        return;
      }
      let safeInputs: string[];
      try {
        safeInputs = getRequestInputPaths(body).map((p) =>
          resolveAllowedPath(ctx.paths.repoRoot, p, ctx.paths.inputAllowedRoots, "inputPath"),
        );
      } catch (err) {
        res.status(403).json({ error: err instanceof Error ? err.message : String(err) });
        return;
      }
      if (ctx.jobLock.getActiveJobId() !== null) {
        res.status(409).json({
          error: `Benchmark job ${ctx.jobLock.getActiveJobId()} is already active`,
        });
        return;
      }
      let tempDir: string | undefined;
      let benchmarkInputPaths = safeInputs;
      if (body.profile === "generic") {
        try {
          const prepared = await prepareGenericInputs(safeInputs, body);
          benchmarkInputPaths = prepared.inputPaths;
          tempDir = prepared.tempDir;
        } catch (err) {
          res.status(400).json({ error: err instanceof Error ? err.message : String(err) });
          return;
        }
      }
      const safeBody: BenchJobRequest = {
        ...body,
        inputPath: safeInputs[0],
        ...(Array.isArray(body.inputPaths) ? { inputPaths: safeInputs } : {}),
        ...(body.toolpath?.enabled === true ? { saveLayouts: true } : {}),
      };
      try {
        const tempInputDir = tempDir;
        const job = ctx.jobLock.startBenchJob(
          safeBody,
          tempInputDir ? () => fs.rm(tempInputDir, { recursive: true, force: true }) : undefined,
          tempInputDir ? benchmarkInputPaths : undefined,
          async (snapshot) => {
            if (!snapshot.sourceId) return null;
            const catalog = await ctx.csvStore.getSnapshot();
            const inputName = path.basename(safeInputs[0]);
            const candidates = [...catalog.layoutsById.values()]
              .filter((ref) =>
                ref.sourceId === snapshot.sourceId &&
                ref.row.inputName.toLowerCase() === inputName.toLowerCase(),
              )
              .sort((a, b) => body.solvers.indexOf(a.row.solver) - body.solvers.indexOf(b.row.solver));
            const selected = candidates[0];
            if (!selected) return null;
            const [inputJson, solutionJson] = await Promise.all([
              fs.readFile(safeInputs[0], "utf8"),
              fs.readFile(selected.layoutPath, "utf8"),
            ]);
            const result = optimizeToolpath(
              inputJson,
              solutionJson,
              "official",
              body.toolpath?.home ?? [0, 0],
            );
            const saved = await saveToolpathResult(
              result,
              path.join(ctx.paths.resultsDir, "toolpath"),
              `${path.basename(selected.layoutPath, path.extname(selected.layoutPath))}-${snapshot.jobId}`,
            );
            if (!saved.outputPath) return null;
            return { outputPath: saved.outputPath, layoutId: selected.layoutId };
          },
        );
        tempDir = undefined;
        res.status(202).json({ job });
      } catch (err) {
        if (tempDir) await fs.rm(tempDir, { recursive: true, force: true });
        res.status(500).json({ error: err instanceof Error ? err.message : String(err) });
      }
    },
  },
  {
    id: "benchmark.stream",
    group: "benchmark",
    method: "GET",
    path: "/api/bench/jobs/:id/stream",
    summary: "Stream live stdout/stderr benchmark logs and completion status via SSE.",
    streaming: true,
    rawHandler: (req, res, ctx) => {
      const jobId = String(req.params.id ?? "").trim();
      const job = ctx.jobLock.getJob(jobId);
      if (!job) {
        res.status(404).json({ error: `Job not found: ${jobId}` });
        return;
      }

      res.setHeader("Content-Type", "text/event-stream");
      res.setHeader("Cache-Control", "no-cache");
      res.setHeader("Connection", "keep-alive");
      res.flushHeaders();

      const send = (eventName: string, data: unknown) => {
        res.write(`event: ${eventName}\n`);
        res.write(`data: ${JSON.stringify(data)}\n\n`);
      };

      send("snapshot", { job });
      if (job.status !== "running") {
        send("status", { job });
        res.end();
        return;
      }

      const unsubscribe = ctx.jobLock.subscribe(jobId, (evt) => {
        send(evt.type, evt);
        if (evt.type === "status" && evt.job.status !== "running") {
          unsubscribe();
          res.end();
        }
      });

      req.on("close", () => {
        unsubscribe();
      });
    },
  },
  {
    id: "benchmark.cancel",
    group: "benchmark",
    method: "POST",
    path: "/api/bench/jobs/:id/cancel",
    summary: "Cancel a running benchmark subprocess safely.",
    execute: (req, ctx) => {
      const jobId = String(req.params.id ?? "").trim();
      try {
        return { job: ctx.jobLock.cancelJob(jobId) };
      } catch (err) {
        throw new HttpError(404, err instanceof Error ? err.message : String(err));
      }
    },
  },
];
