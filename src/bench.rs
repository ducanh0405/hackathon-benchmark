use std::error::Error;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::panic::catch_unwind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::evaluate::evaluate;
use crate::input::read_instance;
use crate::model::Instance;
use crate::solver::{Registry, SolveError, SolveOptions, SolverFactory};
use crate::validate::validate;

pub struct BenchConfig {
    pub input: PathBuf,
    pub output: PathBuf,
    pub solvers: Vec<String>,
    pub seed: u64,
    pub time_limit_ms: u64,
}

#[derive(Debug, Default)]
pub struct BenchSummary {
    pub runs: usize,
    pub failed: usize,
}

#[derive(Debug)]
pub struct BenchError(String);

impl BenchError {
    fn at(path: &Path, operation: &str, error: impl fmt::Display) -> Self {
        Self(format!("{operation} {}: {error}", path.display()))
    }
}

impl fmt::Display for BenchError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for BenchError {}

#[derive(Default, Serialize)]
struct Row<'a> {
    input: &'a str,
    solver: &'a str,
    seed: u64,
    budget_ms: u64,
    read_normalize_ms: f64,
    solve_ms: Option<f64>,
    validate_evaluate_ms: Option<f64>,
    runtime_ms: f64,
    complete_sets: Option<usize>,
    waste_area_mm2: Option<f64>,
    utilization_pct: Option<f64>,
    used_length_mm: Option<f64>,
    status: &'static str,
    validation_status: &'static str,
    error_code: Option<&'static str>,
    error_message: Option<String>,
}

impl Row<'_> {
    fn fail(&mut self, status: &'static str, code: &'static str, message: impl Into<String>) {
        self.status = status;
        self.error_code = Some(code);
        self.error_message = Some(message.into());
    }
}

pub fn run(config: &BenchConfig, registry: &Registry) -> Result<BenchSummary, BenchError> {
    let selected = registry.select(&config.solvers).map_err(BenchError)?;
    let budget = Duration::from_millis(config.time_limit_ms);
    if budget.is_zero() || Instant::now().checked_add(budget).is_none() {
        return Err(BenchError(
            "time limit must be positive and fit the system clock".to_owned(),
        ));
    }
    let paths = input_paths(&config.input)?;

    if let Some(parent) = config
        .output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .map_err(|error| BenchError::at(parent, "create output directory", error))?;
    }
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&config.output)
        .map_err(|error| BenchError::at(&config.output, "create CSV", error))?;
    let mut csv = csv::Writer::from_writer(file);
    let mut summary = BenchSummary::default();

    for path in paths {
        let started = Instant::now();
        let instance = read_instance(&path);
        let read_normalize_ms = milliseconds(started.elapsed());
        let input = path.to_string_lossy();
        for &(name, factory) in &selected {
            let mut row = Row {
                input: &input,
                solver: name,
                seed: config.seed,
                budget_ms: config.time_limit_ms,
                read_normalize_ms,
                status: "ok",
                validation_status: "skipped",
                ..Row::default()
            };
            match &instance {
                Ok(instance) => run_solver(instance, config.seed, budget, factory, &mut row),
                Err(error) => row.fail("input_error", error.code, error.to_string()),
            }
            row.runtime_ms = row.read_normalize_ms
                + row.solve_ms.unwrap_or_default()
                + row.validate_evaluate_ms.unwrap_or_default();
            csv.serialize(&row)
                .map_err(|error| BenchError::at(&config.output, "write CSV", error))?;
            summary.runs += 1;
            summary.failed += usize::from(row.status != "ok");
        }
    }

    csv.flush()
        .map_err(|error| BenchError::at(&config.output, "flush CSV", error))?;
    Ok(summary)
}

fn input_paths(input: &Path) -> Result<Vec<PathBuf>, BenchError> {
    let metadata =
        fs::metadata(input).map_err(|error| BenchError::at(input, "inspect input", error))?;
    if metadata.is_file() {
        return Ok(vec![input.to_owned()]);
    }
    if !metadata.is_dir() {
        return Err(BenchError(format!(
            "{} is neither a file nor a directory",
            input.display()
        )));
    }

    let mut paths = Vec::new();
    let entries =
        fs::read_dir(input).map_err(|error| BenchError::at(input, "list inputs", error))?;
    for entry in entries {
        let entry = entry.map_err(|error| BenchError::at(input, "list inputs", error))?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        {
            let kind = entry
                .file_type()
                .map_err(|error| BenchError::at(&path, "inspect input", error))?;
            if kind.is_file() || kind.is_symlink() {
                paths.push(path);
            }
        }
    }
    if paths.is_empty() {
        return Err(BenchError(format!(
            "{} contains no direct JSON files",
            input.display()
        )));
    }
    paths.sort_unstable();
    Ok(paths)
}

fn run_solver(
    instance: &Instance,
    seed: u64,
    budget: Duration,
    factory: SolverFactory,
    row: &mut Row<'_>,
) {
    let started = Instant::now();
    let Some(deadline) = started.checked_add(budget) else {
        row.fail(
            "solver_error",
            "invalid_deadline",
            "deadline no longer fits the system clock",
        );
        return;
    };
    let attempt = catch_unwind(|| factory().solve(instance, SolveOptions { seed, deadline }));
    let elapsed = started.elapsed();
    row.solve_ms = Some(milliseconds(elapsed));
    if elapsed > budget || matches!(attempt, Ok(Err(SolveError::Timeout))) {
        row.fail(
            "timeout",
            "deadline_exceeded",
            "solver reached its deadline",
        );
        return;
    }
    let solution = match attempt {
        Ok(Ok(solution)) => solution,
        Ok(Err(error)) => {
            row.fail("solver_error", "solve_failed", error.to_string());
            return;
        }
        Err(panic) => {
            let message = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("solver panicked");
            row.fail("solver_error", "solver_panic", message);
            return;
        }
    };

    let started = Instant::now();
    match validate(instance, &solution) {
        Ok(layout) => {
            row.validation_status = "valid";
            match evaluate(&layout) {
                Ok(metrics) => {
                    row.complete_sets = Some(metrics.complete_sets);
                    row.waste_area_mm2 = Some(metrics.waste_area_mm2);
                    row.utilization_pct = Some(metrics.utilization_pct);
                    row.used_length_mm = Some(metrics.used_length_mm);
                }
                Err(error) => row.fail("evaluation_error", "non_finite_metrics", error.to_string()),
            }
        }
        Err(error) => {
            row.validation_status = "invalid";
            row.fail("invalid_layout", error.code, error.to_string());
        }
    }
    row.validate_evaluate_ms = Some(milliseconds(started.elapsed()));
}

fn milliseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}
