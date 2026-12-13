use std::error::Error;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use gltech_rust_check::bench::{self, BenchConfig};
use gltech_rust_check::evaluate::{Metrics, evaluate};
use gltech_rust_check::input::{read_instance, read_solution};
use gltech_rust_check::solver;
use gltech_rust_check::validate::validate;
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
    Normalize { input: PathBuf },
    /// Check a layout against an instance.
    Validate { input: PathBuf, solution: PathBuf },
    /// Print metrics for a layout that passes validation.
    Evaluate { input: PathBuf, solution: PathBuf },
    /// List registered solver names as JSON.
    ListSolvers,
    /// Run registered solvers and write one CSV row per input and solver.
    Bench {
        /// Input file or directory of JSON files.
        #[arg(long)]
        input: PathBuf,
        /// A solver name (repeat for multiple solvers) or all.
        #[arg(long = "solver", required = true)]
        solvers: Vec<String>,
        #[arg(long)]
        seed: u64,
        #[arg(long)]
        time_limit_ms: u64,
        /// Path to a new CSV file.
        #[arg(long)]
        output: PathBuf,
    },
}

#[derive(Serialize)]
struct EvaluationReport {
    validation_status: &'static str,
    #[serde(flatten)]
    metrics: Metrics,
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
        Command::Normalize { input } => print_json(&read_instance(&input)?)?,
        Command::Validate { input, solution } => return check_layout(&input, &solution, false),
        Command::Evaluate { input, solution } => return check_layout(&input, &solution, true),
        Command::ListSolvers => {
            let registry = solver::registry();
            print_json(&registry.names().collect::<Vec<_>>())?;
        }
        Command::Bench {
            input,
            solvers,
            seed,
            time_limit_ms,
            output,
        } => {
            let config = BenchConfig {
                input,
                output,
                solvers,
                seed,
                time_limit_ms,
            };
            let summary = bench::run(&config, &solver::registry())?;
            eprintln!(
                "Wrote {} runs ({} failed) to {}",
                summary.runs,
                summary.failed,
                config.output.display()
            );
            if summary.failed > 0 {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn check_layout(input: &Path, solution: &Path, score: bool) -> Result<ExitCode, Box<dyn Error>> {
    let instance = read_instance(input)?;
    let solution = read_solution(solution)?;
    match validate(&instance, &solution) {
        Ok(layout) => {
            if score {
                print_json(&EvaluationReport {
                    validation_status: "valid",
                    metrics: evaluate(&layout)?,
                })?;
            } else {
                print_json(&json!({ "validation_status": "valid" }))?;
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(error) => {
            print_json(&json!({ "validation_status": "invalid", "error": error }))?;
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
