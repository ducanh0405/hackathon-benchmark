use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use gltech_rust_check::contest_rules::Profile;
use gltech_rust_check::input::parse_instance_with_profile;
use gltech_rust_check::model::{Instance, PlacedSet, Placement, Solution};
use gltech_rust_check::solver::{OfferOutcome, SharedIncumbent, SolveContext};

fn instance() -> Instance {
    parse_instance_with_profile(
        Path::new("shared_state.json"),
        r#"{"L":12.08,"W":2,"pieces":[
            {"id":"P","quantity":1,"vertices":[[0,0],[4,0],[4,2],[0,2]]}
        ]}"#,
        Profile::Generic,
    )
    .unwrap()
}

fn layout(origins: &[f64]) -> Solution {
    Solution {
        sets: origins
            .iter()
            .map(|&x| PlacedSet {
                placements: vec![Placement {
                    piece_id: "P".into(),
                    rotation_deg: 0.0,
                    translation_mm: [x, 0.0],
                }],
            })
            .collect(),
    }
}

#[test]
fn more_verified_sets_replace_a_shorter_solution() {
    let instance = instance();
    let shared = SharedIncumbent::new(3, 24.16, 8.0);
    assert!(shared.try_update(&instance, layout(&[0.0])).is_some());
    assert!(shared.try_update(&instance, layout(&[0.0, 5.0])).is_some());
    assert_eq!(shared.best_sets(), 2);
    assert!(shared.try_update(&instance, layout(&[0.0])).is_none());
    assert_eq!(shared.snapshot().unwrap().0.sets.len(), 2);
}

#[test]
fn equal_counts_need_a_length_reduction_larger_than_the_tolerance() {
    let instance = instance();
    let shared = SharedIncumbent::new(3, 24.16, 8.0);
    let context = SolveContext::new(Instant::now() + Duration::from_secs(1));
    let initial = layout(&[2.0]);
    let within_tolerance = layout(&[2.0 - 0.5e-6]);
    let shorter = layout(&[1.0]);
    assert!(shared.try_update(&instance, initial.clone()).is_some());
    assert!(
        shared
            .try_update(&instance, within_tolerance.clone())
            .is_none()
    );
    assert!(shared.try_update(&instance, shorter.clone()).is_some());
    assert!(shared.try_update(&instance, initial.clone()).is_none());
    assert_eq!(shared.snapshot().unwrap().1, 5.0);

    assert_eq!(
        context.offer(&instance, &initial),
        OfferOutcome::Accepted { complete_sets: 1 }
    );
    assert_eq!(
        context.offer(&instance, &within_tolerance),
        OfferOutcome::NotBetter
    );
    assert_eq!(
        context.offer(&instance, &shorter),
        OfferOutcome::Accepted { complete_sets: 1 }
    );
    assert_eq!(context.offer(&instance, &initial), OfferOutcome::NotBetter);
    assert_eq!(context.snapshot().best.unwrap().used_length_mm, 5.0);
}

#[test]
fn near_area_limit_stops_all_lanes_before_the_integer_bound() {
    let instance = instance();
    let shared = SharedIncumbent::new(3, 24.16, 8.0);
    assert!(shared.try_update(&instance, layout(&[0.0])).is_some());
    assert!(!shared.is_cancelled());
    assert!(shared.try_update(&instance, layout(&[0.0, 5.0])).is_some());
    assert_eq!(shared.best_sets(), 2);
    assert!(shared.is_cancelled());
}

#[test]
fn each_strip_cell_attempt_gets_an_independent_stop_flag() {
    let shared = SharedIncumbent::new(3, 24.16, 8.0);
    let first = shared.new_attempt_stop();
    first.store(true, Ordering::Release);
    assert!(!shared.is_cancelled());
    assert!(!shared.new_attempt_stop().load(Ordering::Acquire));
}

#[test]
fn concurrent_candidates_keep_the_best_verified_length() {
    let instance = instance();
    let shared = SharedIncumbent::new(3, 24.16, 8.0);
    std::thread::scope(|scope| {
        for x in [2.0, 3.0, 1.0, 2.5] {
            let instance = &instance;
            let shared = &shared;
            scope.spawn(move || shared.try_update(instance, layout(&[x])));
        }
    });
    assert_eq!(shared.best_sets(), 1);
    assert_eq!(shared.snapshot().unwrap().1, 5.0);
}
