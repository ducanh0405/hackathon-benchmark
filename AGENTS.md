# Repository Guidelines

## Project Structure

`gltech_rust_check` is a Rust 2024 crate for benchmarking fabric cutting layouts. `src/main.rs` defines the CLI, and `src/lib.rs` exposes the library modules. Keep input parsing and data models in `src/layout/`, geometry and scoring in `src/validation/`, contest rules and submission I/O in `src/contest/`, and the runner and solver registry in `src/benchmark/`. `examples/` has generic and contest smoke fixtures. Keep the training dataset outside Git or under the ignored `data/` directory.

Git ignores build output, local datasets, and reports under `results/`. Use `cargo run -- evaluate examples/input.json examples/solution.json --profile generic` for a local smoke test. Use the contest profile and official format when checking a submission.

## Build and Development Commands

Run these commands from the directory containing `Cargo.toml`.

- `cargo check` checks compilation without producing an executable.
- `cargo build` builds the debug binary under `target/debug/`.
- `cargo fmt --check` checks formatting. Use `cargo fmt` to apply fixes.
- `cargo clippy` runs Rust's standard linter.

## Coding Style

Follow rustfmt defaults, including four-space indentation. Use `snake_case` for modules, functions, and variables, `UpperCamelCase` for types, and `SCREAMING_SNAKE_CASE` for constants.

## Testing

Run `cargo test` to execute the standard Rust test harness. Tests in `tests/` exercise geometry, CLI behavior, and CSV output with injected solvers. Mark new cases with `#[test]` and name them for the behavior they verify.

## Commits and Pull Requests

Use a short, descriptive commit subject such as `Validate official circle placements`. In a pull request, describe the behavior change, list the checks you ran, and link a related issue if one exists. For console output changes, include an example of the new output.
