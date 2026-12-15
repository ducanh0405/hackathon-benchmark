use std::fs;
use std::process::{Command, Output};

use serde_json::{Value, json};

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gltech_rust_check"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn normalize_validate_evaluate_and_list_solvers() {
    let normalized = cli(&["normalize", "examples/input.json"]);
    assert!(normalized.status.success());
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("normalized.json");
    fs::write(&input, normalized.stdout).unwrap();

    let input = input.to_str().unwrap();
    let valid = cli(&["validate", input, "examples/solution.json"]);
    assert!(valid.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&valid.stdout).unwrap(),
        json!({"validation_status":"valid"})
    );

    let report = cli(&["evaluate", input, "examples/solution.json"]);
    assert!(report.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&report.stdout).unwrap(),
        json!({
            "validation_status":"valid", "complete_sets":1, "set_area_mm2":11.0,
            "waste_area_mm2":189.0, "utilization_ratio":0.055, "utilization_pct":5.5,
            "used_length_mm":9.0, "end_remnant_area_mm2":110.0
        })
    );

    let solvers = cli(&["list-solvers"]);
    assert!(solvers.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&solvers.stdout).unwrap(),
        json!([
            "blf",
            "blf_multistart",
            "blf_nfp",
            "greedy",
            "hpfn",
            "hybrid",
            "maxrects_bssf",
            "packingsolver",
            "shelf",
            "sparrow"
        ])
    );
}

#[test]
fn invalid_layout_reports_location_with_no_metrics() {
    let temp = tempfile::tempdir().unwrap();
    let layout = temp.path().join("incomplete.json");
    fs::write(&layout, r#"{"sets":[{"placements":[]}]}"#).unwrap();
    let result = cli(&["evaluate", "examples/input.json", layout.to_str().unwrap()]);
    assert_eq!(result.status.code(), Some(1));
    let report = serde_json::from_slice::<Value>(&result.stdout).unwrap();
    assert_eq!(report["validation_status"], "invalid");
    assert_eq!(report["error"]["code"], "wrong_quantity");
    assert_eq!(report["error"]["location"]["set_index"], 0);
    assert!(report.get("complete_sets").is_none());
}

#[test]
fn cli_bench_runs_built_in_solvers_and_writes_csv() {
    let temp = tempfile::tempdir().unwrap();
    let csv = temp.path().join("results.csv");
    let result = cli(&[
        "bench",
        "--input",
        "examples/contest_input.json",
        "--solver",
        "shelf",
        "--seed",
        "42",
        "--time-limit-ms",
        "10000",
        "--output",
        csv.to_str().unwrap(),
    ]);
    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(csv.exists());
}

#[test]
fn contest_cli_exports_and_scores_the_actual_written_json() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("submission.json");
    let output = output.to_str().unwrap();
    let args = [
        "export-official",
        "--input",
        "examples/contest_input.json",
        "--solution",
        "examples/contest_internal_solution.json",
        "--output",
        output,
    ];
    let exported = cli(&args);
    assert!(
        exported.status.success(),
        "{}",
        String::from_utf8_lossy(&exported.stderr)
    );
    let submitted = fs::read(output).unwrap();
    assert_eq!(cli(&args).status.code(), Some(2));
    assert_eq!(fs::read(output).unwrap(), submitted);

    let result = cli(&[
        "evaluate",
        "--profile",
        "contest",
        "--format",
        "official",
        "--input",
        "examples/contest_input.json",
        "--solution",
        output,
    ]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report = serde_json::from_slice::<Value>(&result.stdout).unwrap();
    assert_eq!(report["complete_sets"], 1);
    assert_eq!(report["validation_status"], "valid");
}

#[test]
fn official_cli_reports_malformed_output_as_a_penalty() {
    let result = cli(&[
        "evaluate",
        "examples/contest_input.json",
        "examples/contest_internal_solution.json",
        "--profile",
        "contest",
        "--format",
        "official",
    ]);
    assert_eq!(result.status.code(), Some(1));
    let report = serde_json::from_slice::<Value>(&result.stdout).unwrap();
    assert_eq!(report["error"]["code"], "invalid_json");
    assert_eq!(report["score"]["policy"], "conservative_whole_test");
    assert_eq!(
        report["score"]["waste_area_mm2"],
        gltech_rust_check::contest_rules::SHEET_AREA_MM2
    );
}
