import type { BenchJobRequest } from "@gltech/shared";
import { resolveAllowedPath } from "../config/paths.js";
import { getRequestInputPaths, validateBenchRequest } from "../config/runPresets.js";
import { listSolvers } from "../services/rustCli.js";
import { HttpError, type ServerFunctionSpec } from "./types.js";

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
      const safeBody: BenchJobRequest = {
        ...body,
        inputPath: safeInputs[0],
        ...(Array.isArray(body.inputPaths) ? { inputPaths: safeInputs } : {}),
      };
      if (ctx.jobLock.getActiveJobId() !== null) {
        res.status(409).json({
          error: `Benchmark job ${ctx.jobLock.getActiveJobId()} is already active`,
        });
        return;
      }
      try {
        const job = ctx.jobLock.startBenchJob(safeBody);
        res.status(202).json({ job });
      } catch (err) {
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
