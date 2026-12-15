use std::error::Error;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use gltech_rust_check::benchmark::runner::{self as bench, BenchConfig, BenchOptions};
use gltech_rust_check::benchmark::solver;
use gltech_rust_check::contest::io::{ExportError, export_official, read_official};
use gltech_rust_check::contest::rules::{self as contest_rules, Profile, ScoringMode};
use gltech_rust_check::layout::input::{read_instance_with_profile, read_solution};
use gltech_rust_check::validation::evaluate::{
    Metrics, PenaltyScore, ScoreOutcome, evaluate, penalty_score, score_report,
};
use gltech_rust_check::validation::validate::{SetDiagnostics, inspect_internal, inspect_official};
use serde::Serialize;
use serde_json::json;

#[derive(Parser)]
#[command(
    version,
    about = "Validate, evaluate and benchmark fabric cutting layouts"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Validate input geometry and print a reusable instance JSON.
    Normalize {
        input: PathBuf,
        #[arg(long, value_enum, default_value = "generic")]
        profile: CliProfile,
    },
    /// Check a layout against an instance.
    Validate(LayoutArgs),
    /// Print metrics for a layout that passes validation.
    Evaluate(LayoutArgs),
    /// Validate an internal contest layout and export round-trip-verified submission JSON.
    ExportOfficial {
        #[command(flatten)]
        files: LayoutFiles,
        /// Write to a new file. Defaults to standard output.
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// List registered solver names as JSON.
    ListSolvers,
    /// Run registered solvers and write one CSV row per input and solver.
    Bench {
        /// Input file or directory of JSON files (repeat --input for multiple selections).
        #[arg(long = "input", required = true)]
        inputs: Vec<PathBuf>,
        /// A solver name (repeat for multiple solvers) or all.
        #[arg(long = "solver", required = true)]
        solvers: Vec<String>,
        #[arg(long)]
        seed: u64,
        #[arg(long, default_value_t = contest_rules::MAX_WALL_TIME_MS)]
        time_limit_ms: u64,
        #[arg(long, value_enum, default_value = "contest")]
        profile: CliProfile,
        /// Reserve this part of the remaining budget for work outside the solver.
        #[arg(long, default_value_t = 0)]
        safety_overhead_ms: u64,
        /// Optional Git revision to put in each CSV row.
        #[arg(long)]
        commit: Option<String>,
        /// Optional label to distinguish repeated runs.
        #[arg(long)]
        run_label: Option<String>,
        /// Path to a new CSV file.
        #[arg(long)]
        output: PathBuf,
        /// Save verified official JSON layouts for valid runs under `<output>.layouts/`.
        #[arg(long, default_value_t = false)]
        save_layouts: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum CliProfile {
    Generic,
    Contest,
}

impl From<CliProfile> for Profile {
    fn from(value: CliProfile) -> Self {
        match value {
            CliProfile::Generic => Self::Generic,
            CliProfile::Contest => Self::Contest,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum CliScoring {
    /// Any violation scores the whole test as invalid (default).
    Strict,
    /// Diagnostic only: count sets without detected violations.
    DropInvalid,
}

impl From<CliScoring> for ScoringMode {
    fn from(value: CliScoring) -> Self {
        match value {
            CliScoring::Strict => Self::StrictAllOrNothing,
            CliScoring::DropInvalid => Self::DropInvalidSets,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum LayoutFormat {
    Internal,
    Official,
}

#[derive(Args)]
struct LayoutArgs {
    #[command(flatten)]
    files: LayoutFiles,
    #[arg(long, value_enum, default_value = "generic")]
    profile: CliProfile,
    #[arg(long, value_enum, default_value = "internal")]
    format: LayoutFormat,
    /// How `evaluate` scores a layout with violations.
    #[arg(long, value_enum, default_value = "strict")]
    scoring_mode: CliScoring,
}

#[derive(Args)]
struct LayoutFiles {
    #[arg(
        value_name = "INPUT",
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    input_file: Option<PathBuf>,
    #[arg(
        value_name = "SOLUTION",
        required_unless_present = "solution",
        conflicts_with = "solution"
    )]
    solution_file: Option<PathBuf>,
    #[arg(long, requires = "solution")]
    input: Option<PathBuf>,
    #[arg(long, requires = "input")]
    solution: Option<PathBuf>,
}

impl LayoutFiles {
    fn paths(&self) -> (&Path, &Path) {
        (
            self.input
                .as_deref()
                .or(self.input_file.as_deref())
                .expect("required input"),
            self.solution
                .as_deref()
                .or(self.solution_file.as_deref())
                .expect("required solution"),
        )
    }
}

#[derive(Serialize)]
struct EvaluationReport {
    validation_status: &'static str,
    #[serde(flatten)]
    metrics: Metrics,
}

#[derive(Serialize)]
struct InvalidReport<'a, E> {
    validation_status: &'static str,
    error: E,
    #[serde(skip_serializing_if = "Option::is_none")]
    set_diagnostics: Option<&'a SetDiagnostics>,
    #[serde(skip_serializing_if = "Option::is_none")]
    score: Option<PenaltyScore>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scoring: Option<ScoreOutcome>,
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}

fn run(command: Command) -> Result<ExitCode, Box<dyn Error>> {
    match command {
        Command::Normalize { input, profile } => {
            print_json(&read_instance_with_profile(&input, profile.into())?)?
        }
        Command::Validate(args) => return check_layout(&args, false),
        Command::Evaluate(args) => return check_layout(&args, true),
        Command::ExportOfficial { files, output } => {
            let (input, solution) = files.paths();
            let instance = read_instance_with_profile(input, Profile::Contest)?;
            let solution = read_solution(solution)?;
            let json = match export_official(&instance, &solution) {
                Ok(json) => json,
                Err(ExportError::Invalid(error)) => {
                    eprintln!("{error}");
                    return Ok(ExitCode::FAILURE);
                }
                Err(error) => return Err(error.into()),
            };
            if let Some(output) = output {
                let mut file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(output)?;
                file.write_all(json.as_bytes())?;
            } else {
                let mut out = io::stdout().lock();
                writeln!(out, "{json}")?;
                out.flush()?;
            }
        }
        Command::ListSolvers => {
            let registry = solver::registry();
            print_json(&registry.names().collect::<Vec<_>>())?;
        }
        Command::Bench {
            inputs,
            solvers,
            seed,
            time_limit_ms,
            profile,
            safety_overhead_ms,
            commit,
            run_label,
            output,
            save_layouts,
        } => {
            let mut iter = inputs.into_iter();
            let input = iter.next().expect("clap required = true guarantees at least one --input");
            let extra_inputs: Vec<PathBuf> = iter.collect();
            let config = BenchConfig {
                input,
                output,
                solvers,
                seed,
                time_limit_ms,
            };
            let options = BenchOptions {
                profile: profile.into(),
                safety_overhead_ms,
                commit,
                run_label,
                save_layouts,
                extra_inputs,
            };
            let summary = bench::run_with_options(&config, &solver::registry(), &options)?;
            eprintln!(
                "Wrote {} runs ({} failed) to {}",
                summary.runs,
                summary.failed,
                config.output.display()
            );
            print_json(&summary)?;
            if summary.failed > 0 {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn check_layout(args: &LayoutArgs, score: bool) -> Result<ExitCode, Box<dyn Error>> {
    let (input, solution) = args.files.paths();
    let instance = read_instance_with_profile(input, args.profile.into())?;
    let report = match args.format {
        LayoutFormat::Internal => {
            read_solution(solution).map(|solution| inspect_internal(&instance, &solution))
        }
        LayoutFormat::Official => {
            read_official(solution).map(|solution| inspect_official(&instance, &solution))
        }
    };
    let report = match report {
        Ok(report) => report,
        Err(error) => {
            print_json(&InvalidReport {
                validation_status: "invalid",
                error,
                set_diagnostics: None,
                score: score.then(|| penalty_score(&instance)),
                scoring: None,
            })?;
            return Ok(ExitCode::FAILURE);
        }
    };
    let mode = ScoringMode::from(args.scoring_mode);
    let scoring = (score && mode != ScoringMode::StrictAllOrNothing && report.result.is_err())
        .then(|| score_report(&instance, &report, mode).ok())
        .flatten();
    match report.result {
        Ok(layout) => {
            if score {
                match evaluate(&layout) {
                    Ok(metrics) => print_json(&EvaluationReport {
                        validation_status: "valid",
                        metrics,
                    })?,
                    Err(error) => {
                        print_json(
                            &json!({ "validation_status": "valid", "status": "evaluation_error", "error": error.to_string(), "score": penalty_score(&instance) }),
                        )?;
                        return Ok(ExitCode::FAILURE);
                    }
                }
            } else {
                print_json(&json!({ "validation_status": "valid" }))?;
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(error) => {
            print_json(&InvalidReport {
                validation_status: "invalid",
                error,
                set_diagnostics: Some(&report.diagnostics),
                score: score.then(|| penalty_score(&instance)),
                scoring,
            })?;
            Ok(ExitCode::FAILURE)
        }
    }
}

fn print_json(value: &impl Serialize) -> Result<(), Box<dyn Error>> {
    let mut out = io::stdout().lock();
    serde_json::to_writer_pretty(&mut out, value)?;
    writeln!(out)?;
    out.flush()?;
    Ok(())
}
