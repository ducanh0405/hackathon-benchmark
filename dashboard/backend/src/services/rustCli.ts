import { spawn } from "node:child_process";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import type { AppPaths } from "../config/paths.js";

export interface CliResult {
  exitCode: number | null;
  stdout: string;
  stderr: string;
}

export async function checkRustBinary(paths: AppPaths): Promise<{ exists: boolean; path: string }> {
  try {
    const stat = await fs.stat(paths.rustBinaryPath);
    return { exists: stat.isFile(), path: paths.rustBinaryPath };
  } catch {
    return { exists: false, path: paths.rustBinaryPath };
  }
}

export function runCliCommand(
  paths: AppPaths,
  args: string[],
  timeoutMs = 30_000,
): Promise<CliResult> {
  return new Promise((resolve, reject) => {
    const child = spawn(paths.rustBinaryPath, args, {
      cwd: paths.repoRoot,
      windowsHide: true,
    });

    let stdout = "";
    let stderr = "";
    let settled = false;

    const timer = setTimeout(() => {
      if (!settled) {
        settled = true;
        child.kill();
        reject(new Error(`CLI timed out after ${timeoutMs} ms`));
      }
    }, timeoutMs);

    child.stdout.on("data", (chunk: Buffer) => {
      stdout += chunk.toString("utf8");
    });
    child.stderr.on("data", (chunk: Buffer) => {
      stderr += chunk.toString("utf8");
    });
    child.on("error", (err) => {
      clearTimeout(timer);
      if (!settled) {
        settled = true;
        reject(err);
      }
    });
    child.on("close", (code) => {
      clearTimeout(timer);
      if (!settled) {
        settled = true;
        resolve({ exitCode: code, stdout, stderr });
      }
    });
  });
}

export async function listSolvers(paths: AppPaths): Promise<string[]> {
  const res = await runCliCommand(paths, ["list-solvers"], 10_000);
  if (res.exitCode !== 0) {
    throw new Error(res.stderr || `list-solvers failed with exit ${res.exitCode}`);
  }
  return JSON.parse(res.stdout) as string[];
}

export async function withTempDir<T>(fn: (dir: string) => Promise<T>): Promise<T> {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), "gltech-dash-"));
  try {
    return await fn(dir);
  } finally {
    await fs.rm(dir, { recursive: true, force: true });
  }
}

export interface MaterializedPair {
  inputPath: string;
  solutionPath?: string;
}

export async function materializePayloadPair(
  dir: string,
  opts: {
    inputPath?: string;
    inputJson?: unknown;
    solutionPath?: string;
    solutionJson?: unknown;
  },
): Promise<MaterializedPair> {
  let inputPath = opts.inputPath;
  if (!inputPath) {
    if (opts.inputJson === undefined) {
      throw new Error("Either inputPath or inputJson is required");
    }
    inputPath = path.join(dir, "input.json");
    const raw = typeof opts.inputJson === "string" ? opts.inputJson : JSON.stringify(opts.inputJson);
    await fs.writeFile(inputPath, raw, "utf8");
  }

  let solutionPath = opts.solutionPath;
  if (!solutionPath && opts.solutionJson !== undefined) {
    solutionPath = path.join(dir, "solution.json");
    const raw =
      typeof opts.solutionJson === "string" ? opts.solutionJson : JSON.stringify(opts.solutionJson);
    await fs.writeFile(solutionPath, raw, "utf8");
  }

  return { inputPath, solutionPath };
}
