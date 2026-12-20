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
        vec![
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
        ]
    );

    for name in names {
        if name == "packingsolver"
            && !gltech_rust_check::solvers::packingsolver::is_packingsolver_available()
        {
            continue;
        }
        let mut solver = match name.as_str() {
            "shelf" => Box::new(gltech_rust_check::solvers::ShelfSolver)
                as Box<dyn gltech_rust_check::solver::Solver>,
            "maxrects_bssf" => Box::new(gltech_rust_check::solvers::MaxRectsSolver),
            "greedy" => Box::new(gltech_rust_check::solvers::GreedySolver),
            "hpfn" => Box::new(gltech_rust_check::solvers::HpfnSolver),
            "hybrid" => Box::new(gltech_rust_check::solvers::HybridSolver),
            "blf" => Box::new(gltech_rust_check::solvers::BlfSolver),
            "blf_multistart" => Box::new(gltech_rust_check::solvers::BlfMultiStartSolver),
            "blf_nfp" => Box::new(gltech_rust_check::solvers::BlfNfpSolver),
            "sparrow" => Box::new(gltech_rust_check::solvers::SparrowSolver),
            "packingsolver" => Box::new(gltech_rust_check::solvers::PackingSolver),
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
fn blf_respects_generic_allowed_angles_and_defects() {
    let json = r#"{
        "L": 10,
        "W": 5,
        "allowed_angles": [90],
        "defects": [{"x": 0, "y": 0, "w": 2, "h": 2}],
        "pieces": [{"id": "square", "quantity": 1, "vertices": [[0,0],[2,0],[2,2],[0,2]]}]
    }"#;
    let instance =
        parse_instance_with_profile(Path::new("generic.json"), json, Profile::Generic).unwrap();
    let mut solver = gltech_rust_check::solvers::BlfSolver;
    let solution = solver
        .solve(
            &instance,
            SolveOptions {
                seed: 1,
                deadline: Instant::now() + Duration::from_secs(2),
            },
        )
        .unwrap();

    assert!(!solution.sets.is_empty());
    assert!(
        solution
            .sets
            .iter()
            .flat_map(|set| &set.placements)
            .all(|placement| (placement.rotation_deg - 90.0).abs() < 1e-8)
    );
    gltech_rust_check::validate::validate(&instance, &solution).unwrap();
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

    let mut maxrects = gltech_rust_check::solvers::MaxRectsSolver;
    let mut blf = gltech_rust_check::solvers::BlfSolver;

    let maxrects_sol = maxrects.solve(&instance, options).unwrap();
    let blf_sol = blf.solve(&instance, options).unwrap();

    verify_internal_roundtrip(&instance, &maxrects_sol).unwrap();
    verify_internal_roundtrip(&instance, &blf_sol).unwrap();
    assert!(
        blf_sol.sets.len() > maxrects_sol.sets.len(),
        "blf ({}) should strictly beat AABB maxrects ({}) on interlocking L-shapes",
        blf_sol.sets.len(),
        maxrects_sol.sets.len()
    );

    let budget = Duration::from_millis(200);
    let started = Instant::now();
    let _ = blf
        .solve(
            &instance,
            SolveOptions {
                seed: 7,
                deadline: started + budget,
            },
        )
        .unwrap();
    assert!(started.elapsed() <= budget);
}

#[test]
fn multistart_is_deterministic_for_same_seed_and_respects_short_deadline() {
    let bounded_json = r#"{
        "L": 6000,
        "W": 1500,
        "pieces": [
            {"id": "A", "quantity": 2, "vertices": [[0,0],[900,0],[900,400],[350,400],[350,800],[0,800]]},
            {"id": "B", "quantity": 1, "radius": 250}
        ]
    }"#;
    let bounded =
        parse_instance_with_profile(Path::new("bounded.json"), bounded_json, Profile::Contest)
            .unwrap();

    let run = |instance: &_, seed, ms| {
        let mut solver = gltech_rust_check::solvers::BlfMultiStartSolver;
        solver
            .solve(
                instance,
                SolveOptions {
                    seed,
                    deadline: Instant::now() + Duration::from_millis(ms),
                },
            )
            .unwrap()
    };

    let a = run(&bounded, 123, 5_000);
    let b = run(&bounded, 123, 5_000);
    assert_eq!(a.sets.len(), b.sets.len());
    assert_eq!(
        serde_json::to_string(&a).unwrap(),
        serde_json::to_string(&b).unwrap()
    );

    let contest = parse_instance_with_profile(
        Path::new("contest_input.json"),
        CONTEST_INPUT,
        Profile::Contest,
    )
    .unwrap();
    let short = run(&contest, 123, 1);
    verify_internal_roundtrip(&contest, &short).unwrap();
}

#[test]
fn blf_nfp_nests_inside_concave_l_and_u_shapes() {
    // Case A: U-shape pocket (600x600 opening) with a 400x400 square inside a 1005mm strip.
    let u_json = r#"{
        "L": 6000,
        "W": 1500,
        "pieces": [
            {"id": "U1", "quantity": 1, "vertices": [[0,0],[1000,0],[1000,800],[800,800],[800,200],[200,200],[200,800],[0,800]]},
            {"id": "SQ", "quantity": 1, "vertices": [[0,0],[400,0],[400,400],[0,400]]}
        ]
    }"#;
    let u_instance =
        parse_instance_with_profile(Path::new("u_pocket.json"), u_json, Profile::Contest).unwrap();
    let mut nfp = gltech_rust_check::solvers::BlfNfpSolver;
    let u_sol = nfp
        .solve(
            &u_instance,
            SolveOptions {
                seed: 42,
                deadline: Instant::now() + Duration::from_secs(3),
            },
        )
        .unwrap();
    assert!(!u_sol.sets.is_empty());
    // Check that the first set places SQ inside U1's pocket (used_length <= 1005 mm).
    let first_only = gltech_rust_check::layout::model::Solution {
        sets: vec![u_sol.sets[0].clone()],
    };
    let u_report = verify_internal_roundtrip(&u_instance, &first_only).unwrap();
    assert!(
        u_report.metrics.used_length_mm <= 1005.0,
        "expected SQ inside U1 pocket (<=1005mm), got {}",
        u_report.metrics.used_length_mm
    );
    verify_internal_roundtrip(&u_instance, &u_sol).unwrap();

    // Case B: Interlocking L-shapes should strictly beat AABB maxrects_bssf.
    let l_json = r#"{
        "L": 6000,
        "W": 1500,
        "pieces": [
            {"id": "L1", "quantity": 2, "vertices": [[0,0],[1000,0],[1000,300],[300,300],[300,1000],[0,1000]]}
        ]
    }"#;
    let l_instance =
        parse_instance_with_profile(Path::new("l_interlock.json"), l_json, Profile::Contest)
            .unwrap();
    let options = SolveOptions {
        seed: 7,
        deadline: Instant::now() + Duration::from_secs(5),
    };
    let mut maxrects = gltech_rust_check::solvers::MaxRectsSolver;
    let maxrects_sol = maxrects.solve(&l_instance, options).unwrap();
    let nfp_sol = nfp.solve(&l_instance, options).unwrap();
    verify_internal_roundtrip(&l_instance, &nfp_sol).unwrap();
    assert!(
        nfp_sol.sets.len() > maxrects_sol.sets.len(),
        "blf_nfp ({}) should strictly beat maxrects ({})",
        nfp_sol.sets.len(),
        maxrects_sol.sets.len()
    );
}

#[test]
fn blf_nfp_handles_polygon_circle_mix_and_tight_deadline() {
    let mix_json = r#"{
        "L": 6000,
        "W": 1500,
        "pieces": [
            {"id": "P", "quantity": 2, "vertices": [[0,0],[300,0],[300,120],[120,120],[120,300],[0,300]]},
            {"id": "C", "quantity": 2, "radius": 80}
        ]
    }"#;
    let instance =
        parse_instance_with_profile(Path::new("mix.json"), mix_json, Profile::Contest).unwrap();
    let mut nfp = gltech_rust_check::solvers::BlfNfpSolver;
    let sol = nfp
        .solve(
            &instance,
            SolveOptions {
                seed: 42,
                deadline: Instant::now() + Duration::from_secs(3),
            },
        )
        .unwrap();
    assert!(!sol.sets.is_empty());
    verify_internal_roundtrip(&instance, &sol).unwrap();

    // Tight 200ms deadline should return cleanly without exceeding budget or emitting partial sets.
    let budget = Duration::from_millis(200);
    let started = Instant::now();
    let tight = nfp
        .solve(
            &instance,
            SolveOptions {
                seed: 42,
                deadline: started + budget,
            },
        )
        .unwrap();
    assert!(started.elapsed() <= budget);
    verify_internal_roundtrip(&instance, &tight).unwrap();

    // 1ms deadline: immediate exit with valid (possibly empty) solution.
    let tiny = nfp
        .solve(
            &instance,
            SolveOptions {
                seed: 42,
                deadline: Instant::now() + Duration::from_millis(1),
            },
        )
        .unwrap();
    verify_internal_roundtrip(&instance, &tiny).unwrap();
}
