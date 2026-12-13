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
            "validation_status":"valid", "complete_sets":1, "waste_area_mm2":189.0,
            "utilization_pct":5.5, "used_length_mm":9.0
        })
    );

    let solvers = cli(&["list-solvers"]);
    assert!(solvers.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&solvers.stdout).unwrap(),
        json!([])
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
fn empty_production_registry_rejects_a_batch_without_creating_csv() {
    let temp = tempfile::tempdir().unwrap();
    let csv = temp.path().join("results.csv");
    let result = cli(&[
        "bench",
        "--input",
        "examples/input.json",
        "--solver",
        "all",
        "--seed",
        "42",
        "--time-limit-ms",
        "10000",
        "--output",
        csv.to_str().unwrap(),
    ]);
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("no solvers are registered"));
    assert!(!csv.exists());
}
