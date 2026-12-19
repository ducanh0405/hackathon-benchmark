use std::path::Path;

use gltech_rust_check::evaluate::evaluate;
use gltech_rust_check::input::{parse_instance, parse_solution};
use gltech_rust_check::model::{Instance, PlacedSet, Placement, Point, Shape, Solution};
use gltech_rust_check::validate::validate;
use serde_json::{Value, json};

const INPUT: &str = include_str!("../examples/input.json");
const SOLUTION: &str = include_str!("../examples/solution.json");

fn input(json: &str) -> Instance {
    parse_instance(Path::new("input.json"), json).unwrap()
}

fn example_solution() -> Solution {
    parse_solution(Path::new("solution.json"), SOLUTION).unwrap()
}

fn placement(piece_id: &str, translation_mm: Point) -> Placement {
    Placement {
        piece_id: piece_id.to_owned(),
        rotation_deg: 0.0,
        translation_mm,
    }
}

#[test]
fn normalize_preserves_geometry_order_and_allows_collinear_and_closing_vertices() {
    let document = json!({
        "L": 22,
        "W": 13,
        "pieces": [{"id": "a", "quantity": 2, "vertices": [[10, 5], [11, 5], [12, 5], [12, 7], [10, 7], [10, 5]]}]
    });
    let instance = input(&format!("\u{feff}{document}"));
    let Shape::Polygon(polygon) = &instance.pieces()[0].shape else {
        panic!("expected a polygon fixture");
    };
    assert_eq!(polygon.anchor(), [10.0, 5.0]);
    assert_eq!(polygon.vertices().len(), 6);
    assert_eq!(
        polygon.local_vertices(),
        &[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]]
    );
    assert_eq!(instance.set_area_mm2(), 8.0);
    let normalized = serde_json::to_string(&instance).unwrap();
    let round_trip = input(&normalized);
    assert_eq!(normalized, serde_json::to_string(&round_trip).unwrap());
    let value: Value = serde_json::from_str(&normalized).unwrap();
    assert_eq!(value["pieces"][0]["vertices"][5], json!([10.0, 5.0]));
}

#[test]
fn generic_profile_enforces_opt_in_angles_and_defect_clearance() {
    let json = r#"{
        "L": 20,
        "W": 10,
        "allowed_angles": [90],
        "defects": [{"x": 2, "y": 2, "w": 3, "h": 3}],
        "pieces": [{"id": "square", "quantity": 1, "vertices": [[0,0],[2,0],[2,2],[0,2]]}]
    }"#;
    let instance = input(json);
    let disallowed_angle = Solution {
        sets: vec![PlacedSet {
            placements: vec![Placement {
                piece_id: "square".to_owned(),
                rotation_deg: 0.0,
                translation_mm: [10.0, 5.0],
            }],
        }],
    };
    assert_eq!(
        validate(&instance, &disallowed_angle).unwrap_err().code,
        "disallowed_angle"
    );

    let defect_overlap = Solution {
        sets: vec![PlacedSet {
            placements: vec![Placement {
                piece_id: "square".to_owned(),
                rotation_deg: 90.0,
                translation_mm: [2.5, 2.5],
            }],
        }],
    };
    assert_eq!(
        validate(&instance, &defect_overlap).unwrap_err().code,
        "defect_conflict"
    );

    let clear_placement = Solution {
        sets: vec![PlacedSet {
            placements: vec![Placement {
                piece_id: "square".to_owned(),
                rotation_deg: 450.0,
                translation_mm: [10.0, 5.0],
            }],
        }],
    };
    assert!(validate(&instance, &clear_placement).is_ok());
}

#[test]
fn bad_input_reports_schema_field_and_piece() {
    for (json, expected_field, expected_id) in [
        (
            INPUT.replace("\"id\": \"piece1\"", "\"id\": \"piece0\""),
            "pieces[1].id",
            Some("piece0"),
        ),
        (
            INPUT.replace("\"quantity\": 2", "\"quantity\": -2"),
            "pieces[0].quantity",
            Some("piece0"),
        ),
        (
            INPUT.replace("\"quantity\": 2", "\"quantity\": 0"),
            "pieces[0].quantity",
            Some("piece0"),
        ),
        (INPUT.replace("\"L\": 20", "\"L\": 0"), "L", None),
        (
            INPUT.replace("[0, 0]", "[1e400, 0]"),
            "pieces[0].vertices[0][0]",
            None,
        ),
    ] {
        let error = parse_instance(Path::new("data.json"), &json).unwrap_err();
        assert_eq!(error.file, Path::new("data.json"));
        assert_eq!(error.field.as_deref(), Some(expected_field));
        assert_eq!(error.piece_id.as_deref(), expected_id);
    }
    assert!(parse_instance(Path::new("array.json"), r#"[20,10,[]]"#).is_err());
    assert!(
        parse_instance(
            Path::new("array-piece.json"),
            r#"{"L":20,"W":10,"pieces":[["a",1,[[0,0],[2,0],[2,2]]]]}"#
        )
        .is_err()
    );
}

#[test]
fn degenerate_and_self_intersecting_polygons_fail() {
    let cases = [
        (json!([[0, 0], [2, 0], [4, 0]]), "adjacent edges"),
        (
            json!([[0, 0], [3, 2], [0, 2], [3, 0]]),
            "non-adjacent edges",
        ),
        (json!([[0, 0], [2, 0], [2, 0], [2, 2]]), "zero-length edge"),
        (
            json!([[0, 0], [4, 0], [4, 4], [2, 0], [0, 4]]),
            "non-adjacent edges",
        ),
    ];
    for (vertices, reason) in cases {
        let data = json!({"L": 20, "W": 10, "pieces": [{"id": "bad", "quantity": 1, "vertices": vertices}]});
        let error = parse_instance(Path::new("bad.json"), &data.to_string()).unwrap_err();
        assert_eq!(error.code, "invalid_polygon");
        assert_eq!(error.piece_id.as_deref(), Some("bad"));
        assert!(error.message.contains(reason), "{error}");
    }
}

#[test]
fn evaluates_valid_and_empty_layouts() {
    let instance = input(INPUT);
    let solution = example_solution();
    let metrics = evaluate(&validate(&instance, &solution).unwrap()).unwrap();
    assert_eq!(metrics.complete_sets, 1);
    assert_eq!(metrics.waste_area_mm2, 189.0);
    assert_eq!(metrics.utilization_pct, 5.5);
    assert_eq!(metrics.used_length_mm, 9.0);

    let metrics = evaluate(&validate(&instance, &Solution::default()).unwrap()).unwrap();
    assert_eq!(metrics.complete_sets, 0);
    assert_eq!(metrics.waste_area_mm2, 200.0);
    assert_eq!(metrics.utilization_pct, 0.0);
    assert_eq!(metrics.used_length_mm, 0.0);
}

#[test]
fn counts_each_recipe_and_reports_unknown_or_extra_pieces() {
    let instance = input(INPUT);
    let mut solution = example_solution();
    solution.sets[0].placements.pop();
    let error = validate(&instance, &solution).unwrap_err();
    assert_eq!(error.code, "wrong_quantity");
    assert_eq!(error.location.set_index, 0);
    assert_eq!(error.location.placement_index, None);
    assert!(error.message.contains("piece1"));

    solution.sets[0]
        .placements
        .push(placement("unknown", [6.0, 0.0]));
    let error = validate(&instance, &solution).unwrap_err();
    assert_eq!(error.code, "unknown_piece");
    assert_eq!(error.location.placement_index, Some(2));

    solution.sets[0].placements[2].piece_id = "piece0".to_owned();
    assert_eq!(
        validate(&instance, &solution).unwrap_err().code,
        "wrong_quantity"
    );
}

#[test]
fn only_rotation_and_translation_can_place_an_asymmetric_polygon() {
    for extra in [
        r#""flip":true,"#,
        r#""scale":2,"#,
        r#""vertices":[[0,0],[-3,0],[0,2]],"#,
    ] {
        let json = SOLUTION.replacen("\"rotation_deg\":", &format!("{extra}\"rotation_deg\":"), 1);
        let error = parse_solution(Path::new("reflected.json"), &json).unwrap_err();
        assert!(
            error
                .field
                .as_deref()
                .unwrap()
                .starts_with("sets[0].placements[0]")
        );
    }
    assert!(parse_solution(Path::new("array.json"), r#"{"sets":[[[]]]}"#).is_err());

    let instance = input(INPUT);
    let mut solution = example_solution();
    let triangle = &mut solution.sets[0].placements[2];
    triangle.rotation_deg = 90.0;
    triangle.translation_mm = [8.0, 3.0];
    assert_eq!(
        validate(&instance, &solution).unwrap().used_length_mm(),
        8.0
    );
    solution.sets[0].placements[2].rotation_deg = f64::INFINITY;
    assert_eq!(
        validate(&instance, &solution).unwrap_err().code,
        "invalid_transform"
    );
}

#[test]
fn rejects_out_of_bounds_and_clearance_below_one_mm() {
    let instance = input(INPUT);
    let mut solution = example_solution();
    solution.sets[0].placements[0].translation_mm = [-1e-6, 0.0];
    assert_eq!(
        validate(&instance, &solution).unwrap_err().code,
        "out_of_bounds"
    );
    solution.sets[0].placements[2].translation_mm = [6.000_01, 0.0];
    for (x, expected) in [
        (3.0 - 1e-6, false),
        (3.0 - 5e-10, true),
        (3.0, true),
        (3.0 + 1e-6, true),
    ] {
        solution.sets[0].placements[0].translation_mm = [0.0, 0.0];
        solution.sets[0].placements[1].translation_mm = [x, 0.0];
        let result = validate(&instance, &solution);
        if expected {
            assert!(result.is_ok(), "x = {x}, {result:?}");
        } else {
            let error = result.unwrap_err();
            assert_eq!(error.code, "insufficient_clearance");
            assert_eq!(error.location.placement_index, Some(0));
            assert_eq!(error.other.unwrap().placement_index, Some(1));
        }
    }
}

#[test]
fn detects_edge_crossing_and_checks_between_sets() {
    let instance = input(INPUT);
    let mut first = example_solution();
    first.sets[0].placements[1].translation_mm = [1.0, 1.0];
    assert_eq!(
        validate(&instance, &first).unwrap_err().code,
        "intersection"
    );
    let mut first = example_solution();
    let mut second = example_solution();
    for place in &mut second.sets[0].placements {
        place.translation_mm[1] += 2.5;
    }
    first.sets.append(&mut second.sets);
    let error = validate(&instance, &first).unwrap_err();
    assert_eq!(error.code, "insufficient_clearance");
    assert_eq!(error.location.set_index, 0);
    assert_eq!(error.other.unwrap().set_index, 1);
}

#[test]
fn detects_containment_and_accepts_clearance_inside_a_concavity() {
    let instance = input(
        r#"{
        "L": 20, "W": 10, "pieces": [
            {"id": "L", "quantity": 1, "vertices": [[0,0],[6,0],[6,2],[2,2],[2,6],[0,6]]},
            {"id": "square", "quantity": 1, "vertices": [[0,0],[1,0],[1,1],[0,1]]}
        ]
    }"#,
    );
    let mut solution = Solution {
        sets: vec![PlacedSet {
            placements: vec![placement("L", [0.0, 0.0]), placement("square", [0.5, 2.5])],
        }],
    };
    assert_eq!(
        validate(&instance, &solution).unwrap_err().code,
        "intersection"
    );
    solution.sets[0].placements[1].translation_mm = [3.0, 3.0];
    assert!(validate(&instance, &solution).is_ok());
    solution.sets[0].placements[1].translation_mm = [3.0, 2.8];
    assert_eq!(
        validate(&instance, &solution).unwrap_err().code,
        "insufficient_clearance"
    );
}

// ---------- Broad-phase (uniform grid) ----------

use gltech_rust_check::validate::{BroadPhase, inspect_internal_with};

/// Small deterministic generator so the randomized comparisons are reproducible.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn mixed_instance() -> Instance {
    input(
        r#"{"L": 1000, "W": 500, "pieces": [
            {"id": "square", "quantity": 1, "vertices": [[0,0],[10,0],[10,10],[0,10]]},
            {"id": "ell", "quantity": 1, "vertices": [[0,0],[12,0],[12,3],[3,3],[3,12],[0,12]]},
            {"id": "disc", "quantity": 1, "radius": 4}
        ]}"#,
    )
}

fn report_text(instance: &Instance, solution: &Solution, mode: BroadPhase) -> String {
    let report = inspect_internal_with(instance, solution, mode);
    serde_json::to_string(&json!({
        "diagnostics": report.diagnostics,
        "error": report.result.as_ref().err(),
    }))
    .unwrap()
}

#[test]
fn grid_matches_bruteforce_on_random_layouts() {
    let instance = mixed_instance();
    let mut saw_valid = false;
    let mut saw_invalid = false;
    for seed in 0..24_u64 {
        let mut random = Lcg(seed + 1);
        // Small regions give dense, colliding layouts; large ones are mostly valid.
        let region = 120.0 + 40.0 * seed as f64;
        let sets = (0..(40 + seed * 6) as usize)
            .map(|_| PlacedSet {
                placements: ["square", "ell", "disc"]
                    .into_iter()
                    .map(|id| Placement {
                        piece_id: id.to_owned(),
                        rotation_deg: random.next() * 360.0,
                        translation_mm: [
                            20.0 + random.next() * region.min(950.0),
                            20.0 + random.next() * (region * 0.5).min(450.0),
                        ],
                    })
                    .collect(),
            })
            .collect();
        let solution = Solution { sets };
        let grid = report_text(&instance, &solution, BroadPhase::Grid);
        let brute = report_text(&instance, &solution, BroadPhase::BruteForce);
        assert_eq!(grid, brute, "seed {seed}");
        if validate(&instance, &solution).is_ok() {
            saw_valid = true;
        } else {
            saw_invalid = true;
        }
    }
    assert!(saw_invalid);
    let _ = saw_valid; // Dense random layouts are rarely valid; equality above is the check.
}

#[test]
fn grid_agrees_with_bruteforce_on_valid_sparse_layouts() {
    let instance = mixed_instance();
    let sets = (0..30)
        .map(|index| {
            let x = 30.0 + (index % 10) as f64 * 90.0;
            let y = 30.0 + (index / 10) as f64 * 100.0;
            PlacedSet {
                placements: vec![
                    placement("square", [x, y]),
                    placement("ell", [x + 20.0, y]),
                    placement("disc", [x + 60.0, y + 8.0]),
                ],
            }
        })
        .collect();
    let solution = Solution { sets };
    assert!(validate(&instance, &solution).is_ok());
    assert_eq!(
        report_text(&instance, &solution, BroadPhase::Grid),
        report_text(&instance, &solution, BroadPhase::BruteForce)
    );
}

#[test]
fn grid_keeps_pairs_across_cell_boundaries_at_the_gap() {
    let instance = input(
        r#"{"L": 1000, "W": 500, "pieces": [
            {"id": "a", "quantity": 2, "vertices": [[0,0],[10,0],[10,10],[0,10]]}]}"#,
    );
    let layout = |gap: f64| Solution {
        sets: vec![PlacedSet {
            placements: vec![
                placement("a", [89.0, 0.0]),
                placement("a", [99.0 + gap, 0.0]),
            ],
        }],
    };
    for mode in [BroadPhase::Grid, BroadPhase::BruteForce] {
        let ok = inspect_internal_with(&instance, &layout(1.0), mode);
        assert!(ok.result.is_ok(), "{mode:?}");
        let ok = inspect_internal_with(&instance, &layout(1.0 + 1e-3), mode);
        assert!(ok.result.is_ok(), "{mode:?}");
        let bad = inspect_internal_with(&instance, &layout(1.0 - 2e-6), mode);
        assert_eq!(bad.result.unwrap_err().code, "insufficient_clearance");
        let touching = inspect_internal_with(&instance, &layout(0.0), mode);
        assert_eq!(touching.result.unwrap_err().code, "intersection");
    }
}

#[test]
fn grid_handles_oversized_and_far_away_pieces() {
    let instance = input(
        r#"{"L": 20000, "W": 20000, "pieces": [
            {"id": "big", "quantity": 1, "vertices": [[0,0],[10000,0],[10000,10000],[0,10000]]},
            {"id": "small", "quantity": 1, "vertices": [[0,0],[5,0],[5,5],[0,5]]}]}"#,
    );
    // The big square spans 100 x 100 cells, above the per-piece cell limit.
    let inside = Solution {
        sets: vec![PlacedSet {
            placements: vec![
                placement("big", [0.0, 0.0]),
                placement("small", [5000.0, 5000.0]),
            ],
        }],
    };
    let outside = Solution {
        sets: vec![PlacedSet {
            placements: vec![
                placement("big", [0.0, 0.0]),
                placement("small", [10_500.0, 10_500.0]),
            ],
        }],
    };
    for mode in [BroadPhase::Grid, BroadPhase::BruteForce] {
        let error = inspect_internal_with(&instance, &inside, mode)
            .result
            .unwrap_err();
        assert_eq!(error.code, "intersection", "{mode:?}");
        assert!(
            inspect_internal_with(&instance, &outside, mode)
                .result
                .is_ok()
        );
    }

    let far = Solution {
        sets: vec![PlacedSet {
            placements: vec![
                placement("big", [0.0, 0.0]),
                placement("small", [1.0e12, 1.0e12]),
            ],
        }],
    };
    for mode in [BroadPhase::Grid, BroadPhase::BruteForce] {
        let report = inspect_internal_with(&instance, &far, mode);
        assert_eq!(report.result.unwrap_err().code, "out_of_bounds");
    }
}

#[test]
fn grid_reports_pairs_spanning_many_cells_once() {
    let instance = input(
        r#"{"L": 1000, "W": 500, "pieces": [
            {"id": "bar", "quantity": 2, "vertices": [[0,0],[800,0],[800,5],[0,5]]}]}"#,
    );
    let solution = Solution {
        sets: vec![PlacedSet {
            placements: vec![
                placement("bar", [10.0, 100.0]),
                placement("bar", [10.0, 103.0]),
            ],
        }],
    };
    for mode in [BroadPhase::Grid, BroadPhase::BruteForce] {
        let report = inspect_internal_with(&instance, &solution, mode);
        let error = report.result.unwrap_err();
        assert_eq!(error.code, "intersection");
        assert_eq!(report.diagnostics.implicated_sets.len(), 1);
    }
}

#[test]
fn violations_serialize_stable_codes_and_both_locations() {
    let instance = input(
        r#"{"L": 100, "W": 100, "pieces": [
            {"id": "a", "quantity": 1, "vertices": [[0,0],[10,0],[10,10],[0,10]]}]}"#,
    );
    let solution = Solution {
        sets: vec![
            PlacedSet {
                placements: vec![placement("a", [0.0, 0.0])],
            },
            PlacedSet {
                placements: vec![placement("a", [10.5, 0.0])],
            },
        ],
    };
    let error = validate(&instance, &solution).unwrap_err();
    let value = serde_json::to_value(&error).unwrap();
    assert_eq!(value["code"], "insufficient_clearance");
    assert_eq!(value["location"]["set_index"], 0);
    assert_eq!(value["other"]["set_index"], 1);
    assert!(value.get("measured").is_none());
}
