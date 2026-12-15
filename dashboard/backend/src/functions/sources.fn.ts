import fs from "node:fs/promises";
import path from "node:path";
import type { RunsResponse, SourceDescriptor } from "@gltech/shared";
import multer from "multer";
import { resolveAllowedPath } from "../config/paths.js";
import { computeRanking, TIE_TOLERANCE_MM2 } from "../services/csvStore.js";
import { HttpError, type ServerFunctionSpec } from "./types.js";

const upload = multer({
  storage: multer.memoryStorage(),
  limits: { fileSize: 20 * 1024 * 1024 },
});

export const sourceFunctions: ServerFunctionSpec[] = [
  {
    id: "sources.list",
    group: "sources",
    method: "GET",
    path: "/api/sources",
    summary: "List all discovered CSV, batch, uploaded, and mounted result sources.",
    execute: async (_req, ctx): Promise<{ sources: SourceDescriptor[] }> => {
      const snap = await ctx.csvStore.getSnapshot();
      return { sources: snap.sources };
    },
  },
  {
    id: "sources.runs",
    group: "sources",
    method: "GET",
    path: "/api/runs",
    summary: "Query benchmark rows filtered by sourceId, solver, status, or search text, with f64 tie ranking.",
    execute: async (req, ctx): Promise<RunsResponse> => {
      const snap = await ctx.csvStore.getSnapshot();
      const rawSource = typeof req.query.source === "string" ? req.query.source.trim() : "";
      let sourceId = rawSource;
      if (rawSource === "auto" && snap.sources.length > 0) {
        const primary = [...snap.sources].sort(
          (a, b) => b.runCount - a.runCount || b.updatedAt.localeCompare(a.updatedAt),
        )[0];
        sourceId = primary?.id ?? "";
      } else if (rawSource === "auto") {
        sourceId = "";
      }
      const solver = typeof req.query.solver === "string" ? req.query.solver.trim() : "";
      const status = typeof req.query.status === "string" ? req.query.status.trim() : "";
      const search = typeof req.query.q === "string" ? req.query.q.trim().toLowerCase() : "";

      const rows = snap.rows.filter((row) => {
        if (sourceId && row.sourceId !== sourceId) return false;
        if (solver && row.solver !== solver) return false;
        if (status && row.status !== status) return false;
        if (search) {
          const hay = `${row.inputName} ${row.solver} ${row.sourceLabel} ${row.runLabel ?? ""}`.toLowerCase();
          if (!hay.includes(search)) return false;
        }
        return true;
      });

      const rankingSourceRows = snap.rows.filter((row) => (sourceId ? row.sourceId === sourceId : true));
      return {
        sources: snap.sources,
        rows,
        ranking: computeRanking(rankingSourceRows, TIE_TOLERANCE_MM2),
        ...(rawSource === "auto" ? { selectedSourceId: sourceId } : {}),
        parityVerified: false,
        tieToleranceMm2: TIE_TOLERANCE_MM2,
      };
    },
  },
  {
    id: "sources.refresh",
    group: "sources",
    method: "POST",
    path: "/api/refresh",
    summary: "Invalidate the in-memory CSV cache and rescan results directories.",
    execute: async (_req, ctx) => {
      ctx.csvStore.invalidate();
      const snap = await ctx.csvStore.getSnapshot(true);
      return { sources: snap.sources, totalRuns: snap.rows.length };
    },
  },
  {
    id: "sources.mount",
    group: "sources",
    method: "POST",
    path: "/api/sources/mount",
    summary: "Mount an external results directory read-only into the workspace view.",
    execute: async (req, ctx) => {
      const dirPath = typeof req.body?.path === "string" ? req.body.path.trim() : "";
      if (!dirPath) {
        throw new HttpError(400, "path is required");
      }
      let safeDir: string;
      try {
        safeDir = resolveAllowedPath(
          ctx.paths.repoRoot,
          dirPath,
          ctx.paths.mountAllowedRoots,
          "mount path",
        );
      } catch (err) {
        throw new HttpError(403, err instanceof Error ? err.message : String(err));
      }
      try {
        ctx.csvStore.mountReadOnlyDir(safeDir);
      } catch (err) {
        throw new HttpError(400, err instanceof Error ? err.message : String(err));
      }
      const snap = await ctx.csvStore.getSnapshot(true);
      return { sources: snap.sources, totalRuns: snap.rows.length };
    },
  },
  {
    id: "sources.uploadCsv",
    group: "sources",
    method: "POST",
    path: "/api/sources/upload",
    summary: "Upload a benchmark CSV file into results/uploads and refresh index.",
    rawHandler: (req, res, ctx) => {
      upload.single("file")(req, res, async (err) => {
        if (err) {
          res.status(400).json({ error: err.message });
          return;
        }
        try {
          let filename = "uploaded.csv";
          let content = "";
          if (req.file) {
            filename = req.file.originalname || filename;
            content = req.file.buffer.toString("utf8");
          } else if (typeof req.body?.content === "string") {
            filename = typeof req.body?.filename === "string" ? req.body.filename : filename;
            content = req.body.content;
          } else {
            res.status(400).json({ error: "Provide multipart file or JSON { filename, content }" });
            return;
          }

          const safeName = path.basename(filename).replace(/[^a-zA-Z0-9._-]+/g, "_");
          const stamped = `${Date.now()}-${safeName.endsWith(".csv") ? safeName : `${safeName}.csv`}`;
          await fs.mkdir(ctx.paths.uploadsDir, { recursive: true });
          const dest = path.join(ctx.paths.uploadsDir, stamped);
          await fs.writeFile(dest, content, "utf8");

          ctx.csvStore.invalidate();
          const snap = await ctx.csvStore.getSnapshot(true);
          const created = snap.sources.find(
            (s) => path.resolve(s.path).toLowerCase() === path.resolve(dest).toLowerCase(),
          );
          res.status(201).json({ source: created ?? null, sources: snap.sources });
        } catch (saveErr) {
          res.status(500).json({ error: saveErr instanceof Error ? saveErr.message : String(saveErr) });
        }
      });
    },
  },
];
