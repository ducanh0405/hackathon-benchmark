import fs from "node:fs";
import fsp from "node:fs/promises";
import path from "node:path";
import type { InputFileDescriptor, InputInstance } from "@gltech/shared";
import { RUN_PRESETS } from "../config/runPresets.js";
import { checkRustBinary } from "../services/rustCli.js";
import { HttpError, type ServerFunctionSpec } from "./types.js";

async function scanDataInputsRecursive(
  dir: string,
  rootDir: string,
  repoRoot: string,
  excludeDir: string,
): Promise<{ dirs: InputFileDescriptor[]; files: InputFileDescriptor[] }> {
  if (!fs.existsSync(dir)) return { dirs: [], files: [] };
  const entries = await fsp.readdir(dir, { withFileTypes: true });
  entries.sort((a, b) => a.name.localeCompare(b.name));

  const dirs: InputFileDescriptor[] = [];
  const files: InputFileDescriptor[] = [];
  let directFileCount = 0;

  for (const entry of entries) {
    const fullPath = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (path.resolve(fullPath).toLowerCase() === path.resolve(excludeDir).toLowerCase()) {
        continue;
      }
      const sub = await scanDataInputsRecursive(fullPath, rootDir, repoRoot, excludeDir);
      dirs.push(...sub.dirs);
      files.push(...sub.files);
      continue;
    }
    if (!entry.isFile() || !entry.name.toLowerCase().endsWith(".json")) continue;
    directFileCount += 1;
    const rel = path.relative(repoRoot, fullPath).replace(/\\/g, "/");
    const inTrain = rel.startsWith("data/train/");
    files.push({
      id: rel,
      name: entry.name,
      group: inTrain ? "train" : "data",
      relativePath: rel,
      fullPath,
      isDirectory: false,
    });
  }

  if (directFileCount > 0 && path.resolve(dir) !== path.resolve(rootDir)) {
    const relDir = path.relative(repoRoot, dir).replace(/\\/g, "/");
    dirs.unshift({
      id: relDir,
      name: `${relDir} (${directFileCount})`,
      group: "dir",
      relativePath: relDir,
      fullPath: dir,
      isDirectory: true,
    });
  }

  return { dirs, files };
}

export const systemFunctions: ServerFunctionSpec[] = [
  {
    id: "system.health",
    group: "system",
    method: "GET",
    path: "/api/health",
    summary: "Check Rust binary availability, active benchmark job status, and repo paths.",
    execute: async (_req, ctx) => {
      const binary = await checkRustBinary(ctx.paths);
      return {
        ok: true,
        rustBinaryExists: binary.exists,
        rustBinaryPath: binary.path,
        activeJobId: ctx.jobLock.getActiveJobId(),
        resultsDir: ctx.paths.resultsDir,
      };
    },
  },
  {
    id: "system.inputs",
    group: "system",
    method: "GET",
    path: "/api/inputs",
    summary: "List selectable input JSON files and folders dynamically from data/ and examples/.",
    execute: async (_req, ctx) => {
      const [dataScan, exampleEntries] = await Promise.all([
        scanDataInputsRecursive(
          ctx.paths.dataDir,
          ctx.paths.dataDir,
          ctx.paths.repoRoot,
          ctx.paths.inputUploadsDir,
        ),
        fs.existsSync(ctx.paths.examplesDir)
          ? fsp.readdir(ctx.paths.examplesDir, { withFileTypes: true })
          : Promise.resolve([]),
      ]);

      const examples: InputFileDescriptor[] = [];
      for (const entry of exampleEntries) {
        if (!entry.isFile() || !entry.name.toLowerCase().endsWith(".json")) continue;
        if (entry.name.toLowerCase().includes("solution")) continue;
        const fullPath = path.join(ctx.paths.examplesDir, entry.name);
        const rel = path.relative(ctx.paths.repoRoot, fullPath).replace(/\\/g, "/");
        examples.push({
          id: rel,
          name: entry.name,
          group: "examples",
          relativePath: rel,
          fullPath,
          isDirectory: false,
        });
      }
      examples.sort((a, b) => a.name.localeCompare(b.name));

      return { inputs: [...dataScan.dirs, ...dataScan.files, ...examples] };
    },
  },
  {
    id: "system.presets",
    group: "system",
    method: "GET",
    path: "/api/presets",
    summary: "Return pure run presets from backend/src/config/runPresets.ts.",
    execute: () => ({ presets: RUN_PRESETS }),
  },
  {
    id: "system.jobs",
    group: "system",
    method: "GET",
    path: "/api/bench/jobs",
    summary: "List recent and active benchmark jobs in the current server session.",
    execute: (_req, ctx) => ({
      activeJobId: ctx.jobLock.getActiveJobId(),
      jobs: ctx.jobLock.listJobs(),
    }),
  },
  {
    id: "system.uploadInput",
    group: "system",
    method: "POST",
    path: "/api/inputs/upload",
    summary: "Validate and store a problem JSON file into data/uploads/ for benchmarking.",
    execute: async (req, ctx) => {
      const fileNameRaw = typeof req.body?.fileName === "string" ? req.body.fileName.trim() : "input.json";
      const rawContent = req.body?.content;
      if (!rawContent) {
        throw new HttpError(400, "Input JSON content is required");
      }

      let parsed: InputInstance;
      let serialized: string;
      try {
        if (typeof rawContent === "string") {
          const cleanText = rawContent.replace(/^\uFEFF/, "");
          parsed = JSON.parse(cleanText) as InputInstance;
          serialized = cleanText;
        } else {
          parsed = rawContent as InputInstance;
          serialized = JSON.stringify(rawContent, null, 2);
        }
      } catch (err) {
        throw new HttpError(
          400,
          `Invalid JSON file: ${err instanceof Error ? err.message : String(err)}`,
        );
      }

      if (
        !parsed ||
        typeof parsed !== "object" ||
        !Number.isFinite(parsed.L) ||
        parsed.L <= 0 ||
        !Number.isFinite(parsed.W) ||
        parsed.W <= 0 ||
        !Array.isArray(parsed.pieces) ||
        parsed.pieces.length === 0
      ) {
        throw new HttpError(
          400,
          "Problem JSON must contain positive L, positive W, and a non-empty pieces array",
        );
      }

      const totalPieces = parsed.pieces.reduce((sum, piece) => sum + (Number(piece?.quantity) || 0), 0);
      if (totalPieces <= 0) {
        throw new HttpError(400, "Problem pieces must have positive quantities (quantity > 0)");
      }

      await fsp.mkdir(ctx.paths.inputUploadsDir, { recursive: true });
      const baseName = path
        .basename(fileNameRaw, path.extname(fileNameRaw))
        .replace(/[^a-zA-Z0-9_-]+/g, "-")
        .replace(/^-|-$/g, "")
        .slice(0, 48);
      const savedName = `${Date.now()}-${baseName || "input"}.json`;
      const inputPath = path.join(ctx.paths.inputUploadsDir, savedName);
      await fsp.writeFile(inputPath, serialized, "utf8");

      const relativePath = path.relative(ctx.paths.repoRoot, inputPath).replace(/\\/g, "/");
      return {
        inputPath,
        relativePath,
        name: path.basename(fileNameRaw) || savedName,
        sheetL: parsed.L,
        sheetW: parsed.W,
        pieceTypes: parsed.pieces.length,
        totalPieces,
      };
    },
  },
];
