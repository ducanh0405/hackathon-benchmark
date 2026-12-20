import fs from "node:fs";
import fsp from "node:fs/promises";
import path from "node:path";
import type { InputInstance, InternalSolution, OfficialSolution } from "@gltech/shared";
import { isSubpath } from "../config/paths.js";
import { inspectLayoutData } from "../services/geometry.js";
import { HttpError, type ServerFunctionSpec } from "./types.js";

function findFallbackInputPath(
  inputName: string,
  paths: { dataDir: string; examplesDir: string; trainDir: string; inputUploadsDir: string },
): string | null {
  const candidates = [
    path.join(paths.dataDir, inputName),
    path.join(paths.trainDir, inputName),
    path.join(paths.examplesDir, inputName),
    path.join(paths.inputUploadsDir, inputName),
  ];
  for (const c of candidates) {
    if (fs.existsSync(c)) return c;
  }
  return null;
}

export const layoutFunctions: ServerFunctionSpec[] = [
  {
    id: "layouts.getById",
    group: "layouts",
    method: "GET",
    path: "/api/layouts/:id",
    summary: "Lazy-load a saved official or incumbent layout JSON paired with its input geometry.",
    execute: async (req, ctx) => {
      const id = String(req.params.id ?? "").trim();
      if (!id) throw new HttpError(400, "layout id is required");

      const snap = await ctx.csvStore.getSnapshot();
      const ref = snap.layoutsById.get(id);
      if (!ref) {
        throw new HttpError(404, `Layout not found: ${id}`);
      }
      const allowedRoots = [ctx.paths.repoRoot, ...ctx.paths.mountAllowedRoots];
      if (!allowedRoots.some((root) => isSubpath(root, ref.layoutPath))) {
        throw new HttpError(403, "Access denied: layout path is outside allowed workspace roots");
      }
      if (!fs.existsSync(ref.layoutPath)) {
        throw new HttpError(404, `Layout file missing on disk: ${ref.layoutPath}`);
      }

      let inputPath = ref.inputPath;
      if (!fs.existsSync(inputPath)) {
        const fallback = findFallbackInputPath(path.basename(ref.inputPath), ctx.paths);
        if (!fallback) {
          throw new HttpError(404, `Input file not found for layout: ${ref.inputPath}`);
        }
        inputPath = fallback;
      }
      if (!allowedRoots.some((root) => isSubpath(root, inputPath))) {
        throw new HttpError(403, "Access denied: input path is outside allowed workspace roots");
      }

      const [inputRaw, solutionRaw] = await Promise.all([
        fsp.readFile(inputPath, "utf8"),
        fsp.readFile(ref.layoutPath, "utf8"),
      ]);
      const instance = JSON.parse(inputRaw.replace(/^\uFEFF/, "")) as InputInstance;
      const solution = JSON.parse(solutionRaw.replace(/^\uFEFF/, "")) as
        | OfficialSolution
        | InternalSolution;

      return {
        ...inspectLayoutData(instance, solution, {
          id,
          label: `${ref.row.inputName} · ${ref.row.solver}`,
        }),
        toolpathSource: {
          inputJson: inputRaw.replace(/^\uFEFF/, ""),
          solutionJson: solutionRaw.replace(/^\uFEFF/, ""),
        },
      };
    },
  },
  {
    id: "layouts.inspect",
    group: "layouts",
    method: "POST",
    path: "/api/layouts/inspect",
    summary: "Inspect uploaded or inline input + solution JSON (official or internal) for 2D rendering.",
    execute: async (req) => {
      const rawInput = req.body?.inputJson ?? req.body?.input;
      const rawSolution = req.body?.solutionJson ?? req.body?.solution;
      if (!rawInput || !rawSolution) {
        throw new HttpError(400, "Both input and solution JSON payloads are required");
      }

      let instance: InputInstance;
      let solution: OfficialSolution | InternalSolution;
      try {
        instance = (typeof rawInput === "string" ? JSON.parse(rawInput) : rawInput) as InputInstance;
        solution = (typeof rawSolution === "string"
          ? JSON.parse(rawSolution)
          : rawSolution) as OfficialSolution | InternalSolution;
      } catch (err) {
        throw new HttpError(
          400,
          `Invalid JSON payload: ${err instanceof Error ? err.message : String(err)}`,
        );
      }

      const label = typeof req.body?.label === "string" ? req.body.label : "Ad-hoc Upload";
      try {
        return {
          ...inspectLayoutData(instance, solution, { label }),
          toolpathSource: {
            inputJson: typeof rawInput === "string" ? rawInput : JSON.stringify(rawInput),
            solutionJson: typeof rawSolution === "string" ? rawSolution : JSON.stringify(rawSolution),
          },
        };
      } catch (err) {
        throw new HttpError(
          400,
          `Invalid layout payload: ${err instanceof Error ? err.message : String(err)}`,
        );
      }
    },
  },
  {
    id: "layouts.downloadRaw",
    group: "layouts",
    method: "GET",
    path: "/api/layouts/:id/raw",
    summary: "Download the raw layout JSON file for a saved benchmark run.",
    rawHandler: async (req, res, ctx) => {
      const id = String(req.params.id ?? "").trim();
      if (!id) {
        res.status(400).json({ error: "layout id is required" });
        return;
      }
      const snap = await ctx.csvStore.getSnapshot();
      const ref = snap.layoutsById.get(id);
      if (!ref || !fs.existsSync(ref.layoutPath)) {
        res.status(404).json({ error: `Layout file not found: ${id}` });
        return;
      }
      const allowedRoots = [ctx.paths.repoRoot, ...ctx.paths.mountAllowedRoots];
      if (!allowedRoots.some((root) => isSubpath(root, ref.layoutPath))) {
        res.status(403).json({ error: "Access denied: layout path is outside allowed workspace roots" });
        return;
      }
      const safeInput = ref.row.inputName.replace(/\.json$/i, "").replace(/[^a-zA-Z0-9_-]+/g, "-");
      const safeSolver = ref.row.solver.replace(/[^a-zA-Z0-9_-]+/g, "-");
      const filename = `${safeInput}-${safeSolver}-layout.json`;
      const raw = await fsp.readFile(ref.layoutPath, "utf8");
      res.setHeader("Content-Type", "application/json; charset=utf-8");
      res.setHeader("Content-Disposition", `attachment; filename="${filename}"`);
      res.status(200).send(raw);
    },
  },
];
