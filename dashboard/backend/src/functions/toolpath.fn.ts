import fs from "node:fs/promises";
import { constants } from "node:fs";
import path from "node:path";
import { optimizeToolpath, saveToolpathResult } from "../services/toolpath.js";
import { isSubpath } from "../config/paths.js";
import { HttpError, type ServerFunctionSpec } from "./types.js";

export const toolpathFunctions: ServerFunctionSpec[] = [
  {
    id: "toolpath.getSaved",
    group: "toolpath",
    method: "GET",
    path: "/api/toolpath/files/:filename",
    summary: "Load a saved toolpath JSON by its generated filename.",
    execute: async (req, ctx) => {
      const filename = String(req.params.filename ?? "");
      if (filename !== path.basename(filename) || !filename.endsWith(".toolpath.json")) {
        throw new HttpError(400, "A generated .toolpath.json filename is required");
      }
      const directory = path.resolve(ctx.paths.resultsDir, "toolpath");
      const filePath = path.resolve(directory, filename);
      if (!isSubpath(directory, filePath)) throw new HttpError(403, "Access denied to toolpath file");
      let handle: Awaited<ReturnType<typeof fs.open>>;
      try {
        handle = await fs.open(filePath, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0));
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code === "ENOENT") {
          throw new HttpError(404, `Saved toolpath file not found: ${filename}`);
        }
        if ((error as NodeJS.ErrnoException).code === "ELOOP") {
          throw new HttpError(403, "Saved toolpath must not be a symbolic link");
        }
        throw error;
      }
      try {
        const openedStat = await handle.stat();
        const realPath = await fs.realpath(filePath);
        const currentStat = await fs.lstat(filePath);
        if (
          !openedStat.isFile() || currentStat.isSymbolicLink() ||
          openedStat.dev !== currentStat.dev || openedStat.ino !== currentStat.ino ||
          !isSubpath(directory, realPath)
        ) {
          throw new HttpError(403, "Access denied to toolpath file");
        }
        return JSON.parse(await handle.readFile("utf8"));
      } catch (error) {
        if (error instanceof HttpError) throw error;
        throw new HttpError(400, `Invalid saved toolpath JSON: ${error instanceof Error ? error.message : String(error)}`);
      } finally {
        await handle.close();
      }
    },
  },
  {
    id: "toolpath.optimize",
    group: "toolpath",
    method: "POST",
    path: "/api/toolpath/optimize",
    summary: "Compare original, nearest-neighbor, and 2-opt CNC rapid-move routes.",
    execute: async (req, ctx) => {
      const body = req.body as Record<string, unknown> | null;
      if (!body || typeof body !== "object") {
        throw new HttpError(400, "Request body must contain inputJson, solutionJson, and format");
      }
      if (body.format !== "official" && body.format !== "internal") {
        throw new HttpError(400, "format must be 'official' or 'internal'");
      }
      if (body.inputJson === undefined || body.solutionJson === undefined) {
        throw new HttpError(400, "Both inputJson and solutionJson are required");
      }
      if (body.save !== undefined && typeof body.save !== "boolean") {
        throw new HttpError(400, "save must be a boolean");
      }
      let home: [number, number] = [0, 0];
      if (body.home !== undefined) {
        if (!Array.isArray(body.home) || body.home.length !== 2 || !body.home.every(Number.isFinite)) {
          throw new HttpError(400, "home must be [x, y] with finite coordinates");
        }
        home = [body.home[0] as number, body.home[1] as number];
      }
      try {
        let result = optimizeToolpath(body.inputJson, body.solutionJson, body.format, home);
        if (body.save !== false) {
          let layoutName = "toolpath";
          try {
            const input = typeof body.inputJson === "string" ? JSON.parse(body.inputJson) : body.inputJson;
            if (input && typeof input === "object" && typeof input.name === "string") layoutName = input.name;
          } catch { /* optimizeToolpath reports malformed input below. */ }
          result = await saveToolpathResult(result, path.join(ctx.paths.resultsDir, "toolpath"), layoutName);
        }
        return result;
      } catch (error) {
        throw new HttpError(400, error instanceof Error ? error.message : String(error));
      }
    },
  },
];
