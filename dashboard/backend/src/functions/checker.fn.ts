import { resolveAllowedPath } from "../config/paths.js";
import { materializePayloadPair, runCliCommand, withTempDir } from "../services/rustCli.js";
import { HttpError, type ServerFunctionSpec } from "./types.js";

function sanitizeOptionalPaths(
  rawInputPath: unknown,
  rawSolutionPath: unknown,
  repoRoot: string,
  allowedRoots: string[],
): { inputPath?: string; solutionPath?: string } {
  try {
    const inputPath =
      typeof rawInputPath === "string" && rawInputPath.trim().length > 0
        ? resolveAllowedPath(repoRoot, rawInputPath, allowedRoots, "inputPath")
        : undefined;
    const solutionPath =
      typeof rawSolutionPath === "string" && rawSolutionPath.trim().length > 0
        ? resolveAllowedPath(repoRoot, rawSolutionPath, allowedRoots, "solutionPath")
        : undefined;
    return { inputPath, solutionPath };
  } catch (err) {
    throw new HttpError(403, err instanceof Error ? err.message : String(err));
  }
}

function tryParseJson(raw: string): unknown {
  try {
    return JSON.parse(raw);
  } catch {
    return { raw };
  }
}

function buildLayoutArgs(
  subcommand: "validate" | "evaluate",
  inputPath: string,
  solutionPath: string,
  body: Record<string, unknown>,
): string[] {
  const profile = body.profile === "contest" ? "contest" : "generic";
  const format = body.format === "official" ? "official" : "internal";
  const scoringMode = body.scoringMode === "drop-invalid" ? "drop-invalid" : "strict";

  const args = [
    subcommand,
    "--profile",
    profile,
    "--format",
    format,
    "--input",
    inputPath,
    "--solution",
    solutionPath,
  ];
  if (subcommand === "evaluate") {
    args.push("--scoring-mode", scoringMode);
  }
  return args;
}

export const checkerFunctions: ServerFunctionSpec[] = [
  {
    id: "checker.validate",
    group: "checker",
    method: "POST",
    path: "/api/validate",
    summary: "Run Rust `gltech_rust_check validate` on input + solution payloads.",
    execute: async (req, ctx) => {
      const body = (req.body ?? {}) as Record<string, unknown>;
      const allowedRoots = [...ctx.paths.inputAllowedRoots, ...ctx.paths.mountAllowedRoots];
      const safePaths = sanitizeOptionalPaths(
        body.inputPath,
        body.solutionPath,
        ctx.paths.repoRoot,
        allowedRoots,
      );
      return withTempDir(async (dir) => {
        const pair = await materializePayloadPair(dir, {
          inputPath: safePaths.inputPath,
          inputJson: body.inputJson,
          solutionPath: safePaths.solutionPath,
          solutionJson: body.solutionJson,
        }).catch((err) => {
          throw new HttpError(400, err instanceof Error ? err.message : String(err));
        });
        if (!pair.solutionPath) {
          throw new HttpError(400, "solutionPath or solutionJson is required");
        }
        const args = buildLayoutArgs("validate", pair.inputPath, pair.solutionPath, body);
        const res = await runCliCommand(ctx.paths, args);
        return {
          exitCode: res.exitCode,
          report: tryParseJson(res.stdout),
          stderr: res.stderr || null,
        };
      });
    },
  },
  {
    id: "checker.evaluate",
    group: "checker",
    method: "POST",
    path: "/api/evaluate",
    summary: "Run Rust `gltech_rust_check evaluate` supporting strict and drop-invalid scoring.",
    execute: async (req, ctx) => {
      const body = (req.body ?? {}) as Record<string, unknown>;
      const allowedRoots = [...ctx.paths.inputAllowedRoots, ...ctx.paths.mountAllowedRoots];
      const safePaths = sanitizeOptionalPaths(
        body.inputPath,
        body.solutionPath,
        ctx.paths.repoRoot,
        allowedRoots,
      );
      return withTempDir(async (dir) => {
        const pair = await materializePayloadPair(dir, {
          inputPath: safePaths.inputPath,
          inputJson: body.inputJson,
          solutionPath: safePaths.solutionPath,
          solutionJson: body.solutionJson,
        }).catch((err) => {
          throw new HttpError(400, err instanceof Error ? err.message : String(err));
        });
        if (!pair.solutionPath) {
          throw new HttpError(400, "solutionPath or solutionJson is required");
        }
        const args = buildLayoutArgs("evaluate", pair.inputPath, pair.solutionPath, body);
        const res = await runCliCommand(ctx.paths, args);
        return {
          exitCode: res.exitCode,
          report: tryParseJson(res.stdout),
          stderr: res.stderr || null,
        };
      });
    },
  },
  {
    id: "checker.normalize",
    group: "checker",
    method: "POST",
    path: "/api/normalize",
    summary: "Validate and normalize an input JSON via Rust `gltech_rust_check normalize`.",
    execute: async (req, ctx) => {
      const body = (req.body ?? {}) as Record<string, unknown>;
      const profile = body.profile === "contest" ? "contest" : "generic";
      const safePaths = sanitizeOptionalPaths(
        body.inputPath,
        undefined,
        ctx.paths.repoRoot,
        [...ctx.paths.inputAllowedRoots, ...ctx.paths.mountAllowedRoots],
      );
      return withTempDir(async (dir) => {
        const pair = await materializePayloadPair(dir, {
          inputPath: safePaths.inputPath,
          inputJson: body.inputJson,
        }).catch((err) => {
          throw new HttpError(400, err instanceof Error ? err.message : String(err));
        });
        const res = await runCliCommand(ctx.paths, [
          "normalize",
          "--profile",
          profile,
          pair.inputPath,
        ]);
        return {
          exitCode: res.exitCode,
          normalized: res.exitCode === 0 ? tryParseJson(res.stdout) : null,
          error: res.exitCode === 0 ? null : res.stderr.trim() || "normalize failed",
        };
      });
    },
  },
  {
    id: "checker.exportOfficial",
    group: "checker",
    method: "POST",
    path: "/api/export-official",
    summary: "Convert internal solution to round-trip verified official contest JSON.",
    execute: async (req, ctx) => {
      const body = (req.body ?? {}) as Record<string, unknown>;
      const allowedRoots = [...ctx.paths.inputAllowedRoots, ...ctx.paths.mountAllowedRoots];
      const safePaths = sanitizeOptionalPaths(
        body.inputPath,
        body.solutionPath,
        ctx.paths.repoRoot,
        allowedRoots,
      );
      return withTempDir(async (dir) => {
        const pair = await materializePayloadPair(dir, {
          inputPath: safePaths.inputPath,
          inputJson: body.inputJson,
          solutionPath: safePaths.solutionPath,
          solutionJson: body.solutionJson,
        }).catch((err) => {
          throw new HttpError(400, err instanceof Error ? err.message : String(err));
        });
        if (!pair.solutionPath) {
          throw new HttpError(400, "solutionPath or solutionJson is required");
        }
        const res = await runCliCommand(ctx.paths, [
          "export-official",
          "--input",
          pair.inputPath,
          "--solution",
          pair.solutionPath,
        ]);
        if (res.exitCode !== 0) {
          throw new HttpError(400, res.stderr.trim() || "export-official validation failed");
        }
        return {
          exitCode: 0,
          officialJson: tryParseJson(res.stdout),
          rawText: res.stdout,
        };
      });
    },
  },
];
