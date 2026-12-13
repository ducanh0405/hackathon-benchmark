use std::cmp::Ordering;
use std::fs;
use std::path::Path;

use gltech_rust_check::contest_io::{export_official, parse_official};
use gltech_rust_check::contest_rules::{self as rules, Profile};
use gltech_rust_check::evaluate::{compare_waste_totals, evaluate, penalty_score};
use gltech_rust_check::input::{parse_instance_with_profile, parse_solution};
use gltech_rust_check::model::{Instance, Point};
use gltech_rust_check::validate::{inspect_official, validate_official};
use serde_json::{Value, json};

const INPUT: &str = include_str!("../examples/contest_input.json");
const SUBMISSION: &str = include_str!("../examples/contest_solution.json");

fn parse_input(json: &str) -> Instance {
    parse_instance_with_profile(Path::new("contest.json"), json, Profile::Contest).unwrap()
}

fn recipe(pieces: Value) -> Value {
    json!({"L":rules::LENGTH_MM,"W":rules::WIDTH_MM,"pieces":pieces})
}

fn piece(id: &str, count: usize, vertices: Value) -> Value {
    json!({"id":id,"quantity":count,"vertices":vertices})
}

fn polygon_placement(id: &str, set: i64, vertices: &[Point]) -> Value {
    json!({"set_id":set,"piece_id":id,"vertices":vertices})
}

fn circle_placement(id: &str, set: i64, center: Point) -> Value {
    json!({"set_id":set,"piece_id":id,"center":center})
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> [Point; 4] {
    [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

fn submission(placements: &[Value]) -> gltech_rust_check::contest_io::OfficialSolution {
    parse_official(
        Path::new("solution.json"),
        &json!({"placements":placements}).to_string(),
    )
    .unwrap()
}

#[test]
fn official_mixed_and_empty_layouts_have_expected_metrics() {
    let instance = parse_input(INPUT);
    assert!((instance.set_area_mm2() - 17_453.981_633_974_483).abs() < 1e-10);
    let result = parse_official(Path::new("solution.json"), SUBMISSION).unwrap();
    let metrics = evaluate(&validate_official(&instance, &result).unwrap()).unwrap();
    assert_eq!(metrics.complete_sets, 1);
    assert!((metrics.waste_area_mm2 - 8_982_546.018_366_026).abs() < 1e-8);
    assert!((metrics.utilization_ratio - 0.001_939_331_292_663_831_4).abs() < 1e-15);
    assert_eq!(metrics.used_length_mm, 310.0);
    assert_eq!(
        metrics.end_remnant_area_mm2,
        (rules::LENGTH_MM - 310.0) * rules::WIDTH_MM
    );

    let empty = evaluate(&validate_official(&instance, &submission(&[])).unwrap()).unwrap();
    assert_eq!(empty.complete_sets, 0);
    assert_eq!(empty.waste_area_mm2, rules::SHEET_AREA_MM2);
    assert_eq!(empty.utilization_ratio, 0.0);
}

#[test]
fn contest_rejects_wrong_dimensions_shape_and_numeric_fields() {
    let mut cases = vec![
        (INPUT.replace("6000", "6001"), "contest_dimension"),
        (INPUT.replace("1500", "1499"), "contest_dimension"),
        (
            INPUT.replace("6000", "6000.00000000000001"),
            "contest_dimension",
        ),
        (INPUT.replace("\"R1\"", "\"C1\""), "duplicate_id"),
        (INPUT.replace("\"R1\"", "\" \""), "empty_id"),
        (
            INPUT.replace("\"quantity\": 2", "\"quantity\": 0"),
            "invalid_quantity",
        ),
        (
            INPUT.replace("[60, 0]", "[60.0000001, 0]"),
            "vertex_precision",
        ),
        (INPUT.replace("[60, 0]", "[1e400, 0]"), "invalid_json"),
        (INPUT.replace(", \"radius\": 50", ""), "invalid_shape"),
        (
            INPUT.replace("\"radius\": 50", "\"radius\": 50, \"vertices\": []"),
            "invalid_shape",
        ),
        (
            INPUT.replace("\"radius\": 50", "\"radius\": null"),
            "invalid_json",
        ),
        (
            INPUT.replace("\"radius\": 50", "\"radius\": 50, \"color\": \"blue\""),
            "invalid_json",
        ),
    ];
    for radius in ["0", "-1", "1.25", "50.0000000000000001"] {
        cases.push((
            INPUT.replace("\"radius\": 50", &format!("\"radius\": {radius}")),
            "invalid_radius",
        ));
    }
    for (json, code) in cases {
        let error = parse_instance_with_profile(Path::new("bad.json"), &json, Profile::Contest)
            .unwrap_err();
        assert_eq!(error.code, code, "{error}");
    }
    let instance = parse_input(
        &INPUT
            .replace("[60, 0]", "[59.999999, 0]")
            .replace("\"radius\": 50", "\"radius\": 5e1"),
    );
    assert!(
        parse_instance_with_profile(
            Path::new("normalized.json"),
            &serde_json::to_string(&instance).unwrap(),
            Profile::Contest
        )
        .is_ok()
    );
}

#[test]
fn contest_enforces_general_limits_and_polygon_winding() {
    let at_limits: Vec<_> = (0..rules::MAX_TYPES)
        .map(|i| json!({"id":i.to_string(),"quantity": if i == 0 { 11 } else { 1 },"radius":1}))
        .collect();
    assert_eq!(
        parse_input(&recipe(json!(at_limits)).to_string())
            .pieces()
            .len(),
        rules::MAX_TYPES
    );
    let mut over_types = at_limits.clone();
    over_types.push(json!({"id":"extra","quantity":1,"radius":1}));
    let mut over_count = at_limits;
    over_count[0]["quantity"] = json!(12);

    let ring = |n: usize| {
        (0..n)
            .map(|index| {
                let angle = std::f64::consts::TAU * index as f64 / n as f64;
                [
                    (100.0 * angle.cos() * 1e6).round() / 1e6,
                    (100.0 * angle.sin() * 1e6).round() / 1e6,
                ]
            })
            .collect::<Vec<_>>()
    };
    parse_input(
        &recipe(json!([piece(
            "p",
            1,
            json!(ring(rules::MAX_POLYGON_VERTICES))
        )]))
        .to_string(),
    );
    for (pieces, code) in [
        (json!(over_types), "too_many_types"),
        (json!(over_count), "too_many_pieces"),
        (
            json!([piece("p", 1, json!([[0, 0], [2, 0]]))]),
            "vertex_count",
        ),
        (
            json!([piece("p", 1, json!(ring(rules::MAX_POLYGON_VERTICES + 1)))]),
            "vertex_count",
        ),
        (
            json!([piece("p", 1, json!([[0, 0], [0, 2], [2, 0]]))]),
            "invalid_polygon",
        ),
        (
            json!([piece("p", 1, json!([[0, 0], [2, 0], [0, 2], [0, 0]]))]),
            "invalid_polygon",
        ),
    ] {
        let error = parse_instance_with_profile(
            Path::new("bad.json"),
            &recipe(pieces).to_string(),
            Profile::Contest,
        )
        .unwrap_err();
        assert_eq!(error.code, code, "{error}");
    }
}

#[test]
fn circles_obey_clearance_boundaries_on_axis_and_diagonal() {
    let instance = parse_input(&recipe(json!([{"id":"c","quantity":2,"radius":1}])).to_string());
    for (delta, accepted) in [
        (0.0, true),
        (-0.5 * rules::EPSILON_MM, true),
        (-2.0 * rules::EPSILON_MM, false),
    ] {
        for diagonal in [false, true] {
            let distance = 2.0 + rules::GAP_MM + delta;
            let [dx, dy] = if diagonal {
                [distance / 2.0_f64.sqrt(); 2]
            } else {
                [distance, 0.0]
            };
            let output = submission(&[
                circle_placement("c", 12, [4.0, 4.0]),
                circle_placement("c", 12, [4.0 + dx, 4.0 + dy]),
            ]);
            let result = validate_official(&instance, &output);
            if accepted {
                assert!(result.is_ok(), "{result:?}");
            } else {
                assert_eq!(result.unwrap_err().code, "insufficient_clearance");
            }
        }
    }
    let touching = submission(&[
        circle_placement("c", 1, [3.0, 3.0]),
        circle_placement("c", 1, [5.0, 3.0]),
    ]);
    assert_eq!(
        validate_official(&instance, &touching).unwrap_err().code,
        "intersection"
    );
}

#[test]
fn circle_bounds_clearance_and_containment_use_true_circles() {
    let circle = parse_input(&recipe(json!([{"id":"c","quantity":1,"radius":5}])).to_string());
    for (center, accepted) in [
        ([5.0, 5.0], true),
        ([5.0 - 0.5 * rules::EPSILON_MM, 5.0], true),
        (
            [rules::LENGTH_MM - 5.0 + 2.0 * rules::EPSILON_MM, 5.0],
            false,
        ),
        (
            [5.0, rules::WIDTH_MM - 5.0 + 2.0 * rules::EPSILON_MM],
            false,
        ),
    ] {
        assert_eq!(
            validate_official(&circle, &submission(&[circle_placement("c", -8, center)])).is_ok(),
            accepted
        );
    }
    let mixed = |radius| {
        parse_input(&recipe(json!([piece("p",1,json!(rect(0.0,0.0,10.0,10.0))),{"id":"c","quantity":1,"radius":radius}])).to_string())
    };
    let square = polygon_placement("p", 42, &rect(1.0, 1.0, 10.0, 10.0));
    for (radius, center) in [(1, [6.0, 6.0]), (8, [8.0, 8.0]), (1, [12.0, 6.0])] {
        let shape = if radius == 8 {
            polygon_placement("p", 42, &rect(3.0, 3.0, 10.0, 10.0))
        } else {
            square.clone()
        };
        let output = submission(&[circle_placement("c", 42, center), shape]);
        assert_eq!(
            validate_official(&mixed(radius), &output).unwrap_err().code,
            "intersection"
        );
    }
    let instance = mixed(1);
    for (delta, accepted) in [
        (0.0, true),
        (-0.5 * rules::EPSILON_MM, true),
        (-2.0 * rules::EPSILON_MM, false),
    ] {
        let offset = (2.0 + delta) / 2.0_f64.sqrt();
        let output = submission(&[
            square.clone(),
            circle_placement("c", 42, [11.0 + offset, 11.0 + offset]),
        ]);
        assert_eq!(validate_official(&instance, &output).is_ok(), accepted);
    }
}

#[test]
fn polygon_clearance_uses_contest_epsilon_and_preserves_concavities() {
    let instance =
        parse_input(&recipe(json!([piece("p", 2, json!(rect(0.0, 0.0, 2.0, 2.0)))])).to_string());
    for (delta, accepted) in [
        (0.0, true),
        (-0.5 * rules::EPSILON_MM, true),
        (-2.0 * rules::EPSILON_MM, false),
    ] {
        let output = submission(&[
            polygon_placement("p", 1, &rect(0.0, 0.0, 2.0, 2.0)),
            polygon_placement("p", 1, &rect(3.0 + delta, 0.0, 2.0, 2.0)),
        ]);
        assert_eq!(validate_official(&instance, &output).is_ok(), accepted);
    }
    let concave = [
        [0.0, 0.0],
        [6.0, 0.0],
        [6.0, 2.0],
        [2.0, 2.0],
        [2.0, 6.0],
        [0.0, 6.0],
    ];
    let instance = parse_input(
        &recipe(json!([
            piece("L", 1, json!(concave)),
            piece("p", 1, json!(rect(0.0, 0.0, 1.0, 1.0)))
        ]))
        .to_string(),
    );
    for (x, y, accepted) in [
        (3.0, 3.0, true),
        (0.5, 3.0, false),
        (0.5, 5.5, false),
        (2.0, 3.0, false),
    ] {
        let output = submission(&[
            polygon_placement("L", 1, &concave),
            polygon_placement("p", 1, &rect(x, y, 1.0, 1.0)),
        ]);
        let result = validate_official(&instance, &output);
        if accepted {
            assert!(result.is_ok());
        } else {
            assert_eq!(result.unwrap_err().code, "intersection");
        }
    }
}

#[test]
fn rigid_fit_rejects_reflection_scaling_wrong_order_and_large_residuals() {
    let points = [[0.0, 0.0], [7.0, 0.0], [3.0, 4.0], [0.0, 2.0]];
    let instance = parse_input(&recipe(json!([piece("p", 1, json!(points))])).to_string());
    let original: Vec<_> = points.iter().map(|&[x, y]| [x + 10.0, y + 10.0]).collect();
    let mut wrong_order = original.clone();
    wrong_order.rotate_left(1);
    let mut perturbed = original.clone();
    perturbed[1][0] += 8.0 * rules::EPSILON_MM;
    let mut fewer = original;
    fewer.pop();
    for (points, code) in [
        (
            points.iter().map(|&[x, y]| [10.0 - x, 10.0 + y]).collect(),
            "rigid_fit",
        ),
        (
            points
                .iter()
                .map(|&[x, y]| [10.0 + 1.01 * x, 10.0 + 1.01 * y])
                .collect(),
            "rigid_fit",
        ),
        (wrong_order, "rigid_fit"),
        (perturbed, "rigid_fit"),
        (fewer, "vertex_count"),
    ] {
        assert_eq!(
            validate_official(
                &instance,
                &submission(&[polygon_placement("p", 1, &points)])
            )
            .unwrap_err()
            .code,
            code
        );
    }
}

#[test]
fn boundary_checks_use_fitted_geometry_even_when_raw_vertices_disagree() {
    let instance =
        parse_input(&recipe(json!([piece("p", 1, json!(rect(0.0, 0.0, 10.0, 10.0)))])).to_string());
    for (translation, stretch, accepted) in [(-0.7, -0.5, true), (-1.1, 0.4, false)] {
        let epsilon = rules::EPSILON_MM;
        let left = (translation + stretch) * epsilon;
        let right = 10.0 + (translation - stretch) * epsilon;
        let points = [[left, 0.0], [right, 0.0], [right, 10.0], [left, 10.0]];
        assert_ne!(
            left >= -epsilon,
            accepted,
            "the raw vertices give the opposite boundary decision"
        );
        let result = validate_official(
            &instance,
            &submission(&[polygon_placement("p", 1, &points)]),
        );
        if accepted {
            assert!(result.is_ok());
        } else {
            assert_eq!(result.unwrap_err().code, "out_of_bounds");
        }
    }
}

#[test]
fn export_preserves_geometry_and_precision_with_wrapped_angles_and_centers() {
    let points = [
        [10.125031, 20.75],
        [13.125031, 20.75],
        [12.0, 22.75],
        [10.125031, 22.75],
    ];
    let instance = parse_input(
        &recipe(json!([piece("p",1,json!(points)),{"id":"c","quantity":1,"radius":1}])).to_string(),
    );
    let anchor = [rules::LENGTH_MM - 7.123_456_789_1, 20.123_456_789_1];
    for angle in [0.0_f64, 90.0, 32.75, -90.0, 450.0] {
        let internal = json!({"sets":[{"placements":[
            {"piece_id":"p","rotation_deg":angle,"translation_mm":anchor},
            {"piece_id":"c","rotation_deg":45.0,"translation_mm":[100.0,100.0]}
        ]}]});
        let internal = parse_solution(Path::new("internal.json"), &internal.to_string()).unwrap();
        let json = export_official(&instance, &internal).unwrap();
        assert!(
            !json.contains("translation_mm")
                && !json.contains("rotation_deg")
                && !json.contains("NaN")
        );
        let decoded = parse_official(Path::new("roundtrip.json"), &json).unwrap();
        let vertices = decoded.placements[0].vertices.as_ref().unwrap();
        let (sin, cos) = angle.to_radians().sin_cos();
        assert_eq!(vertices.len(), points.len());
        assert_eq!(vertices[0], anchor);
        for (&[x, y], &[px, py]) in points.iter().zip(vertices) {
            let dx = x - points[0][0];
            let dy = y - points[0][1];
            assert!((px - (anchor[0] + dx * cos - dy * sin)).abs() < 1e-11);
            assert!((py - (anchor[1] + dx * sin + dy * cos)).abs() < 1e-11);
        }
        assert_eq!(decoded.placements[0].set_id.as_str(), "1");
        assert_eq!(decoded.placements[1].center, Some([100.0, 100.0]));
        assert!(validate_official(&instance, &decoded).is_ok());
    }
    let incomplete = parse_solution(
        Path::new("internal.json"),
        r#"{"sets":[{"placements":[]}] }"#,
    )
    .unwrap();
    assert!(export_official(&instance, &incomplete).is_err());
}

#[test]
fn official_grouping_diagnostics_and_format_are_strict() {
    let instance = parse_input(&recipe(json!([{"id":"c","quantity":2,"radius":1}])).to_string());
    let mut placements = [
        circle_placement("c", -5, [1.0, 1.0]),
        circle_placement("c", 999, [20.0, 1.0]),
        circle_placement("c", -5, [5.0, 1.0]),
        circle_placement("c", 999, [24.0, 1.0]),
    ];
    assert_eq!(
        validate_official(&instance, &submission(&placements))
            .unwrap()
            .complete_sets(),
        2
    );
    placements[1] = circle_placement("c", 999, [7.0, 1.0]);
    let report = inspect_official(&instance, &submission(&placements));
    let error = report.result.unwrap_err();
    assert_eq!(error.location.set_id.as_ref().unwrap().as_str(), "-5");
    assert_eq!(
        error.other.unwrap().set_id.as_ref().unwrap().as_str(),
        "999"
    );
    assert_eq!(report.diagnostics.implicated_sets.len(), 2);
    assert_eq!(report.diagnostics.sets_without_detected_violations, 0);
    assert_eq!(
        penalty_score(&instance).waste_area_mm2,
        rules::SHEET_AREA_MM2
    );
    placements[1]["center"] = json!([20, 1]);
    for (output, code) in [
        (submission(&placements[..3]), "wrong_quantity"),
        (
            submission(&[
                placements[0].clone(),
                placements[0].clone(),
                placements[0].clone(),
            ]),
            "wrong_quantity",
        ),
        (
            submission(&[circle_placement("unknown", 9, [3.0, 3.0])]),
            "unknown_piece",
        ),
        (
            submission(&[polygon_placement("c", 9, &rect(0.0, 0.0, 1.0, 1.0))]),
            "shape_mismatch",
        ),
    ] {
        assert_eq!(
            validate_official(&instance, &output).unwrap_err().code,
            code
        );
    }
    for invalid in [
        r#"{"sets":[]}"#,
        r#"{"placements":[{"set_id":1.5,"piece_id":"c","center":[1,1]}]}"#,
        r#"{"placements":[{"set_id":1,"piece_id":"c","center":[1e400,1]}]}"#,
        r#"{"placements":[{"set_id":1,"piece_id":"c","center":[1,1],"rotation_deg":0}]}"#,
    ] {
        assert!(parse_official(Path::new("bad.json"), invalid).is_err());
    }
}

#[test]
fn grouping_preserves_large_json_integers_in_reports() {
    let instance = parse_input(&recipe(json!([{"id":"c","quantity":2,"radius":1}])).to_string());
    let id = "9".repeat(400);
    let output = format!(r#"{{"placements":[{{"set_id":{id},"piece_id":"c","center":[1,1]}}]}}"#);
    let parsed = parse_official(Path::new("large_id.json"), &output).unwrap();
    let report = inspect_official(&instance, &parsed);
    let error = report.result.unwrap_err();
    assert_eq!(error.code, "wrong_quantity");
    assert_eq!(error.location.set_id.as_ref().unwrap().as_str(), id);
    assert!(
        serde_json::to_string(&report.diagnostics)
            .unwrap()
            .contains(&format!("\"set_id\":{id}"))
    );
}

#[test]
fn wa_tie_is_exclusive_and_applies_to_unrounded_totals() {
    assert_eq!(compare_waste_totals(0.0, rules::WA_TIE_MM2), Ordering::Less);
    assert_eq!(
        compare_waste_totals(0.0, rules::WA_TIE_MM2 - 1e-10),
        Ordering::Equal
    );
    assert_eq!(
        compare_waste_totals(0.0, rules::WA_TIE_MM2 + 1e-10),
        Ordering::Less
    );
    let a: f64 = [1.004; 3].iter().sum();
    let b: f64 = [1.0; 3].iter().sum();
    assert_eq!(compare_waste_totals(a, b), Ordering::Greater);
}

#[test]
fn exact_axis_clearance_threshold_and_full_utilization() {
    let one = parse_input(&recipe(json!([{"id":"c","quantity":2,"radius":1}])).to_string());
    let cutoff = 1.0 + 2.0 + rules::GAP_MM - rules::EPSILON_MM;
    let output = submission(&[
        circle_placement("c", 1, [1.0, 1.0]),
        circle_placement("c", 1, [cutoff, 1.0]),
    ]);
    assert!(validate_official(&one, &output).is_ok());

    let sheet = rect(0.0, 0.0, rules::LENGTH_MM, rules::WIDTH_MM);
    let full = parse_input(&recipe(json!([piece("full", 1, json!(sheet))])).to_string());
    let output = submission(&[polygon_placement("full", 1, &sheet)]);
    let metrics = evaluate(&validate_official(&full, &output).unwrap()).unwrap();
    assert_eq!(metrics.utilization_ratio, 1.0);
    assert_eq!(metrics.waste_area_mm2, 0.0);
    assert_eq!(metrics.end_remnant_area_mm2, 0.0);
}

#[test]
fn maximum_residual_is_checked_after_fitting_all_vertices() {
    let instance =
        parse_input(&recipe(json!([piece("p", 1, json!(rect(0.0, 0.0, 10.0, 10.0)))])).to_string());
    for (noise, accepted) in [
        (0.95 * rules::EPSILON_MM, true),
        (1.05 * rules::EPSILON_MM, false),
    ] {
        let points = [
            [5.0 - noise, 3.0],
            [15.0 + noise, 3.0],
            [15.0 + noise, 13.0],
            [5.0 - noise, 13.0],
        ];
        let result = validate_official(
            &instance,
            &submission(&[polygon_placement("p", 1, &points)]),
        );
        if accepted {
            assert!(result.is_ok());
        } else {
            assert_eq!(result.unwrap_err().code, "rigid_fit");
        }
    }
}

#[test]
#[ignore = "requires the published training dataset in GLTECH_TRAIN_DIR"]
fn published_training_dataset() {
    let root = std::path::PathBuf::from(
        std::env::var_os("GLTECH_TRAIN_DIR").expect("set GLTECH_TRAIN_DIR"),
    );
    for sample in ["set_000000.json", "set_000001.json", "set_000002.json"] {
        assert!(root.join(sample).is_file(), "missing {sample}");
    }
    let mut count = 0;
    for file in fs::read_dir(&root).unwrap() {
        let path = file.unwrap().path();
        if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
        {
            let instance =
                gltech_rust_check::input::read_instance_with_profile(&path, Profile::Contest)
                    .unwrap_or_else(|error| panic!("{error}"));
            let normalized = serde_json::to_string(&instance).unwrap();
            let again = parse_instance_with_profile(&path, &normalized, Profile::Contest).unwrap();
            assert_eq!(
                normalized,
                serde_json::to_string(&again).unwrap(),
                "{}",
                path.display()
            );
            count += 1;
        }
    }
    println!(
        "Contest profile parsed and round-tripped {count} training JSON files from {}",
        root.display()
    );
}

// ---------- P0: scoring modes, round trip, rigid fit details, circle thresholds ----------

use gltech_rust_check::contest_io::{
    RoundtripError, verify_internal_roundtrip, verify_official_roundtrip,
};
use gltech_rust_check::contest_rules::ScoringMode;
use gltech_rust_check::evaluate::score_report;
use gltech_rust_check::model::{PlacedSet, Placement, Solution};

/// The official mixed example, moved right by `dx` and assigned to `set`.
fn mixed_set(set: i64, dx: f64) -> Vec<Value> {
    vec![
        polygon_placement("R1", set, &rect(dx, 0.0, 60.0, 80.0)),
        polygon_placement(
            "R1",
            set,
            &[
                [dx + 180.0, 0.0],
                [dx + 180.0, 60.0],
                [dx + 100.0, 60.0],
                [dx + 100.0, 0.0],
            ],
        ),
        circle_placement("C1", set, [dx + 260.0, 50.0]),
    ]
}

fn score(
    instance: &Instance,
    placements: &[Value],
    mode: ScoringMode,
) -> gltech_rust_check::evaluate::ScoreOutcome {
    let report = inspect_official(instance, &submission(placements));
    score_report(instance, &report, mode).unwrap()
}

#[test]
fn strict_scoring_voids_the_whole_test_while_diagnostic_mode_drops_sets() {
    let instance = parse_input(INPUT);
    // Set 3 lacks its circle, so only that set is implicated.
    let mut placements = mixed_set(1, 0.0);
    placements.extend(mixed_set(2, 400.0));
    placements.extend(mixed_set(3, 800.0).into_iter().take(2));

    let strict = score(&instance, &placements, ScoringMode::StrictAllOrNothing);
    assert_eq!(strict.complete_sets, 0);
    assert_eq!(strict.waste_area_mm2, rules::SHEET_AREA_MM2);
    assert_eq!(strict.implicated_sets, 1);
    assert!(!strict.parity_verified);

    let drop = score(&instance, &placements, ScoringMode::DropInvalidSets);
    assert_eq!(drop.complete_sets, 2);
    let expected = rules::SHEET_AREA_MM2 - 2.0 * instance.set_area_mm2();
    assert!((drop.waste_area_mm2 - expected).abs() < 1e-6);
}

#[test]
fn cross_set_collision_implicates_both_sets() {
    let instance = parse_input(INPUT);
    let mut placements = mixed_set(1, 0.0);
    placements.extend(mixed_set(2, 400.0));
    placements.extend(mixed_set(3, 400.0)); // exactly on top of set 2
    let report = inspect_official(&instance, &submission(&placements));
    assert_eq!(report.diagnostics.implicated_sets.len(), 2);
    assert_eq!(report.diagnostics.valid_sets.len(), 1);
    let drop = score_report(&instance, &report, ScoringMode::DropInvalidSets).unwrap();
    assert_eq!(drop.complete_sets, 1);
    let strict = score_report(&instance, &report, ScoringMode::StrictAllOrNothing).unwrap();
    assert_eq!(strict.complete_sets, 0);
}

#[test]
fn scoring_modes_agree_on_empty_valid_and_fully_invalid_submissions() {
    let instance = parse_input(INPUT);
    for mode in [
        ScoringMode::StrictAllOrNothing,
        ScoringMode::DropInvalidSets,
    ] {
        let empty = score(&instance, &[], mode);
        assert_eq!(
            (empty.complete_sets, empty.waste_area_mm2),
            (0, rules::SHEET_AREA_MM2)
        );

        let valid = score(&instance, &mixed_set(1, 0.0), mode);
        assert_eq!(valid.complete_sets, 1);
        assert!((valid.waste_area_mm2 - 8_982_546.018_366_026).abs() < 1e-8);

        let unknown = [polygon_placement("nope", 1, &rect(0.0, 0.0, 1.0, 1.0))];
        let invalid = score(&instance, &unknown, mode);
        assert_eq!(
            (invalid.complete_sets, invalid.waste_area_mm2),
            (0, rules::SHEET_AREA_MM2)
        );
    }
}

#[test]
fn official_roundtrip_is_bit_exact_near_the_sheet_end() {
    let instance = parse_input(
        &recipe(json!([piece(
            "P",
            1,
            json!([[0, 0], [30, 0], [30, 20], [0, 20]])
        )]))
        .to_string(),
    );
    let solution = Solution {
        sets: vec![PlacedSet {
            placements: vec![Placement {
                piece_id: "P".to_owned(),
                rotation_deg: 37.123_456_789,
                translation_mm: [5_950.123_456_789, 700.987_654_321],
            }],
        }],
    };
    let report = verify_internal_roundtrip(&instance, &solution).unwrap();
    assert_eq!(report.placements, 1);
    assert_eq!(report.metrics.complete_sets, 1);
    let again = verify_official_roundtrip(
        &instance,
        &parse_official(Path::new("x.json"), &report.json).unwrap(),
    )
    .unwrap();
    assert_eq!(again.json, report.json);
    assert_eq!(
        again.metrics.waste_area_mm2.to_bits(),
        report.metrics.waste_area_mm2.to_bits()
    );
}

#[test]
fn roundtrip_rejects_invalid_submissions_before_serializing() {
    let instance = parse_input(INPUT);
    let invalid = submission(&[polygon_placement("R1", 1, &rect(0.0, 0.0, 60.0, 80.0))]);
    assert!(matches!(
        verify_official_roundtrip(&instance, &invalid),
        Err(RoundtripError::Invalid(_))
    ));
    let valid = submission(&mixed_set(1, 0.0));
    let report = verify_official_roundtrip(&instance, &valid).unwrap();
    assert_eq!(report.placements, 3);
}

#[test]
fn rigid_fit_failure_reports_residual_and_threshold_by_profile() {
    let json = recipe(json!([piece(
        "P",
        1,
        json!([[0, 0], [40, 0], [40, 30], [0, 30]])
    )]))
    .to_string();
    let noisy = |profile| {
        let instance =
            parse_instance_with_profile(Path::new("noise.json"), &json, profile).unwrap();
        let output = submission(&[polygon_placement(
            "P",
            1,
            &[
                [100.0, 100.0],
                [140.0, 100.0],
                [140.0, 130.0],
                [100.0, 130.0 + 0.9e-6],
            ],
        )]);
        validate_official(&instance, &output).map(|layout| layout.complete_sets())
    };
    assert!(noisy(Profile::Contest).is_ok());
    let error = noisy(Profile::Generic).unwrap_err();
    assert_eq!(error.code, "rigid_fit");
    assert!(error.measured.unwrap() > error.threshold.unwrap());
    assert_eq!(error.threshold, Some(1e-9));
}

#[test]
fn mirrored_vertex_lists_never_pass_the_proper_rotation_fit() {
    let instance = parse_input(
        &recipe(json!([piece(
            "P",
            1,
            json!([[0, 0], [40, 0], [40, 10], [0, 30]])
        )]))
        .to_string(),
    );
    // Mirror about the y axis, keeping the vertex order.
    let mirrored = [[100.0, 100.0], [60.0, 100.0], [60.0, 110.0], [100.0, 130.0]];
    let result = validate_official(
        &instance,
        &submission(&[polygon_placement("P", 1, &mirrored)]),
    );
    assert_eq!(result.unwrap_err().code, "rigid_fit");
}

#[test]
fn circle_gap_thresholds_hold_on_axis_and_diagonal() {
    let instance =
        parse_input(&recipe(json!([{"id": "C", "quantity": 2, "radius": 10}])).to_string());
    let diag = 21.0 / 2.0_f64.sqrt();
    let cases: [(Point, f64, bool); 6] = [
        ([21.0, 0.0], 0.0, true),
        ([21.0, 0.0], -0.5e-6, true),
        ([21.0, 0.0], -2e-6, false),
        ([diag, diag], 0.0, true),
        ([diag, diag], -2e-6, false),
        ([20.0, 0.0], 0.0, false),
    ];
    for (offset, shrink, accepted) in cases {
        let length = offset[0].hypot(offset[1]);
        let scale = (length + shrink) / length;
        let second = [200.0 + offset[0] * scale, 200.0 + offset[1] * scale];
        let output = submission(&[
            circle_placement("C", 1, [200.0, 200.0]),
            circle_placement("C", 1, second),
        ]);
        assert_eq!(
            validate_official(&instance, &output).is_ok(),
            accepted,
            "offset {offset:?} shrink {shrink}"
        );
    }
}

#[test]
fn circle_extent_sets_used_length_and_sheet_boundary() {
    let instance =
        parse_input(&recipe(json!([{"id": "C", "quantity": 1, "radius": 10}])).to_string());
    let at = |x: f64| {
        validate_official(
            &instance,
            &submission(&[circle_placement("C", 1, [x, 750.0])]),
        )
    };
    let layout = at(rules::LENGTH_MM - 10.0).unwrap();
    assert_eq!(layout.used_length_mm(), rules::LENGTH_MM);
    assert!(at(rules::LENGTH_MM - 10.0 + 0.5e-6).is_ok());
    assert_eq!(
        at(rules::LENGTH_MM - 10.0 + 2e-6).unwrap_err().code,
        "out_of_bounds"
    );
    assert_eq!(at(10.0 - 2e-6).unwrap_err().code, "out_of_bounds");
    assert!(at(10.0).is_ok());
}
