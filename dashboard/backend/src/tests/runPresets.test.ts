import { describe, expect, it } from "vitest";
import {
  buildBenchArgs,
  CONTEST_MAX_WALL_TIME_MS,
  RUN_PRESETS,
  validateBenchRequest,
} from "../config/runPresets.js";

describe("runPresets", () => {
  it("provides standard presets including smoke and contest budgets", () => {
    expect(RUN_PRESETS.some((p) => p.id === "smoke-3s")).toBe(true);
    expect(RUN_PRESETS.some((p) => p.id === "contest-120s")).toBe(true);
  });

  it("builds valid CLI arguments with --save-layouts enabled by default", () => {
    const args = buildBenchArgs(
      {
        inputPath: "examples/contest_input.json",
        solvers: ["sparrow", "blf"],
        profile: "contest",
        timeLimitMs: 15000,
        safetyOverheadMs: 300,
        seed: 42,
        runLabel: "test-run",
      },
      "results/test.csv",
    );
    expect(args).toEqual([
      "bench",
      "--profile",
      "contest",
      "--input",
      "examples/contest_input.json",
      "--solver",
      "sparrow",
      "--solver",
      "blf",
      "--seed",
      "42",
      "--time-limit-ms",
      "15000",
      "--safety-overhead-ms",
      "300",
      "--run-label",
      "test-run",
      "--save-layouts",
      "--output",
      "results/test.csv",
    ]);
  });

  it("emits repeated --input flags when multiple inputPaths are supplied", () => {
    const args = buildBenchArgs(
      {
        inputPath: "data/train/set_000000.json",
        inputPaths: ["data/train/set_000000.json", "data/train/set_000050.json"],
        solvers: ["shelf", "sparrow"],
        profile: "contest",
        timeLimitMs: 3000,
        safetyOverheadMs: 300,
        seed: 42,
      },
      "results/batch.csv",
    );
    expect(args.slice(0, 7)).toEqual([
      "bench",
      "--profile",
      "contest",
      "--input",
      "data/train/set_000000.json",
      "--input",
      "data/train/set_000050.json",
    ]);
  });

  it("rejects contest budgets exceeding 120,000 ms or overhead >= budget", () => {
    expect(() =>
      buildBenchArgs(
        {
          inputPath: "examples/contest_input.json",
          solvers: ["shelf"],
          profile: "contest",
          timeLimitMs: CONTEST_MAX_WALL_TIME_MS + 1,
          safetyOverheadMs: 300,
          seed: 42,
        },
        "results/bad.csv",
      ),
    ).toThrow(/120000/);

    expect(() =>
      buildBenchArgs(
        {
          inputPath: "examples/contest_input.json",
          solvers: ["shelf"],
          profile: "contest",
          timeLimitMs: 1000,
          safetyOverheadMs: 1000,
          seed: 42,
        },
        "results/bad2.csv",
      ),
    ).toThrow(/less than timeLimitMs/);

    expect(() =>
      buildBenchArgs(
        {
          inputPath: "examples/contest_input.json",
          solvers: [" "],
          profile: "contest",
          timeLimitMs: 1000,
          safetyOverheadMs: 100,
          seed: 42,
        },
        "results/bad3.csv",
      ),
    ).toThrow(/solver/);
  });

  it("validates generic constraints and rejects them for contest requests", () => {
    const request = {
      inputPath: "examples/contest_input.json",
      solvers: ["shelf"],
      profile: "generic" as const,
      timeLimitMs: 3000,
      safetyOverheadMs: 200,
      seed: 42,
      allowed_angles: [0, 180],
      defects: [{ x: 1, y: 2, w: 3, h: 4 }],
    };
    expect(validateBenchRequest(request)).toBeNull();
    expect(buildBenchArgs(request, "results/generic.csv").slice(0, 3)).toEqual([
      "bench",
      "--profile",
      "generic",
    ]);
    expect(validateBenchRequest({ ...request, allowed_angles: [] })).toMatch(/non-empty/);
    expect(validateBenchRequest({ ...request, allowed_angles: [Number.NaN] })).toMatch(/finite/);
    expect(validateBenchRequest({ ...request, defects: [{ x: -1, y: 0, w: 1, h: 1 }] })).toMatch(
      /defect/,
    );
    expect(validateBenchRequest({ ...request, profile: "contest" })).toMatch(/generic profile/);
  });
});
