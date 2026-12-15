import { spawn, type ChildProcess } from "node:child_process";
import crypto from "node:crypto";
import { EventEmitter } from "node:events";
import path from "node:path";
import { StringDecoder } from "node:string_decoder";
import type { BenchJobRequest, BenchJobSnapshot } from "@gltech/shared";
import type { AppPaths } from "../config/paths.js";
import { buildBenchArgs, getRequestInputPaths } from "../config/runPresets.js";
import type { CsvStore } from "./csvStore.js";

export type JobEvent =
  | { type: "log"; line: string; replaceIndex: number | null }
  | { type: "status"; job: BenchJobSnapshot };

const MAX_LOG_LINES = 1000;
const MAX_RETAINED_JOBS = 50;

export class JobLockService {
  private activeChild: ChildProcess | null = null;
  private activeJobId: string | null = null;
  private jobs = new Map<string, BenchJobSnapshot>();
  private emitters = new Map<string, EventEmitter>();

  constructor(
    private readonly paths: AppPaths,
    private readonly csvStore: CsvStore,
  ) {}

  getActiveJobId(): string | null {
    return this.activeJobId;
  }

  getJob(jobId: string): BenchJobSnapshot | null {
    return this.jobs.get(jobId) ?? null;
  }

  listJobs(): BenchJobSnapshot[] {
    return Array.from(this.jobs.values()).sort((a, b) =>
      b.startedAt.localeCompare(a.startedAt),
    );
  }

  subscribe(jobId: string, listener: (event: JobEvent) => void): () => void {
    const job = this.jobs.get(jobId);
    if (!job || job.status !== "running") {
      return () => {};
    }
    let emitter = this.emitters.get(jobId);
    if (!emitter) {
      emitter = new EventEmitter();
      this.emitters.set(jobId, emitter);
    }
    emitter.on("event", listener);
    return () => {
      emitter?.off("event", listener);
      if (emitter && emitter.listenerCount("event") === 0 && this.jobs.get(jobId)?.status !== "running") {
        this.emitters.delete(jobId);
      }
    };
  }

  private pruneOldJobs(): void {
    if (this.jobs.size < MAX_RETAINED_JOBS) return;
    for (const [id, job] of this.jobs.entries()) {
      if (job.status !== "running" && id !== this.activeJobId) {
        this.jobs.delete(id);
        this.emitters.delete(id);
      }
      if (this.jobs.size < MAX_RETAINED_JOBS) break;
    }
  }

  startBenchJob(req: BenchJobRequest): BenchJobSnapshot {
    if (this.activeJobId !== null) {
      throw new Error(`Another benchmark job is already running (${this.activeJobId})`);
    }

    const jobId = `job-${Date.now()}-${crypto.randomBytes(3).toString("hex")}`;
    const inputPaths = getRequestInputPaths(req);
    const primaryPath = inputPaths[0] ?? req.inputPath;
    const rawBase = path
      .basename(primaryPath, path.extname(primaryPath))
      .replace(/^\d{10,}-/, "");
    const safeInputBase = rawBase
      .replace(/[^a-zA-Z0-9_-]+/g, "-")
      .replace(/^-|-$/g, "")
      .slice(0, 40);
    const safeLabel = (req.runLabel ?? "")
      .replace(/[^a-zA-Z0-9_-]+/g, "-")
      .replace(/^-|-$/g, "")
      .slice(0, 40);
    const now = new Date();
    const pad = (n: number) => String(n).padStart(2, "0");
    const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
    const basePart =
      inputPaths.length > 1
        ? safeLabel || `batch-${inputPaths.length}sets`
        : safeInputBase || "bench";
    const csvName = `${basePart}-${stamp}.csv`;
    const outputCsv = path.join(this.paths.resultsDir, csvName);
    const layoutsDir = `${outputCsv}.layouts`;
    const args = buildBenchArgs(req, outputCsv);

    const snapshot: BenchJobSnapshot = {
      jobId,
      status: "running",
      startedAt: now.toISOString(),
      finishedAt: null,
      outputCsv,
      layoutsDir,
      sourceId: null,
      request: req,
      logs: [`> gltech_rust_check.exe ${args.join(" ")}`],
      exitCode: null,
      error: null,
    };

    this.pruneOldJobs();
    this.jobs.set(jobId, snapshot);
    this.activeJobId = jobId;

    const emitter = new EventEmitter();
    this.emitters.set(jobId, emitter);

    const child = spawn(this.paths.rustBinaryPath, args, {
      cwd: this.paths.repoRoot,
      windowsHide: true,
    });
    this.activeChild = child;

    const pushLine = (rawLine: string) => {
      const line = rawLine.trimEnd();
      if (!line) return;
      let replaceIndex: number | null = null;
      for (let idx = snapshot.logs.length - 1; idx >= 0; idx--) {
        const candidate = snapshot.logs[idx];
        if (
          candidate.endsWith(" ...") &&
          line.startsWith(candidate) &&
          line.length > candidate.length
        ) {
          snapshot.logs[idx] = line;
          replaceIndex = idx;
          break;
        }
      }
      if (replaceIndex === null) {
        snapshot.logs.push(line);
        if (snapshot.logs.length > MAX_LOG_LINES) {
          snapshot.logs.shift();
        }
      }
      emitter.emit("event", { type: "log", line, replaceIndex } satisfies JobEvent);
    };

    const createLineStream = () => {
      const decoder = new StringDecoder("utf8");
      let buffered = "";
      return {
        push(chunk: Buffer) {
          buffered += decoder.write(chunk);
          const parts = buffered.split(/\r?\n/);
          buffered = parts.pop() ?? "";
          for (const part of parts) {
            pushLine(part);
          }
        },
        flush() {
          const remaining = buffered + decoder.end();
          buffered = "";
          if (remaining.length > 0) {
            pushLine(remaining);
          }
        },
      };
    };

    const stdoutStream = createLineStream();
    const stderrStream = createLineStream();

    child.stdout.on("data", (chunk: Buffer) => stdoutStream.push(chunk));
    child.stderr.on("data", (chunk: Buffer) => stderrStream.push(chunk));

    child.on("error", (err) => {
      stdoutStream.flush();
      stderrStream.flush();
      snapshot.status = "failed";
      snapshot.error = err.message;
      snapshot.finishedAt = new Date().toISOString();
      this.activeChild = null;
      this.activeJobId = null;
      emitter.emit("event", { type: "status", job: snapshot } satisfies JobEvent);
      this.emitters.delete(jobId);
    });

    child.on("close", async (code) => {
      stdoutStream.flush();
      stderrStream.flush();
      snapshot.exitCode = code;
      snapshot.finishedAt = new Date().toISOString();
      this.activeChild = null;
      this.activeJobId = null;

      this.csvStore.invalidate();
      try {
        const snap = await this.csvStore.getSnapshot(true);
        const found = snap.sources.find(
          (s) => path.resolve(s.path).toLowerCase() === path.resolve(outputCsv).toLowerCase(),
        );
        snapshot.sourceId = found?.id ?? null;
      } catch {
        // Ignore refresh error here; UI can still refresh manually.
      }

      if (snapshot.status === "running") {
        if (code === 0) {
          snapshot.status = "completed";
        } else if (code === 1 && snapshot.sourceId !== null) {
          snapshot.status = "completed";
          snapshot.error =
            "Partial batch warning: one or more solver runs timed out or failed (exit code 1). Saved results are available.";
        } else {
          snapshot.status = "failed";
          snapshot.error = `Benchmark exited with code ${code}`;
        }
      }

      emitter.emit("event", { type: "status", job: snapshot } satisfies JobEvent);
      this.emitters.delete(jobId);
    });

    return snapshot;
  }

  cancelJob(jobId: string): BenchJobSnapshot {
    const snapshot = this.jobs.get(jobId);
    if (!snapshot) {
      throw new Error(`Job not found: ${jobId}`);
    }
    if (this.activeJobId === jobId && this.activeChild) {
      snapshot.status = "cancelled";
      snapshot.error = "Cancelled by user";
      this.activeChild.kill();
    }
    return snapshot;
  }
}
