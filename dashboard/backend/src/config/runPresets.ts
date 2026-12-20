import { CONTEST_MAX_WALL_TIME_MS, type BenchJobRequest, type RunPreset } from "@gltech/shared";

export { CONTEST_MAX_WALL_TIME_MS };

export const RUN_PRESETS: RunPreset[] = [
  {
    id: "smoke-3s",
    labelEn: "Quick Smoke (3s)",
    labelVi: "Smoke Nhanh (3s)",
    profile: "contest",
    timeLimitMs: 3000,
    safetyOverheadMs: 300,
    seed: 42,
    saveLayouts: true,
    descriptionEn: "Fast sanity run across selected solvers with 2D layout capture.",
    descriptionVi: "Chạy kiểm tra nhanh các solver đã chọn và lưu toàn bộ layout 2D.",
  },
  {
    id: "contest-15s",
    labelEn: "Contest Standard (15s)",
    labelVi: "Chuẩn Thi Đấu (15s)",
    profile: "contest",
    timeLimitMs: 15000,
    safetyOverheadMs: 300,
    seed: 42,
    saveLayouts: true,
    descriptionEn: "Balanced 15s budget matching bench-sparrow.ps1 defaults.",
    descriptionVi: "Ngân sách 15s cân bằng giống mặc định của bench-sparrow.ps1.",
  },
  {
    id: "contest-60s",
    labelEn: "Extended (60s)",
    labelVi: "Mở Rộng (60s)",
    profile: "contest",
    timeLimitMs: 60000,
    safetyOverheadMs: 500,
    seed: 42,
    saveLayouts: true,
    descriptionEn: "Extended 60s search budget per input with 2D layout capture.",
    descriptionVi: "Ngân sách mở rộng 60s cho mỗi bài toán và lưu layout 2D.",
  },
  {
    id: "contest-120s",
    labelEn: "Full Contest Budget (120s)",
    labelVi: "Ngân Sách Tối Đa (120s)",
    profile: "contest",
    timeLimitMs: 120000,
    safetyOverheadMs: 500,
    seed: 42,
    saveLayouts: true,
    descriptionEn: "Maximum 120s official contest budget per input.",
    descriptionVi: "Ngân sách tối đa 120s theo quy định cuộc thi cho mỗi bài toán.",
  },
  {
    id: "generic-5s",
    labelEn: "Generic Fixture (5s)",
    labelVi: "Mẫu Generic (5s)",
    profile: "generic",
    timeLimitMs: 5000,
    safetyOverheadMs: 200,
    seed: 42,
    saveLayouts: true,
    descriptionEn: "Allows custom sheet sizes and non-integer circle radii.",
    descriptionVi: "Cho phép kích thước tấm tùy ý và bán kính tròn số thực.",
  },
];

export function getRequestInputPaths(req: BenchJobRequest): string[] {
  const raw = [
    ...(Array.isArray(req.inputPaths) ? req.inputPaths : []),
    ...(typeof req.inputPath === "string" ? [req.inputPath] : []),
  ];
  const seen = new Set<string>();
  const out: string[] = [];
  for (const item of raw) {
    const trimmed = typeof item === "string" ? item.trim() : "";
    if (!trimmed || seen.has(trimmed)) continue;
    seen.add(trimmed);
    out.push(trimmed);
  }
  return out;
}

export function validateBenchRequest(req: BenchJobRequest): string | null {
  if (getRequestInputPaths(req).length === 0) {
    return "At least one inputPath is required";
  }
  if (req.profile !== "contest" && req.profile !== "generic") {
    return "profile must be 'contest' or 'generic'";
  }
  if (req.toolpath !== undefined) {
    if (!req.toolpath || typeof req.toolpath.enabled !== "boolean") {
      return "toolpath.enabled must be a boolean";
    }
    if (req.toolpath.home !== undefined &&
      (!Array.isArray(req.toolpath.home) || req.toolpath.home.length !== 2 || !req.toolpath.home.every(Number.isFinite))) {
      return "toolpath.home must be [x, y] with finite coordinates";
    }
  }
  const hasConstraintOptions = req.allowed_angles !== undefined || req.defects !== undefined;
  if (req.profile === "contest" && hasConstraintOptions) {
    return "allowed_angles and defects require the generic profile";
  }
  if (
    req.allowed_angles !== undefined &&
    (!Array.isArray(req.allowed_angles) ||
      req.allowed_angles.length === 0 ||
      req.allowed_angles.some((angle) => !Number.isFinite(angle)))
  ) {
    return "allowed_angles must be a non-empty array of finite numbers";
  }
  if (
    req.defects !== undefined &&
    (!Array.isArray(req.defects) ||
      req.defects.some(
        (defect) =>
          !defect ||
          !Number.isFinite(defect.x) ||
          !Number.isFinite(defect.y) ||
          !Number.isFinite(defect.w) ||
          !Number.isFinite(defect.h) ||
          defect.x < 0 ||
          defect.y < 0 ||
          defect.w <= 0 ||
          defect.h <= 0,
      ))
  ) {
    return "Each defect must have finite x/y >= 0 and finite w/h > 0";
  }
  if (
    !Array.isArray(req.solvers) ||
    req.solvers.length === 0 ||
    req.solvers.some((s) => typeof s !== "string" || s.trim().length === 0)
  ) {
    return "At least one valid solver name must be selected";
  }
  if (!Number.isFinite(req.timeLimitMs) || req.timeLimitMs <= 0) {
    return "timeLimitMs must be a positive number";
  }
  if (req.profile === "contest" && req.timeLimitMs > CONTEST_MAX_WALL_TIME_MS) {
    return `Contest profile allows at most ${CONTEST_MAX_WALL_TIME_MS} ms`;
  }
  if (!Number.isFinite(req.safetyOverheadMs) || req.safetyOverheadMs < 0) {
    return "safetyOverheadMs must be non-negative";
  }
  if (req.safetyOverheadMs >= req.timeLimitMs) {
    return "safetyOverheadMs must be less than timeLimitMs";
  }
  if (!Number.isInteger(req.seed) || req.seed < 0) {
    return "seed must be a non-negative integer";
  }
  return null;
}

export function buildBenchArgs(req: BenchJobRequest, outputCsvPath: string): string[] {
  const err = validateBenchRequest(req);
  if (err) {
    throw new Error(err);
  }
  const inputPaths = getRequestInputPaths(req);
  const args = [
    "bench",
    "--profile",
    req.profile,
  ];
  for (const p of inputPaths) {
    args.push("--input", p);
  }
  for (const solver of req.solvers) {
    args.push("--solver", solver);
  }
  args.push(
    "--seed",
    String(req.seed),
    "--time-limit-ms",
    String(Math.round(req.timeLimitMs)),
    "--safety-overhead-ms",
    String(Math.round(req.safetyOverheadMs)),
  );
  if (req.runLabel && req.runLabel.trim().length > 0) {
    args.push("--run-label", req.runLabel.trim());
  }
  if (req.saveLayouts !== false) {
    args.push("--save-layouts");
  }
  args.push("--output", outputCsvPath);
  return args;
}
