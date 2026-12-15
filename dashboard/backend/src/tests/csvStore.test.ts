import { describe, expect, it } from "vitest";
import { computeRanking, parseBenchmarkCsvContent } from "../services/csvStore.js";

const SAMPLE_CSV_HEADER =
  "input,solver,seed,budget_ms,safety_overhead_ms,solver_budget_ms,profile,timing_mode,package_version,build_mode,commit,run_label,parse_ms,solve_ms,solver_elapsed_ms,validate_ms,serialize_ms,evaluate_ms,wall_time_ms,attributed_local_ms,complete_sets,set_area_mm2,waste_area_mm2,utilization_ratio,utilization_pct,used_length_mm,end_remnant_area_mm2,score_policy,score_waste_area_mm2,submitted_sets,sets_without_detected_violations,incumbent_complete_sets,incumbent_path,incumbent_save_error,first_valid_ms,incumbent_found_ms,overrun_ms,late_valid,late_complete_sets,late_waste_area_mm2,status,validation_status,error_code,error_message";

function makeRow(fields: Partial<Record<string, string>>): string {
  const cols = SAMPLE_CSV_HEADER.split(",");
  const map: Record<string, string> = {
    input: "examples/contest_input.json",
    solver: "sparrow",
    seed: "42",
    budget_ms: "5000",
    safety_overhead_ms: "300",
    solver_budget_ms: "4700",
    profile: "contest",
    timing_mode: "shared_input_local",
    package_version: "0.1.0",
    build_mode: "release",
    parse_ms: "1.2",
    solve_ms: "1000",
    solver_elapsed_ms: "1010",
    wall_time_ms: "1012",
    attributed_local_ms: "1013.2",
    complete_sets: "30",
    set_area_mm2: "250000",
    waste_area_mm2: "1500000",
    utilization_ratio: "0.8333333",
    utilization_pct: "83.33333",
    used_length_mm: "5200",
    end_remnant_area_mm2: "1200000",
    score_policy: "conservative_whole_test",
    score_waste_area_mm2: "1500000",
    status: "ok",
    validation_status: "valid",
    ...fields,
  };
  return cols.map((c) => map[c] ?? "").join(",");
}

describe("csvStore", () => {
  it("parses 44-column rows and enforces f64 tie-breaking < 0.01 mm2", () => {
    const csv = [
      SAMPLE_CSV_HEADER,
      makeRow({ solver: "sparrow", score_waste_area_mm2: "1500000.004", complete_sets: "30" }),
      makeRow({ solver: "maxrects_bssf", score_waste_area_mm2: "1500000.009", complete_sets: "30" }),
      makeRow({ solver: "blf", score_waste_area_mm2: "1500000.025", complete_sets: "30" }),
    ].join("\n");

    const parsed = parseBenchmarkCsvContent(csv, {
      sourceId: "s1",
      sourceLabel: "test.csv",
      csvPath: "results/test.csv",
      repoRoot: process.cwd(),
    });
    expect(parsed.rows).toHaveLength(3);

    const ranking = computeRanking(parsed.rows);
    expect(ranking.map((r) => [r.solver, r.rank, r.tiedWithPrevious])).toEqual([
      ["sparrow", 1, false],
      ["maxrects_bssf", 1, true],
      ["blf", 3, false],
    ]);
  });

  it("excludes late_* metrics from official score totals on timeout", () => {
    const csv = [
      SAMPLE_CSV_HEADER,
      makeRow({
        solver: "blf_nfp",
        status: "timeout",
        validation_status: "skipped",
        complete_sets: "",
        waste_area_mm2: "",
        utilization_ratio: "",
        score_waste_area_mm2: "9000000",
        overrun_ms: "145.5",
        late_valid: "true",
        late_complete_sets: "18",
        late_waste_area_mm2: "4500000",
      }),
    ].join("\n");

    const parsed = parseBenchmarkCsvContent(csv, {
      sourceId: "s2",
      sourceLabel: "timeout.csv",
      csvPath: "results/timeout.csv",
      repoRoot: process.cwd(),
    });
    const ranking = computeRanking(parsed.rows);
    expect(ranking[0].totalCompleteSets).toBe(0);
    expect(ranking[0].totalWasteAreaMm2).toBe(9_000_000);
    expect(ranking[0].meanUtilizationRatio).toBe(0);
    expect(ranking[0].overrunRuns).toBe(1);
    expect(parsed.rows[0].lateValid).toBe(true);
    expect(parsed.rows[0].lateCompleteSets).toBe(18);
  });

  it("marks runs exceeding 120s as timeout even if raw status was ok", () => {
    const csv = [
      SAMPLE_CSV_HEADER,
      makeRow({
        solver: "hybrid",
        status: "ok",
        wall_time_ms: "123450",
        attributed_local_ms: "123456",
        complete_sets: "25",
      }),
    ].join("\n");

    const parsed = parseBenchmarkCsvContent(csv, {
      sourceId: "s3",
      sourceLabel: "over.csv",
      csvPath: "results/over.csv",
      repoRoot: process.cwd(),
    });
    expect(parsed.rows[0].status).toBe("timeout");
    expect(parsed.rows[0].completeSets).toBeNull();
    // 1,500,000 + 25 * 250,000 = 7,750,000 whole-sheet penalty instead of low raw ok waste area
    expect(parsed.rows[0].scoreWasteAreaMm2).toBe(7_750_000);

    const ranking = computeRanking(parsed.rows);
    expect(ranking[0].timeoutCount).toBe(1);
    expect(ranking[0].okCount).toBe(0);
    expect(ranking[0].totalCompleteSets).toBe(0);
    expect(ranking[0].totalWasteAreaMm2).toBe(7_750_000);
  });

  it("keeps generic profile runs over 120s as ok and prevents transitive tie-chaining", () => {
    const csv = [
      SAMPLE_CSV_HEADER,
      makeRow({
        solver: "a_generic",
        profile: "generic",
        status: "ok",
        wall_time_ms: "145000",
        attributed_local_ms: "145100",
        complete_sets: "20",
        score_waste_area_mm2: "1500000.000",
      }),
      makeRow({
        solver: "b_tie_anchor",
        profile: "contest",
        score_waste_area_mm2: "1500000.006",
      }),
      makeRow({
        solver: "c_no_chain",
        profile: "contest",
        score_waste_area_mm2: "1500000.014",
      }),
    ].join("\n");

    const parsed = parseBenchmarkCsvContent(csv, {
      sourceId: "s4",
      sourceLabel: "generic-and-ties.csv",
      csvPath: "results/generic-and-ties.csv",
      repoRoot: process.cwd(),
    });
    expect(parsed.rows[0].status).toBe("ok");
    expect(parsed.rows[0].completeSets).toBe(20);

    const ranking = computeRanking(parsed.rows);
    expect(ranking.map((r) => [r.solver, r.rank, r.tiedWithPrevious])).toEqual([
      ["a_generic", 1, false],
      ["b_tie_anchor", 1, true],
      ["c_no_chain", 3, false],
    ]);
  });
});
