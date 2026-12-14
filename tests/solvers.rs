use std::path::Path;
use std::time::{Duration, Instant};

use gltech_rust_check::contest::io::verify_internal_roundtrip;
use gltech_rust_check::contest::rules::Profile;
use gltech_rust_check::layout::input::parse_instance_with_profile;
use gltech_rust_check::solver::{SolveOptions, Solver, registry};

const CONTEST_INPUT: &str = include_str!("../examples/contest_input.json");

#[test]
fn all_registered_solvers_produce_valid_roundtrip_solutions_on_mixed_contest_input() {
    let instance = parse_instance_with_profile(
        Path::new("contest_input.json"),
        CONTEST_INPUT,
        Profile::Contest,
    )
    .unwrap();
    let reg = registry();
    let names: Vec<_> = reg.names().map(str::to_owned).collect();
    assert_eq!(
        names,
        vec!["blf", "blf_multistart", "greedy", "maxrects_bssf", "shelf"]
    );

    for name in names {
        let mut solver = match name.as_str() {
            "shelf" => Box::new(gltech_rust_check::solvers::ShelfSolver)
                as Box<dyn gltech_rust_check::solver::Solver>,
            "maxrects_bssf" => Box::new(gltech_rust_check::solvers::MaxRectsSolver),
            "greedy" => Box::new(gltech_rust_check::solvers::GreedySolver),
            "blf" => Box::new(gltech_rust_check::solvers::BlfSolver),
            "blf_multistart" => Box::new(gltech_rust_check::solvers::BlfMultiStartSolver),
            other => panic!("unexpected solver {other}"),
        };
        let options = SolveOptions {
            seed: 42,
            deadline: Instant::now() + Duration::from_secs(5),
        };
        let solution = solver.solve(&instance, options).unwrap();
        assert!(
            !solution.sets.is_empty(),
            "solver {name} should pack at least 1 set on mixed example"
        );
        let report = verify_internal_roundtrip(&instance, &solution)
            .unwrap_or_else(|e| panic!("solver {name} failed roundtrip: {e}"));
        assert_eq!(report.metrics.complete_sets, solution.sets.len());
    }
}

#[test]
fn blf_nests_inside_concave_l_shape_better_than_or_equal_to_aabb_baselines() {
    // Two interlocking L-shapes in a tight strip where AABB baselines waste the inner corner.
    let json = r#"{
        "L": 6000,
        "W": 1500,
        "pieces": [
            {"id": "L1", "quantity": 2, "vertices": [[0,0],[1000,0],[1000,300],[300,300],[300,1000],[0,1000]]}
        ]
    }"#;
    let instance =
        parse_instance_with_profile(Path::new("concave.json"), json, Profile::Contest).unwrap();
    let options = SolveOptions {
        seed: 7,
        deadline: Instant::now() + Duration::from_secs(5),
    };

    let mut shelf = gltech_rust_check::solvers::ShelfSolver;
    let mut blf = gltech_rust_check::solvers::BlfSolver;

    let shelf_sol = shelf.solve(&instance, options).unwrap();
    let blf_sol = blf.solve(&instance, options).unwrap();

    verify_internal_roundtrip(&instance, &shelf_sol).unwrap();
    verify_internal_roundtrip(&instance, &blf_sol).unwrap();
    assert!(
        blf_sol.sets.len() >= shelf_sol.sets.len(),
        "blf ({}) should be >= shelf ({})",
        blf_sol.sets.len(),
        shelf_sol.sets.len()
    );
}

#[test]
fn multistart_is_deterministic_for_same_seed_and_respects_short_deadline() {
    let instance = parse_instance_with_profile(
        Path::new("contest_input.json"),
        CONTEST_INPUT,
        Profile::Contest,
    )
    .unwrap();

    let run = |seed, ms| {
        let mut solver = gltech_rust_check::solvers::BlfMultiStartSolver;
        let mut published = Vec::new();
        let sol = solver
            .solve_with_incumbent(
                &instance,
                SolveOptions {
                    seed,
                    deadline: Instant::now() + Duration::from_millis(ms),
                },
                &mut |s| published.push(s.sets.len()),
            )
            .unwrap();
        (sol, published)
    };

    let (a, _) = run(123, 300);
    let (b, _) = run(123, 300);
    assert_eq!(a.sets.len(), b.sets.len());

    let (short, _) = run(123, 1);
    verify_internal_roundtrip(&instance, &short).unwrap();
}
