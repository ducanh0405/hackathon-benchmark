# Repository Guidelines

## Project Structure

`gltech_rust_check` is a Rust 2024 crate for benchmarking fabric cutting layouts. `src/main.rs` defines the CLI, and `src/lib.rs` exposes the input, solver, validation, evaluation, and benchmark modules. Keep shared logic in the library. `examples/` contains an input and layout for smoke tests. Keep the full training dataset outside the repository.

Git ignores new build output under `target/`. The repository already tracks some files there, along with `src/main.exe` and `src/main.pdb`. Review `git status --short` after building and stage source and manifest changes by path.

## Build and Development Commands

Run these commands from the directory containing `Cargo.toml`.

- `cargo check` checks compilation without producing an executable.
- `cargo build` builds the debug binary under `target/debug/`.
- `cargo run -- evaluate examples/input.json examples/solution.json` checks and scores the example layout.
- `cargo fmt --check` checks formatting. Use `cargo fmt` to apply fixes.
- `cargo clippy` runs Rust's standard linter.

## Coding Style

Follow rustfmt defaults, including four-space indentation. Use `snake_case` for modules, functions, and variables, `UpperCamelCase` for types, and `SCREAMING_SNAKE_CASE` for constants.

## Testing

Run `cargo test` to execute the standard Rust test harness. Tests in `tests/` exercise geometry, CLI behavior, and CSV output with injected solvers. Mark new cases with `#[test]` and name them for the behavior they verify.

## Commits and Pull Requests

The only commit is `initial commit`. Use a short, descriptive subject such as `Add greeting output test`. In a pull request, describe the behavior change, list the checks you ran, and link a related issue if one exists. For console output changes, include an example of the new output.
