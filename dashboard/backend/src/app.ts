import fs from "node:fs";
import path from "node:path";
import compression from "compression";
import cors from "cors";
import express, { type ErrorRequestHandler, type Express } from "express";
import { buildPaths, type AppPaths } from "./config/paths.js";
import { mountFunctionRegistry } from "./functions/registry.js";
import { HttpError } from "./functions/types.js";
import { CsvStore } from "./services/csvStore.js";
import { JobLockService } from "./services/jobLock.js";

export interface AppDependencies {
  app: Express;
  paths: AppPaths;
  csvStore: CsvStore;
  jobLock: JobLockService;
}

function buildAllowedOrigins(): Set<string> {
  const port = Number(process.env.PORT ?? 3001);
  const origins = new Set<string>([
    `http://127.0.0.1:${port}`,
    `http://localhost:${port}`,
    "http://127.0.0.1:5173",
    "http://localhost:5173",
  ]);
  for (const extra of (process.env.ALLOWED_ORIGINS ?? "").split(",")) {
    const trimmed = extra.trim();
    if (trimmed) origins.add(trimmed);
  }
  return origins;
}

function isAllowedOrigin(origin: string, allowedOrigins: Set<string>): boolean {
  if (allowedOrigins.has(origin)) return true;
  try {
    const parsed = new URL(origin);
    const isLoopback = parsed.hostname === "127.0.0.1" || parsed.hostname === "localhost";
    const validPort =
      parsed.port === "" || (/^\d+$/.test(parsed.port) && Number(parsed.port) >= 1 && Number(parsed.port) <= 65535);
    return parsed.protocol === "http:" && isLoopback && validPort && parsed.origin === origin;
  } catch {
    return false;
  }
}

export function createApp(repoRoot?: string): AppDependencies {
  const paths = buildPaths(repoRoot);
  const csvStore = new CsvStore(paths);
  const jobLock = new JobLockService(paths, csvStore);
  const allowedOrigins = buildAllowedOrigins();

  const app = express();
  app.use(
    cors({
      origin(origin, callback) {
        if (!origin || isAllowedOrigin(origin, allowedOrigins)) {
          callback(null, true);
        } else {
          callback(new HttpError(403, `Origin not allowed: ${origin}`));
        }
      },
    }),
  );
  app.use(
    compression({
      threshold: 1024,
      filter: (req, res) => {
        if (req.path.endsWith("/stream")) return false;
        const ct = String(res.getHeader("Content-Type") ?? "");
        if (ct.includes("text/event-stream")) return false;
        return compression.filter(req, res);
      },
    }),
  );
  app.use(express.json({ limit: "25mb" }));

  mountFunctionRegistry(app, { paths, csvStore, jobLock });

  if (fs.existsSync(paths.frontendDistDir)) {
    app.use(
      express.static(paths.frontendDistDir, {
        etag: true,
        lastModified: true,
        setHeaders: (res, filePath) => {
          const relPath = path.relative(paths.frontendDistDir, filePath).replace(/\\/g, "/");
          if (filePath.endsWith(".html")) {
            res.setHeader("Cache-Control", "no-cache");
          } else if (relPath.startsWith("assets/")) {
            res.setHeader("Cache-Control", "public, max-age=31536000, immutable");
          } else {
            res.setHeader("Cache-Control", "public, max-age=3600");
          }
        },
      }),
    );
    app.get(/^\/(?!api\/).*/, (_req, res) => {
      res.setHeader("Cache-Control", "no-cache");
      res.sendFile(path.join(paths.frontendDistDir, "index.html"));
    });
  }

  const errorHandler: ErrorRequestHandler = (err, _req, res, _next) => {
    if (err instanceof HttpError) {
      res.status(err.statusCode).json({ error: err.message });
      return;
    }
    res.status(500).json({ error: err instanceof Error ? err.message : String(err) });
  };
  app.use(errorHandler);

  return { app, paths, csvStore, jobLock };
}
