import fs from "node:fs";
import path from "node:path";
import request from "supertest";
import { describe, expect, it } from "vitest";
import { createApp } from "../app.js";

describe("Backend REST API & Rust CLI integration", () => {
  const { app, paths } = createApp();

  it("reports health, capabilities, inputs, and presets", async () => {
    const health = await request(app).get("/api/health").expect(200);
    expect(health.body.ok).toBe(true);
    expect(health.body.rustBinaryExists).toBe(true);

    const caps = await request(app).get("/api/capabilities").expect(200);
    expect(Array.isArray(caps.body.capabilities)).toBe(true);
    expect(caps.body.capabilities.some((c: { id: string }) => c.id === "benchmark.run")).toBe(true);
    expect(caps.body.capabilities.some((c: { id: string }) => c.id === "system.uploadInput")).toBe(true);
    expect(caps.body.capabilities.some((c: { id: string }) => c.id === "layouts.downloadRaw")).toBe(true);

    const inputs = await request(app).get("/api/inputs").expect(200);
    expect(inputs.body.inputs.length).toBeGreaterThan(0);

    const presets = await request(app).get("/api/presets").expect(200);
    expect(presets.body.presets.length).toBeGreaterThanOrEqual(4);
  });

  it("optimizes CNC rapid moves from inline JSON only", async () => {
    const response = await request(app)
      .post("/api/toolpath/optimize")
      .send({
        inputJson: JSON.stringify({ L: 10, W: 10, pieces: [{ id: "C", quantity: 1, radius: 1 }] }),
        solutionJson: JSON.stringify({ placements: [{ set_id: 1, piece_id: "C", center: [5, 5] }] }),
        format: "official",
        save: false,
        inputPath: "C:\\Windows\\System32\\drivers\\etc\\hosts",
      })
      .expect(200);

    expect(response.body.original.cut_order).toHaveLength(1);
    expect(response.body.original.rapid_segments).toHaveLength(0);
    expect(response.body.twoOpt.inter_piece_rapid_mm).toBe(0);
    const saved = await request(app)
      .post("/api/toolpath/optimize")
      .send({
        inputJson: JSON.stringify({ L: 10, W: 10, name: "api-toolpath-test.json", pieces: [{ id: "C", radius: 1 }] }),
        solutionJson: JSON.stringify({ placements: [{ set_id: 1, piece_id: "C", center: [5, 5] }] }),
        format: "official",
        save: true,
      })
      .expect(200);
    try {
      expect(saved.body.outputPath).toContain("toolpath");
      expect(fs.existsSync(saved.body.outputPath)).toBe(true);
      const savedFile = await request(app)
        .get(`/api/toolpath/files/${encodeURIComponent(path.basename(saved.body.outputPath))}`)
        .expect(200);
      expect(savedFile.body.outputPath).toBe(saved.body.outputPath);
    } finally {
      if (typeof saved.body.outputPath === "string" && fs.existsSync(saved.body.outputPath)) {
        fs.rmSync(saved.body.outputPath);
      }
    }
    await request(app)
      .post("/api/toolpath/optimize")
      .send({ inputJson: "{}", solutionJson: "{}", format: "anything" })
      .expect(400);
  });

  it("loads smoke CSV sources, runs, and lazy-loads a 2D layout", async () => {
    const runsRes = await request(app).get("/api/runs").expect(200);
    expect(runsRes.body.sources.length).toBeGreaterThan(0);
    expect(runsRes.body.rows.length).toBeGreaterThan(0);
    expect(runsRes.body.ranking.length).toBeGreaterThan(0);
    expect(runsRes.body.parityVerified).toBe(false);

    const autoRes = await request(app).get("/api/runs?source=auto").expect(200);
    expect(autoRes.body.selectedSourceId).toBeTruthy();
    expect(
      autoRes.body.rows.every((r: { sourceId: string }) => r.sourceId === autoRes.body.selectedSourceId),
    ).toBe(true);

    const withLayout = runsRes.body.rows.find((r: { layoutId: string | null }) => r.layoutId !== null);
    expect(withLayout).toBeDefined();

    const layoutRes = await request(app).get(`/api/layouts/${withLayout.layoutId}`).expect(200);
    expect(layoutRes.body.sheetL).toBe(6000);
    expect(layoutRes.body.sheetW).toBe(1500);
    expect(layoutRes.body.pieces.length).toBeGreaterThan(0);

    const rawRes = await request(app).get(`/api/layouts/${withLayout.layoutId}/raw`).expect(200);
    expect(rawRes.headers["content-disposition"]).toContain("attachment");
    expect(rawRes.text).toContain("placements");
  });

  it("validates and stores uploaded problem JSON into data/uploads/", async () => {
    const samplePath = path.join(paths.examplesDir, "contest_input.json");
    const sampleRaw = fs.readFileSync(samplePath, "utf8");
    let uploadedPath: string | null = null;
    try {
      const uploadRes = await request(app)
        .post("/api/inputs/upload")
        .send({ fileName: "unit_test_input.json", content: sampleRaw })
        .expect(200);

      uploadedPath = uploadRes.body.inputPath;
      expect(uploadedPath).toContain(path.join("data", "uploads"));
      expect(fs.existsSync(uploadedPath!)).toBe(true);
      expect(uploadRes.body.sheetL).toBe(6000);
      expect(uploadRes.body.sheetW).toBe(1500);
      expect(uploadRes.body.pieceTypes).toBeGreaterThan(0);
      expect(uploadRes.body.totalPieces).toBeGreaterThan(0);

      await request(app)
        .post("/api/inputs/upload")
        .send({ fileName: "bad.json", content: '{"L": 0, "W": 1500, "pieces": []}' })
        .expect(400);
    } finally {
      if (uploadedPath && fs.existsSync(uploadedPath)) {
        fs.rmSync(uploadedPath, { force: true });
      }
    }
  });

  it("validates, evaluates, and exports official submissions via real Rust CLI", async () => {
    const inputPath = path.join(paths.examplesDir, "contest_input.json");
    const officialPath = path.join(paths.examplesDir, "contest_solution.json");
    const internalPath = path.join(paths.examplesDir, "contest_internal_solution.json");

    const valRes = await request(app)
      .post("/api/validate")
      .send({ inputPath, solutionPath: officialPath, profile: "contest", format: "official" })
      .expect(200);
    expect(valRes.body.exitCode).toBe(0);
    expect(valRes.body.report.validation_status).toBe("valid");

    const evalRes = await request(app)
      .post("/api/evaluate")
      .send({ inputPath, solutionPath: officialPath, profile: "contest", format: "official" })
      .expect(200);
    expect(evalRes.body.report.complete_sets).toBe(1);

    const exportRes = await request(app)
      .post("/api/export-official")
      .send({ inputPath, solutionPath: internalPath })
      .expect(200);
    expect(exportRes.body.officialJson.placements).toHaveLength(3);
  });

  it("mounts an external directory read-only without modifying it", async () => {
    const phucH01 = path.resolve(paths.repoRoot, "..", "phuc", "results", "H01_MAIN");
    if (!fs.existsSync(phucH01)) return;

    const mountRes = await request(app)
      .post("/api/sources/mount")
      .send({ path: phucH01 })
      .expect(200);
    expect(
      mountRes.body.sources.some((s: { kind: string; readOnly: boolean }) => s.kind === "phuc_session" && s.readOnly),
    ).toBe(true);
  });

  it("discovers new JSON files in data/ and auto-detects new CSV files in results/ without refresh", async () => {
    const tempDataFile = path.join(paths.dataDir, "temp_autodiscover_test.json");
    const tempCsvFile = path.join(paths.resultsDir, "temp_autodiscover_test.csv");
    const sampleInput = fs.readFileSync(path.join(paths.examplesDir, "contest_input.json"), "utf8");
    const sampleCsv = fs.readFileSync(path.join(paths.resultsDir, "smoke_contest_example.csv"), "utf8");

    try {
      await request(app).get("/api/runs").expect(200);

      fs.writeFileSync(tempDataFile, sampleInput, "utf8");
      const inpRes = await request(app).get("/api/inputs").expect(200);
      expect(
        inpRes.body.inputs.some((i: { relativePath: string }) => i.relativePath === "data/temp_autodiscover_test.json"),
      ).toBe(true);

      fs.writeFileSync(tempCsvFile, sampleCsv, "utf8");
      const runsRes = await request(app).get("/api/runs").expect(200);
      expect(
        runsRes.body.sources.some((s: { label: string }) => s.label === "results/temp_autodiscover_test.csv"),
      ).toBe(true);
    } finally {
      fs.rmSync(tempDataFile, { force: true });
      fs.rmSync(tempCsvFile, { force: true });
    }
  });

  it("enforces path containment, CORS origins, and 400 validation on malformed inspect payloads", async () => {
    await request(app)
      .post("/api/bench/run")
      .send({
        inputPath: "C:\\Windows\\System32\\drivers\\etc\\hosts",
        solvers: ["shelf"],
        profile: "contest",
        timeLimitMs: 3000,
        safetyOverheadMs: 300,
        seed: 42,
      })
      .expect(403);

    await request(app)
      .post("/api/sources/mount")
      .send({ path: path.resolve(paths.repoRoot, "..") })
      .expect(403);

    await request(app)
      .post("/api/normalize")
      .send({ inputPath: "--help" })
      .expect(403);

    await request(app)
      .get("/api/health")
      .set("Origin", "https://untrusted-site.example")
      .expect(403);

    await request(app)
      .get("/api/health")
      .set("Origin", "http://localhost.evil.example:5174")
      .expect(403);

    const allowedCors = await request(app)
      .get("/api/health")
      .set("Origin", "http://localhost:5173")
      .expect(200);
    expect(allowedCors.headers["access-control-allow-origin"]).toBe("http://localhost:5173");

    const fallbackPortCors = await request(app)
      .get("/api/health")
      .set("Origin", "http://127.0.0.1:5174")
      .expect(200);
    expect(fallbackPortCors.headers["access-control-allow-origin"]).toBe("http://127.0.0.1:5174");

    const fallbackLocalhostCors = await request(app)
      .get("/api/health")
      .set("Origin", "http://localhost:5174")
      .expect(200);
    expect(fallbackLocalhostCors.headers["access-control-allow-origin"]).toBe("http://localhost:5174");

    await request(app)
      .post("/api/layouts/inspect")
      .send({ inputJson: { L: 6000, W: 1500 }, solutionJson: {} })
      .expect(400);
  });

  it("validates generic defects against each input sheet before starting a benchmark", async () => {
    const inputPath = path.join(paths.examplesDir, "contest_input.json");
    const original = fs.readFileSync(inputPath, "utf8");
    const response = await request(app)
      .post("/api/bench/run")
      .send({
        inputPath,
        solvers: ["shelf"],
        profile: "generic",
        timeLimitMs: 3000,
        safetyOverheadMs: 200,
        seed: 42,
        defects: [{ x: 5999, y: 0, w: 2, h: 1 }],
      })
      .expect(400);

    expect(response.body.error).toMatch(/sheet bounds/);
    expect(fs.readFileSync(inputPath, "utf8")).toBe(original);

    await request(app)
      .post("/api/bench/run")
      .send({
        inputPath,
        solvers: ["shelf"],
        profile: "contest",
        timeLimitMs: 3000,
        safetyOverheadMs: 200,
        seed: 42,
        allowed_angles: [0, 180],
      })
      .expect(400);
  });
});
