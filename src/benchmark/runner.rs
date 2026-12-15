use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::solver::{Registry, SolveError, SolveOptions, SolverFactory};
use crate::contest::io::{encode_validated, parse_official};
use crate::contest::rules::{MAX_WALL_TIME_MS, Profile};
use crate::layout::input::read_instance_with_profile;
use crate::layout::model::{Instance, Solution};
use crate::validation::evaluate::{
    Metrics, SCORE_POLICY, WasteTotal, compare_waste_totals, evaluate, penalty_score,
};
use crate::validation::validate::{
    ValidatedLayout, ValidationReport, inspect_internal, inspect_official,
};

pub struct BenchConfig {
    pub input: PathBuf,
    pub output: PathBuf,
    pub solvers: Vec<String>,
    pub seed: u64,
    pub time_limit_ms: u64,
}

#[derive(Debug, Default)]
pub struct BenchOptions {
    pub profile: Profile,
    pub safety_overhead_ms: u64,
    pub commit: Option<String>,
    pub run_label: Option<String>,
    pub save_layouts: bool,
    pub extra_inputs: Vec<PathBuf>,
}

#[derive(Debug, Default, Serialize)]
pub struct BenchSummary {
    pub runs: usize,
    pub failed: usize,
    pub solvers: BTreeMap<String, SolverSummary>,
    /// Solvers ordered by total official WA; totals closer than 0.01 mm² share a rank.
    pub ranking: Vec<RankEntry>,
}

#[derive(Debug, Serialize)]
pub struct RankEntry {
    pub rank: usize,
    pub solver: String,
    pub total_waste_area_mm2: f64,
}

#[derive(Debug, Default, Serialize)]
pub struct SolverSummary {
    pub status_counts: BTreeMap<&'static str, usize>,
    pub scored_inputs: usize,
    pub total_waste_area_mm2: Option<f64>,
    pub strict_valid_rate: f64,
    pub timeout_rate: f64,
    /// Sets in strictly valid, on-time layouts. Failed runs contribute 0.
    pub total_complete_sets: usize,
    /// Mean of occupied/sheet area over all inputs; failed runs contribute 0.
    pub mean_utilization_ratio: Option<f64>,
    pub solve_ms_mean: Option<f64>,
    pub solve_ms_median: Option<f64>,
    pub solve_ms_max: Option<f64>,
    /// Runs that exceeded the soft deadline (the solver was not interrupted).
    pub overrun_runs: usize,
}

#[derive(Default)]
struct SolverStats {
    solve_ms: Vec<f64>,
    utilization_sum: f64,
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
    safety_overhead_ms: u64,
    solver_budget_ms: Option<f64>,
    profile: Profile,
    timing_mode: &'static str,
    package_version: &'static str,
    build_mode: &'static str,
    commit: Option<&'a str>,
    run_label: Option<&'a str>,
    parse_ms: f64,
    solve_ms: Option<f64>,
    solver_elapsed_ms: Option<f64>,
    validate_ms: Option<f64>,
    serialize_ms: Option<f64>,
    evaluate_ms: Option<f64>,
    wall_time_ms: f64,
    attributed_local_ms: f64,
    complete_sets: Option<usize>,
    set_area_mm2: Option<f64>,
    waste_area_mm2: Option<f64>,
    utilization_ratio: Option<f64>,
    utilization_pct: Option<f64>,
    used_length_mm: Option<f64>,
    end_remnant_area_mm2: Option<f64>,
    score_policy: &'static str,
    score_waste_area_mm2: Option<f64>,
    submitted_sets: Option<usize>,
    sets_without_detected_violations: Option<usize>,
    incumbent_complete_sets: Option<usize>,
    incumbent_path: Option<String>,
    incumbent_save_error: Option<String>,
    first_valid_ms: Option<f64>,
    incumbent_found_ms: Option<f64>,
    overrun_ms: Option<f64>,
    late_valid: Option<bool>,
    late_complete_sets: Option<usize>,
    late_waste_area_mm2: Option<f64>,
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

    fn score(&mut self, metrics: Metrics) {
        self.submitted_sets = Some(metrics.complete_sets);
        self.sets_without_detected_violations = Some(metrics.complete_sets);
        self.complete_sets = Some(metrics.complete_sets);
        self.set_area_mm2 = Some(metrics.set_area_mm2);
        self.waste_area_mm2 = Some(metrics.waste_area_mm2);
        self.utilization_ratio = Some(metrics.utilization_ratio);
        self.utilization_pct = Some(metrics.utilization_pct);
        self.used_length_mm = Some(metrics.used_length_mm);
        self.end_remnant_area_mm2 = Some(metrics.end_remnant_area_mm2);
        self.score_waste_area_mm2 = self.waste_area_mm2;
    }
}

pub fn run(config: &BenchConfig, registry: &Registry) -> Result<BenchSummary, BenchError> {
    run_with_options(config, registry, &BenchOptions::default())
}

pub fn run_with_options(
    config: &BenchConfig,
    registry: &Registry,
    options: &BenchOptions,
) -> Result<BenchSummary, BenchError> {
    let selected = registry.select(&config.solvers).map_err(BenchError)?;
    let budget = Duration::from_millis(config.time_limit_ms);
    if budget.is_zero() || Instant::now().checked_add(budget).is_none() {
        return Err(BenchError(
            "time limit must be positive and fit the system clock".to_owned(),
        ));
    }
    if options.profile == Profile::Contest && config.time_limit_ms > MAX_WALL_TIME_MS {
        return Err(BenchError(format!(
            "contest time limit must be at most {MAX_WALL_TIME_MS} ms"
        )));
    }
    let overhead = Duration::from_millis(options.safety_overhead_ms);
    if overhead >= budget {
        return Err(BenchError(
            "safety overhead must be less than the time limit".to_owned(),
        ));
    }
    let mut paths = input_paths(&config.input)?;
    for extra in &options.extra_inputs {
        paths.extend(input_paths(extra)?);
    }
    let total_runs = paths.len() * selected.len();
    let multi_solver = selected.len() > 1;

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
    let mut totals = BTreeMap::<_, WasteTotal>::new();
    let mut stats = BTreeMap::<String, SolverStats>::new();

    for path in paths {
        let started = Instant::now();
        let instance = read_instance_with_profile(&path, options.profile);
        let parse_time = started.elapsed();
        let input = path.to_string_lossy();
        let raw_name = path
            .file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_else(|| input.as_ref().into());
        let file_label = match raw_name.split_once('-') {
            Some((prefix, rest))
                if prefix.len() >= 10 && prefix.bytes().all(|b| b.is_ascii_digit()) =>
            {
                rest
            }
            _ => raw_name.as_ref(),
        };
        for &(name, factory) in &selected {
            let run_index = summary.runs + 1;
            let prefix = if multi_solver {
                format!("[{run_index}/{total_runs}] {file_label} ({name}) ...")
            } else {
                format!("[{run_index}/{total_runs}] {file_label} ...")
            };
            eprintln!("{prefix}");
            let started = Instant::now();
            let mut row = Row {
                input: &input,
                solver: name,
                seed: config.seed,
                budget_ms: config.time_limit_ms,
                safety_overhead_ms: options.safety_overhead_ms,
                profile: options.profile,
                timing_mode: "shared_input_local",
                package_version: env!("CARGO_PKG_VERSION"),
                build_mode: if cfg!(debug_assertions) {
                    "debug"
                } else {
                    "release"
                },
                commit: options
                    .commit
                    .as_deref()
                    .or(option_env!("GLTECH_BUILD_COMMIT")),
                run_label: options.run_label.as_deref(),
                parse_ms: milliseconds(parse_time),
                score_policy: SCORE_POLICY,
                status: "ok",
                validation_status: "skipped",
                ..Row::default()
            };
            let mut incumbent = None;
            match &instance {
                Ok(instance) => {
                    row.score_waste_area_mm2 = Some(penalty_score(instance).waste_area_mm2);
                    let solver_budget = (budget - overhead).saturating_sub(parse_time);
                    incumbent = run_solver(instance, config.seed, solver_budget, factory, &mut row);
                }
                Err(error) => row.fail("input_error", error.code, error.to_string()),
            }
            let wall_time = started.elapsed();
            row.wall_time_ms = milliseconds(wall_time);
            row.attributed_local_ms = milliseconds(parse_time + wall_time);
            if instance.is_ok() && row.status != "timeout" && parse_time + wall_time > budget {
                row.fail(
                    "timeout",
                    "deadline_exceeded",
                    "attributed local processing exceeded the test budget",
                );
            }
            if let Some(incumbent) = incumbent {
                let ordinal = summary.runs + 1;
                if row.status == "ok" {
                    row.score(incumbent.metrics);
                    if options.save_layouts {
                        save_artifact(&config.output, ".layouts", ordinal, &incumbent.json)
                            .map_err(|error| BenchError::at(&config.output, "save layout", error))?;
                    }
                } else {
                    row.incumbent_complete_sets = Some(incumbent.metrics.complete_sets);
                    match save_artifact(&config.output, ".incumbents", ordinal, &incumbent.json) {
                        Ok(path) => row.incumbent_path = Some(path.to_string_lossy().into_owned()),
                        Err(error) => row.incumbent_save_error = Some(error.to_string()),
                    }
                }
            }
            csv.serialize(&row)
                .map_err(|error| BenchError::at(&config.output, "write CSV", error))?;
            csv.flush()
                .map_err(|error| BenchError::at(&config.output, "flush CSV", error))?;
            let sets_str = row.complete_sets.unwrap_or(0);
            let used_str = row
                .utilization_pct
                .map_or_else(|| "0.00".to_owned(), |v| format!("{v:.2}"));
            let waste_val = row
                .score_waste_area_mm2
                .or(row.waste_area_mm2)
                .unwrap_or(0.0);
            let waste_str = format_commas(waste_val, 2);
            let elapsed_val = row
                .solver_elapsed_ms
                .or(row.solve_ms)
                .unwrap_or(row.wall_time_ms);
            let elapsed_str = format_commas(elapsed_val, 2);
            if row.status == "ok" {
                eprintln!(
                    "{prefix} {sets_str} sets | {used_str}% used | {waste_str} mm2 waste | {elapsed_str} ms"
                );
            } else {
                eprintln!(
                    "{prefix} [{}] {sets_str} sets | {used_str}% used | {waste_str} mm2 waste | {elapsed_str} ms",
                    row.status.to_uppercase()
                );
            }
            summary.runs += 1;
            summary.failed += usize::from(row.status != "ok");
            let solver = summary.solvers.entry(name.to_owned()).or_default();
            *solver.status_counts.entry(row.status).or_default() += 1;
            if instance.is_ok() {
                let stat = stats.entry(name.to_owned()).or_default();
                let on_time = row.status == "ok";
                stat.utilization_sum += if on_time {
                    row.utilization_ratio.unwrap_or(0.0)
                } else {
                    0.0
                };
                solver.total_complete_sets += if on_time {
                    row.complete_sets.unwrap_or(0)
                } else {
                    0
                };
                solver.overrun_runs += usize::from(row.overrun_ms.is_some_and(|ms| ms > 0.0));
                if let Some(ms) = row.solve_ms {
                    stat.solve_ms.push(ms);
                }
            }
            if let Some(score) = row.score_waste_area_mm2 {
                let total = totals.entry(name).or_default();
                total.add(score);
                solver.total_waste_area_mm2 = Some(total.total());
                solver.scored_inputs += 1;
            }
        }
    }

    csv.flush()
        .map_err(|error| BenchError::at(&config.output, "flush CSV", error))?;
    for (name, solver) in &mut summary.solvers {
        let runs = solver.status_counts.values().sum::<usize>() as f64;
        solver.strict_valid_rate = *solver.status_counts.get("ok").unwrap_or(&0) as f64 / runs;
        solver.timeout_rate = *solver.status_counts.get("timeout").unwrap_or(&0) as f64 / runs;
        if let Some(stat) = stats.get_mut(name) {
            if solver.scored_inputs > 0 {
                solver.mean_utilization_ratio =
                    Some(stat.utilization_sum / solver.scored_inputs as f64);
            }
            stat.solve_ms.sort_by(f64::total_cmp);
            if let (Some(&max), true) = (stat.solve_ms.last(), !stat.solve_ms.is_empty()) {
                let count = stat.solve_ms.len();
                solver.solve_ms_max = Some(max);
                solver.solve_ms_mean = Some(stat.solve_ms.iter().sum::<f64>() / count as f64);
                solver.solve_ms_median = Some(if count % 2 == 1 {
                    stat.solve_ms[count / 2]
                } else {
                    (stat.solve_ms[count / 2 - 1] + stat.solve_ms[count / 2]) / 2.0
                });
            }
        }
    }
    summary.ranking = rank_solvers(&summary.solvers);
    Ok(summary)
}

fn rank_solvers(solvers: &BTreeMap<String, SolverSummary>) -> Vec<RankEntry> {
    let mut scored: Vec<_> = solvers
        .iter()
        .filter_map(|(name, solver)| Some((name, solver.total_waste_area_mm2?)))
        .collect();
    scored.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut ranking: Vec<RankEntry> = Vec::with_capacity(scored.len());
    for (index, (name, total)) in scored.into_iter().enumerate() {
        let rank = match ranking.last() {
            Some(previous)
                if compare_waste_totals(previous.total_waste_area_mm2, total).is_eq() =>
            {
                previous.rank
            }
            _ => index + 1,
        };
        ranking.push(RankEntry {
            rank,
            solver: name.clone(),
            total_waste_area_mm2: total,
        });
    }
    ranking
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
) -> Option<Candidate> {
    let started = Instant::now();
    row.solver_budget_ms = Some(milliseconds(budget));
    if budget.is_zero() {
        row.fail(
            "timeout",
            "deadline_exceeded",
            "parsing and reserved overhead exhausted the test budget",
        );
        return None;
    }
    let Some(deadline) = started.checked_add(budget) else {
        row.fail(
            "solver_error",
            "invalid_deadline",
            "deadline no longer fits the system clock",
        );
        return None;
    };
    let mut incumbent = None;
    let mut stages = StageTimes::default();
    let attempt = catch_unwind(AssertUnwindSafe(|| {
        let mut publish = |solution: &Solution| {
            if Instant::now() <= deadline
                && let Ok(candidate) = verify_candidate(instance, solution, &mut stages, row)
            {
                retain_best(&mut incumbent, candidate, row, started);
            }
        };
        factory().solve_with_incumbent(instance, SolveOptions { seed, deadline }, &mut publish)
    }));
    let elapsed = started.elapsed();
    row.solver_elapsed_ms = Some(milliseconds(elapsed));
    row.solve_ms = Some(milliseconds(elapsed.saturating_sub(stages.total())));
    row.overrun_ms = Some(milliseconds(elapsed.saturating_sub(budget)));
    if elapsed > budget
        && let Ok(Ok(solution)) = &attempt
    {
        // The deadline is soft: the late result is scored on the side only.
        let mut scratch_row = Row::default();
        let mut scratch_stages = StageTimes::default();
        match verify_candidate(instance, solution, &mut scratch_stages, &mut scratch_row) {
            Ok(candidate) => {
                row.late_valid = Some(true);
                row.late_complete_sets = Some(candidate.metrics.complete_sets);
                row.late_waste_area_mm2 = Some(candidate.metrics.waste_area_mm2);
            }
            Err(_) => row.late_valid = Some(false),
        }
    }
    if elapsed > budget || matches!(attempt, Ok(Err(SolveError::Timeout))) {
        row.fail(
            "timeout",
            "deadline_exceeded",
            "solver reached its deadline",
        );
    } else {
        match attempt {
            Ok(Ok(solution)) => match verify_candidate(instance, &solution, &mut stages, row) {
                Ok(candidate) => {
                    row.validation_status = "valid";
                    retain_best(&mut incumbent, candidate, row, started);
                }
                Err((status, code, message)) => {
                    row.validation_status = match status {
                        "invalid_layout" => "invalid",
                        _ => "valid",
                    };
                    row.fail(status, code, message);
                }
            },
            Ok(Err(error)) => row.fail("solver_error", "solve_failed", error.to_string()),
            Err(panic) => {
                let message = panic
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| panic.downcast_ref::<&str>().copied())
                    .unwrap_or("solver panicked");
                row.fail("solver_error", "solver_panic", message);
            }
        }
    }
    row.validate_ms = stages.validate.map(milliseconds);
    row.serialize_ms = stages.serialize.map(milliseconds);
    row.evaluate_ms = stages.evaluate.map(milliseconds);
    incumbent
}

struct Candidate {
    metrics: Metrics,
    json: String,
}

fn retain_best(
    incumbent: &mut Option<Candidate>,
    candidate: Candidate,
    row: &mut Row<'_>,
    started: Instant,
) {
    let found_ms = milliseconds(started.elapsed());
    row.first_valid_ms.get_or_insert(found_ms);
    if incumbent.as_ref().is_none_or(|best| {
        candidate.metrics.complete_sets > best.metrics.complete_sets
            || (candidate.metrics.complete_sets == best.metrics.complete_sets
                && candidate.metrics.used_length_mm < best.metrics.used_length_mm - 1e-6)
    }) {
        *incumbent = Some(candidate);
        row.incumbent_found_ms = Some(found_ms);
    }
}

#[derive(Default)]
struct StageTimes {
    validate: Option<Duration>,
    serialize: Option<Duration>,
    evaluate: Option<Duration>,
}

impl StageTimes {
    fn total(&self) -> Duration {
        self.validate.unwrap_or_default()
            + self.serialize.unwrap_or_default()
            + self.evaluate.unwrap_or_default()
    }
}

type CandidateError = (&'static str, &'static str, String);

fn verify_candidate(
    instance: &Instance,
    solution: &Solution,
    stages: &mut StageTimes,
    row: &mut Row<'_>,
) -> Result<Candidate, CandidateError> {
    let started = Instant::now();
    let report = inspect_internal(instance, solution);
    *stages.validate.get_or_insert(Duration::ZERO) += started.elapsed();
    check_report(report, row)?;

    let started = Instant::now();
    let encoded = encode_validated(instance, solution);
    *stages.serialize.get_or_insert(Duration::ZERO) += started.elapsed();
    let json = encoded.map_err(|error| {
        (
            "evaluation_error",
            "serialization_failed",
            error.to_string(),
        )
    })?;

    let started = Instant::now();
    let report = parse_official(Path::new("<candidate>"), &json)
        .map(|submission| inspect_official(instance, &submission));
    *stages.validate.get_or_insert(Duration::ZERO) += started.elapsed();
    let report = report.map_err(|error| ("invalid_layout", error.code, error.to_string()))?;
    let layout = check_report(report, row)?;

    let started = Instant::now();
    let result = evaluate(&layout);
    *stages.evaluate.get_or_insert(Duration::ZERO) += started.elapsed();
    let metrics =
        result.map_err(|error| ("evaluation_error", "invalid_metrics", error.to_string()))?;
    Ok(Candidate { metrics, json })
}

fn check_report<'a>(
    report: ValidationReport<'a>,
    row: &mut Row<'_>,
) -> Result<ValidatedLayout<'a>, CandidateError> {
    row.submitted_sets = Some(report.diagnostics.submitted_sets);
    row.sets_without_detected_violations =
        Some(report.diagnostics.sets_without_detected_violations);
    report
        .result
        .map_err(|error| ("invalid_layout", error.code, error.to_string()))
}

fn save_artifact(
    output: &Path,
    suffix: &str,
    ordinal: usize,
    json: &str,
) -> Result<PathBuf, std::io::Error> {
    let mut directory = output.as_os_str().to_owned();
    directory.push(suffix);
    let directory = PathBuf::from(directory);
    fs::create_dir_all(&directory)?;
    let path = directory.join(format!("run-{ordinal}.json"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    file.write_all(json.as_bytes())?;
    Ok(path)
}

fn format_commas(value: f64, decimals: usize) -> String {
    let raw = format!("{value:.decimals$}");
    let (sign, rest) = if let Some(stripped) = raw.strip_prefix('-') {
        ("-", stripped)
    } else {
        ("", raw.as_str())
    };
    let (int_part, frac_part) = match rest.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (rest, None),
    };
    let mut with_commas = String::with_capacity(int_part.len() + int_part.len() / 3 + 1);
    for (idx, ch) in int_part.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            with_commas.push(',');
        }
        with_commas.push(ch);
    }
    let formatted_int: String = with_commas.chars().rev().collect();
    match frac_part {
        Some(frac) => format!("{sign}{formatted_int}.{frac}"),
        None => format!("{sign}{formatted_int}"),
    }
}

fn milliseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}
