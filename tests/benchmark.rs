use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use gltech_rust_check::bench::{BenchConfig, BenchOptions, run, run_with_options};
use gltech_rust_check::contest_io::read_official;
use gltech_rust_check::contest_rules::{
    LENGTH_MM, MAX_WALL_TIME_MS, Profile, SHEET_AREA_MM2, WIDTH_MM,
};
use gltech_rust_check::input::parse_solution;
use gltech_rust_check::input::read_instance_with_profile;
use gltech_rust_check::model::{Instance, PlacedSet, Placement, Solution};
use gltech_rust_check::solver::{Registry, SolveError, SolveOptions, Solver};
use gltech_rust_check::validate::validate_official;
use serde::Deserialize;
use serde_json::json;

const INPUT: &str = include_str!("../examples/input.json");
const SOLUTION: &str = include_str!("../examples/solution.json");

struct FixtureSolver;

impl Solver for FixtureSolver {
    fn solve(
        &mut self,
        instance: &Instance,
        options: SolveOptions,
    ) -> Result<Solution, SolveError> {
        assert_eq!(options.seed, 42);
        let remaining = options.deadline.saturating_duration_since(Instant::now());
        assert!(remaining <= Duration::from_secs(10) && remaining >= Duration::from_secs(5));
        assert_eq!(instance.set_area_mm2(), 11.0);
        Ok(parse_solution(Path::new("solution.json"), SOLUTION).unwrap())
    }
}

struct FailedSolver;

impl Solver for FailedSolver {
    fn solve(&mut self, _: &Instance, _: SolveOptions) -> Result<Solution, SolveError> {
        Err(SolveError::Failed(
            "solver rejected the input, test diagnostic".to_owned(),
        ))
    }
}

struct OtherSolver(&'static str);

impl Solver for OtherSolver {
    fn solve(&mut self, _: &Instance, _: SolveOptions) -> Result<Solution, SolveError> {
        match self.0 {
            "invalid" => {
                let mut solution = parse_solution(Path::new("solution.json"), SOLUTION).unwrap();
                solution.sets[0].placements.pop();
                Ok(solution)
            }
            "timeout" => Err(SolveError::Timeout),
            "empty" => Ok(Solution::default()),
            "panic" => panic!("test adapter panic"),
            "late" => {
                std::thread::sleep(Duration::from_millis(30));
                Ok(Solution::default())
            }
            _ => unreachable!(),
        }
    }
}

#[derive(Deserialize)]
struct Row {
    input: String,
    solver: String,
    seed: u64,
    budget_ms: u64,
    parse_ms: f64,
    solve_ms: Option<f64>,
    validate_ms: Option<f64>,
    serialize_ms: Option<f64>,
    evaluate_ms: Option<f64>,
    wall_time_ms: f64,
    attributed_local_ms: f64,
    timing_mode: String,
    commit: Option<String>,
    run_label: Option<String>,
    solver_budget_ms: Option<f64>,
    status: String,
    validation_status: String,
    complete_sets: Option<usize>,
    waste_area_mm2: Option<f64>,
    score_waste_area_mm2: Option<f64>,
    incumbent_path: Option<String>,
    incumbent_complete_sets: Option<usize>,
    error_code: Option<String>,
    error_message: Option<String>,
}

fn rows(path: &Path) -> Vec<Row> {
    csv::Reader::from_path(path)
        .unwrap()
        .deserialize()
        .map(Result::unwrap)
        .collect()
}

fn config(root: &Path, input: &Path, selectors: &[&str]) -> BenchConfig {
    BenchConfig {
        input: input.to_owned(),
        output: root.join("results").join("bench.csv"),
        solvers: selectors.iter().map(|&name| name.to_owned()).collect(),
        seed: 42,
        time_limit_ms: 10_000,
    }
}

#[test]
fn batch_records_all_pairs_and_continues_after_errors() {
    let temp = tempfile::tempdir().unwrap();
    let inputs = temp.path().join("inputs");
    fs::create_dir_all(inputs.join("nested")).unwrap();
    fs::write(inputs.join("nested").join("ignored.json"), "bad").unwrap();
    fs::write(inputs.join("b-good.JSON"), INPUT).unwrap();
    fs::write(inputs.join("a-bad.json"), "{").unwrap();
    fs::write(inputs.join("ignored.txt"), "bad").unwrap();
    let config = config(temp.path(), &inputs, &["all"]);

    let mut registry = Registry::default();
    registry
        .register("z-valid", || Box::new(FixtureSolver))
        .unwrap();
    registry
        .register("a-failed", || Box::new(FailedSolver))
        .unwrap();
    let summary = run(&config, &registry).unwrap();
    assert_eq!((summary.runs, summary.failed), (4, 3));

    let rows = rows(&config.output);
    assert_eq!(rows.len(), 4);
    assert_eq!(
        rows.iter()
            .map(|row| row.status.as_str())
            .collect::<Vec<_>>(),
        ["input_error", "input_error", "solver_error", "ok"]
    );
    assert!(rows[0].input.ends_with("a-bad.json"));
    assert!(rows[3].input.ends_with("b-good.JSON"));
    assert_eq!(rows[0].solver, "a-failed");
    assert_eq!(rows[3].solver, "z-valid");
    assert!(
        rows[0]
            .error_message
            .as_deref()
            .unwrap()
            .contains("a-bad.json")
    );
    assert!(rows[0].solve_ms.is_none());
    assert!(rows[2].validate_ms.is_none());
    assert_eq!(
        rows[2].error_message.as_deref(),
        Some("solver rejected the input, test diagnostic")
    );
    assert_eq!(rows[3].validation_status, "valid");
    assert_eq!(rows[3].complete_sets, Some(1));
    assert_eq!(rows[3].waste_area_mm2, Some(189.0));
    assert_eq!(rows[3].seed, 42);
    assert_eq!(rows[3].budget_ms, 10_000);
    assert_eq!(rows[2].parse_ms, rows[3].parse_ms);
    let stages = rows[3].solve_ms.unwrap()
        + rows[3].validate_ms.unwrap()
        + rows[3].serialize_ms.unwrap()
        + rows[3].evaluate_ms.unwrap();
    assert!(rows[3].wall_time_ms + 1e-9 >= stages);
    assert!((rows[3].attributed_local_ms - rows[3].parse_ms - rows[3].wall_time_ms).abs() < 1e-9);
    assert_eq!(rows[3].timing_mode, "shared_input_local");
    assert_eq!(rows[2].score_waste_area_mm2, Some(200.0));
    assert_eq!(rows[0].score_waste_area_mm2, None);
    assert_eq!(summary.solvers["z-valid"].total_waste_area_mm2, Some(189.0));
    assert_eq!(summary.solvers["z-valid"].strict_valid_rate, 0.5);
}

#[test]
fn explicit_selection_covers_invalid_layouts_timeouts_and_panics() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("one.json");
    fs::write(&input, INPUT).unwrap();
    let mut registry = Registry::default();
    registry
        .register("valid", || Box::new(FixtureSolver))
        .unwrap();
    registry
        .register("invalid", || Box::new(OtherSolver("invalid")))
        .unwrap();
    registry
        .register("timeout", || Box::new(OtherSolver("timeout")))
        .unwrap();
    registry
        .register("panic", || Box::new(OtherSolver("panic")))
        .unwrap();
    registry
        .register("late", || Box::new(OtherSolver("late")))
        .unwrap();

    let mut config = config(
        temp.path(),
        &input,
        &["timeout", "valid", "panic", "invalid", "valid"],
    );
    let summary = run(&config, &registry).unwrap();
    assert_eq!((summary.runs, summary.failed), (4, 3));
    let selected = rows(&config.output);
    assert_eq!(selected[0].status, "invalid_layout");
    assert_eq!(selected[0].validation_status, "invalid");
    assert_eq!(selected[0].error_code.as_deref(), Some("wrong_quantity"));
    assert!(selected[0].complete_sets.is_none());
    assert!(selected[0].waste_area_mm2.is_none());
    assert_eq!(selected[1].error_code.as_deref(), Some("solver_panic"));
    assert_eq!(selected[2].status, "timeout");
    assert_eq!(selected[3].status, "ok");

    config.solvers = vec!["late".to_owned()];
    config.output = temp.path().join("late.csv");
    config.time_limit_ms = 15;
    assert_eq!(run(&config, &registry).unwrap().runs, 1);
    let late = &rows(&config.output)[0];
    assert_eq!(late.status, "timeout");
    assert_eq!(late.validation_status, "skipped");
    assert!(late.solve_ms.unwrap() > 15.0);
}

struct PublishingSolver;

impl Solver for PublishingSolver {
    fn solve(&mut self, _: &Instance, _: SolveOptions) -> Result<Solution, SolveError> {
        Err(SolveError::Timeout)
    }

    fn solve_with_incumbent(
        &mut self,
        instance: &Instance,
        options: SolveOptions,
        publish: &mut dyn FnMut(&Solution),
    ) -> Result<Solution, SolveError> {
        let mut layout = Solution {
            sets: vec![PlacedSet {
                placements: vec![Placement {
                    piece_id: "c".to_owned(),
                    rotation_deg: 0.0,
                    translation_mm: [1.0, 1.0],
                }],
            }],
        };
        publish(&layout);
        layout.sets[0].placements[0].translation_mm = [-10.0, 1.0];
        publish(&layout);
        publish(&Solution::default());
        self.solve(instance, options)
    }
}

struct OversizeSolver;

impl Solver for OversizeSolver {
    fn solve(&mut self, _: &Instance, _: SolveOptions) -> Result<Solution, SolveError> {
        Ok(Solution {
            sets: vec![PlacedSet {
                placements: vec![Placement {
                    piece_id: "p".to_owned(),
                    rotation_deg: 0.0,
                    translation_mm: [0.0, 0.0],
                }],
            }],
        })
    }
}

#[test]
fn contest_times_out_with_penalty_and_preserves_only_verified_incumbent() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("circle.json");
    fs::write(
        &input,
        json!({"L":LENGTH_MM,"W":WIDTH_MM,"pieces":[{"id":"c","quantity":1,"radius":1}]})
            .to_string(),
    )
    .unwrap();
    let mut config = config(temp.path(), &input, &["publisher"]);
    let mut registry = Registry::default();
    registry
        .register("publisher", || Box::new(PublishingSolver))
        .unwrap();
    let options = BenchOptions {
        profile: Profile::Contest,
        safety_overhead_ms: 100,
        commit: Some("abcd".to_owned()),
        run_label: Some("repeat-02".to_owned()),
    };
    config.time_limit_ms = MAX_WALL_TIME_MS + 1;
    assert!(
        run_with_options(&config, &registry, &options)
            .unwrap_err()
            .to_string()
            .contains("contest time limit")
    );
    assert!(!config.output.exists());
    config.time_limit_ms = MAX_WALL_TIME_MS;
    let summary = run_with_options(&config, &registry, &options).unwrap();
    let output = rows(&config.output);
    let row = &output[0];
    assert_eq!(row.status, "timeout");
    assert_eq!(row.commit.as_deref(), Some("abcd"));
    assert_eq!(row.run_label.as_deref(), Some("repeat-02"));
    assert!(row.solver_budget_ms.unwrap() <= (MAX_WALL_TIME_MS - 100) as f64);
    assert_eq!(row.score_waste_area_mm2, Some(SHEET_AREA_MM2));
    assert_eq!(row.complete_sets, None);
    assert_eq!(row.incumbent_complete_sets, Some(1));
    assert_eq!(summary.solvers["publisher"].timeout_rate, 1.0);
    assert_eq!(
        summary.solvers["publisher"].total_waste_area_mm2,
        Some(SHEET_AREA_MM2)
    );
    let saved = read_official(Path::new(row.incumbent_path.as_deref().unwrap())).unwrap();
    let instance = read_instance_with_profile(&input, Profile::Contest).unwrap();
    assert_eq!(
        validate_official(&instance, &saved)
            .unwrap()
            .complete_sets(),
        1
    );
}

#[test]
fn invalid_metric_range_is_an_evaluation_error() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("oversized.json");
    let oversized = r#"{"L": 20, "W": 10, "pieces": [{"id":"p","quantity":1,"vertices":[[0,0],[20.0000000005,0],[20.0000000005,10],[0,10]]}]}"#;
    fs::write(&input, oversized).unwrap();
    let mut registry = Registry::default();
    registry
        .register("big", || Box::new(OversizeSolver))
        .unwrap();
    let config = config(temp.path(), &input, &["big"]);
    let summary = run(&config, &registry).unwrap();
    let outcomes = rows(&config.output);
    assert_eq!(outcomes[0].status, "evaluation_error");
    assert_eq!(summary.solvers["big"].total_waste_area_mm2, Some(200.0));
}

#[test]
fn benchmark_counts_distinct_paths_and_keeps_unrounded_scores() {
    let temp = tempfile::tempdir().unwrap();
    for file in ["a.json", "b.json", "copy.json"] {
        fs::write(temp.path().join(file), INPUT.replace("20", "20.0004")).unwrap();
    }
    let mut registry = Registry::default();
    registry
        .register("empty", || Box::new(OtherSolver("empty")))
        .unwrap();
    let config = config(temp.path(), temp.path(), &["empty", "empty"]);
    let summary = run(&config, &registry).unwrap();
    assert_eq!(summary.runs, 3);
    assert_eq!(summary.failed, 0);
    let total = summary.solvers["empty"].total_waste_area_mm2.unwrap();
    assert!((total - 600.012).abs() < 1e-10);
}

#[test]
fn invalid_configuration_does_not_create_or_overwrite_a_report() {
    let temp = tempfile::tempdir().unwrap();
    let mut config = config(temp.path(), temp.path(), &["all"]);
    let mut registry = Registry::default();
    assert!(
        run(&config, &registry)
            .unwrap_err()
            .to_string()
            .contains("no solvers")
    );
    assert!(!config.output.exists());
    registry
        .register("valid", || Box::new(FixtureSolver))
        .unwrap();

    config.solvers.push("valid".to_owned());
    assert!(
        run(&config, &registry)
            .unwrap_err()
            .to_string()
            .contains("on its own")
    );
    config.solvers = vec!["unknown".to_owned()];
    assert!(
        run(&config, &registry)
            .unwrap_err()
            .to_string()
            .contains("unknown solver")
    );
    config.solvers = vec!["valid".to_owned()];
    assert!(
        run(&config, &registry)
            .unwrap_err()
            .to_string()
            .contains("no direct JSON")
    );

    config.input = temp.path().join("input.json");
    fs::write(&config.input, INPUT).unwrap();
    config.output = config.input.clone();
    assert!(
        run(&config, &registry)
            .unwrap_err()
            .to_string()
            .contains("create CSV")
    );
    assert_eq!(fs::read_to_string(&config.input).unwrap(), INPUT);
}
