import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export interface AppPaths {
  repoRoot: string;
  dashboardRoot: string;
  resultsDir: string;
  uploadsDir: string;
  dataDir: string;
  inputUploadsDir: string;
  examplesDir: string;
  trainDir: string;
  rustBinaryPath: string;
  frontendDistDir: string;
  designMdPath: string;
  extraResultsDirs: string[];
  inputAllowedRoots: string[];
  mountAllowedRoots: string[];
}

export function resolveDefaultRepoRoot(): string {
  const here = path.dirname(fileURLToPath(import.meta.url));
  // dashboard/backend/src/config -> up 4 levels to HKT-Benchmark-perfomance
  const candidate = path.resolve(here, "..", "..", "..", "..");
  if (fs.existsSync(path.join(candidate, "Cargo.toml"))) {
    return candidate;
  }
  return path.resolve(process.cwd());
}

function splitEnvDirs(raw: string | undefined): string[] {
  return (raw ?? "")
    .split(path.delimiter)
    .map((entry) => entry.trim())
    .filter((entry) => entry.length > 0 && fs.existsSync(entry));
}

export function buildPaths(repoRoot = resolveDefaultRepoRoot()): AppPaths {
  const dashboardRoot = path.join(repoRoot, "dashboard");
  const resultsDir = path.join(repoRoot, "results");
  const dataDir = path.join(repoRoot, "data");
  const examplesDir = path.join(repoRoot, "examples");
  const extraResultsDirs = splitEnvDirs(process.env.EXTRA_RESULTS_DIRS);
  const envMountRoots = splitEnvDirs(process.env.MOUNT_ALLOWED_ROOTS);
  const binaryName = process.platform === "win32" ? "gltech_rust_check.exe" : "gltech_rust_check";

  const siblingPhucResults = path.resolve(repoRoot, "..", "phuc", "results");
  const inputAllowedRoots = [dataDir, examplesDir, resultsDir, ...extraResultsDirs];
  const mountAllowedRoots = [
    resultsDir,
    ...extraResultsDirs,
    ...envMountRoots,
    ...(fs.existsSync(siblingPhucResults) ? [siblingPhucResults] : []),
  ];

  return {
    repoRoot,
    dashboardRoot,
    resultsDir,
    uploadsDir: path.join(resultsDir, "uploads"),
    dataDir,
    inputUploadsDir: path.join(repoRoot, "data", "uploads"),
    examplesDir,
    trainDir: path.join(repoRoot, "data", "train"),
    rustBinaryPath: path.join(repoRoot, "target", "release", binaryName),
    frontendDistDir: path.join(dashboardRoot, "frontend", "dist"),
    designMdPath: path.join(dashboardRoot, "DESIGN.md"),
    extraResultsDirs,
    inputAllowedRoots,
    mountAllowedRoots,
  };
}

function normalizeForCompare(targetPath: string): string {
  let resolved = path.resolve(targetPath);
  try {
    resolved = fs.realpathSync.native(resolved);
  } catch {
    // Target may not exist yet; resolve nearest existing parent for symlink safety.
    const parent = path.dirname(resolved);
    if (parent !== resolved && fs.existsSync(parent)) {
      try {
        resolved = path.join(fs.realpathSync.native(parent), path.basename(resolved));
      } catch {
        // Keep path.resolve fallback.
      }
    }
  }
  return process.platform === "win32" ? resolved.toLowerCase() : resolved;
}

export function isSubpath(parentDir: string, candidatePath: string): boolean {
  const parent = normalizeForCompare(parentDir);
  const candidate = normalizeForCompare(candidatePath);
  const rel = path.relative(parent, candidate);
  return rel === "" || (!rel.startsWith("..") && !path.isAbsolute(rel));
}

export function resolveAllowedPath(
  baseDir: string,
  rawPath: string,
  allowedRoots: string[],
  label = "path",
): string {
  const trimmed = rawPath.trim();
  if (!trimmed) {
    throw new Error(`${label} is required`);
  }
  if (trimmed.startsWith("-")) {
    throw new Error(`${label} cannot start with '-'`);
  }
  const resolved = path.isAbsolute(trimmed) ? path.resolve(trimmed) : path.resolve(baseDir, trimmed);
  if (!allowedRoots.some((root) => isSubpath(root, resolved))) {
    throw new Error(`Access denied: ${label} is outside allowed workspace roots`);
  }
  return resolved;
}
