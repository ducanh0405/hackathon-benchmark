use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::common::{DEADLINE_GUARD, SOLVER_GAP_MM, past_deadline, upper_bound_sets};
use super::maxrects::MaxRectsSolver;
use super::sparrow::{CellLayout, solve_strip_cell};
use crate::benchmark::solver::{SolveError, SolveOptions, Solver};
use crate::contest::io::verify_internal_roundtrip;
use crate::layout::model::{Instance, Solution};

const MAX_CELL_SETS: usize = 4;
const WARM_START_BUDGET: Duration = Duration::from_millis(200);
const MIN_TILING_RESERVE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct HpfnSolver;

impl Solver for HpfnSolver {
    fn solve(
        &mut self,
        instance: &Instance,
        options: SolveOptions,
    ) -> Result<Solution, SolveError> {
        self.solve_with_incumbent(instance, options, &mut |_| {})
    }

    fn solve_with_incumbent(
        &mut self,
        instance: &Instance,
        options: SolveOptions,
        publish: &mut dyn FnMut(&Solution),
    ) -> Result<Solution, SolveError> {
        let started = Instant::now();
        let upper = upper_bound_sets(instance);
        if upper == 0 || past_deadline(options.deadline) {
            return Ok(Solution::default());
        }

        let search_end = options.deadline - DEADLINE_GUARD;
        let warm_end = (started + WARM_START_BUDGET).min(search_end);
        let mut best = MaxRectsSolver::warm_start(instance, warm_end);
        let mut best_length = f64::INFINITY;
        if !best.sets.is_empty() {
            if let Ok(report) = verify_internal_roundtrip(instance, &best) {
                best_length = report.metrics.used_length_mm;
                if Instant::now() < search_end {
                    publish(&best);
                }
            } else {
                best = Solution::default();
            }
        }

        let budget = options.deadline.saturating_duration_since(started);
        let reserve = budget.mul_f64(0.15).max(MIN_TILING_RESERVE);
        let cells_end = started + budget.saturating_sub(reserve);
        let mut tilings = Vec::new();
        let max_k = upper.min(MAX_CELL_SETS);
        for k in 1..=max_k {
            let now = Instant::now();
            if now >= cells_end {
                break;
            }
            let remaining = cells_end - now;
            let cell_end = now + remaining / (max_k - k + 1) as u32;
            let seed = options.seed.wrapping_add((k - 1) as u64);
            if let Some(cell) = solve_strip_cell(
                instance,
                k,
                seed,
                cell_end,
                Arc::new(AtomicBool::new(false)),
            ) && let Some(tiling) = Tiling::new(cell, instance.length_mm(), upper)
            {
                tilings.push(tiling);
            }
        }

        tilings.sort_by(|a, b| {
            b.set_count().cmp(&a.set_count()).then_with(|| {
                a.effective_len_per_set()
                    .total_cmp(&b.effective_len_per_set())
            })
        });
        for tiling in tilings {
            if tiling.set_count() < best.sets.len() || Instant::now() >= search_end {
                break;
            }
            let Some(solution) = tiling.materialize(search_end) else {
                break;
            };
            if let Ok(report) = verify_internal_roundtrip(instance, &solution)
                && (solution.sets.len() > best.sets.len()
                    || report.metrics.used_length_mm < best_length)
            {
                best = solution;
                if Instant::now() < search_end {
                    publish(&best);
                }
                break;
            }
        }
        Ok(best)
    }
}

struct Tiling {
    cell: CellLayout,
    stride_x: f64,
    copies: usize,
}

impl Tiling {
    fn new(cell: CellLayout, sheet_length: f64, upper: usize) -> Option<Self> {
        let stride_x = cell.used_length_mm + SOLVER_GAP_MM;
        let copies = ((sheet_length + SOLVER_GAP_MM) / stride_x).floor() as usize;
        let copies = copies.min(upper / cell.sets.len());
        (copies > 0).then_some(Self {
            cell,
            stride_x,
            copies,
        })
    }

    fn set_count(&self) -> usize {
        self.cell.sets.len() * self.copies
    }

    fn effective_len_per_set(&self) -> f64 {
        self.stride_x / self.cell.sets.len() as f64
    }

    fn materialize(self, deadline: Instant) -> Option<Solution> {
        let mut solution = Solution::default();
        for j in 0..self.copies {
            if Instant::now() >= deadline {
                return None;
            }
            let dx = j as f64 * self.stride_x;
            for set in &self.cell.sets {
                let mut set = set.clone();
                for pose in &mut set.placements {
                    pose.translation_mm[0] += dx;
                }
                // The official encoder assigns one-based IDs from this order.
                solution.sets.push(set);
            }
        }
        Some(solution)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::contest::rules::Profile;
    use crate::layout::input::parse_instance_with_profile;
    use crate::solvers::common::build_placed_shape;

    fn parse(json: &str, profile: Profile) -> Instance {
        parse_instance_with_profile(Path::new("hpfn.json"), json, profile).unwrap()
    }

    #[test]
    fn periodic_tiling_keeps_a_gap_between_repeated_cells() {
        let instance = parse(
            r#"{"L":500,"W":62,"pieces":[
                {"id":"L","quantity":1,"vertices":[[0,0],[60,0],[60,15],[15,15],[15,60],[0,60]]},
                {"id":"C","quantity":1,"radius":10}
            ]}"#,
            Profile::Generic,
        );
        assert!(upper_bound_sets(&instance) >= 10);
        let warm = MaxRectsSolver::warm_start(&instance, Instant::now() + WARM_START_BUDGET);
        let deadline = Instant::now() + Duration::from_secs(8);
        let solution = HpfnSolver
            .solve(&instance, SolveOptions { seed: 42, deadline })
            .unwrap();
        assert!(solution.sets.len() > warm.sets.len());
        let report = verify_internal_roundtrip(&instance, &solution).unwrap();
        assert_eq!(report.metrics.complete_sets, solution.sets.len());
        assert!((1..=MAX_CELL_SETS).any(|k| {
            if solution.sets.len() < 2 * k || !solution.sets.len().is_multiple_of(k) {
                return false;
            }
            let mut previous_end = f64::NEG_INFINITY;
            for cell in solution.sets.chunks_exact(k) {
                let (mut start, mut end) = (f64::INFINITY, f64::NEG_INFINITY);
                for pose in cell.iter().flat_map(|set| &set.placements) {
                    let piece = &instance.pieces()[instance.piece_indices[&pose.piece_id]];
                    let (_, bounds) =
                        build_placed_shape(piece, pose.rotation_deg, pose.translation_mm).unwrap();
                    start = start.min(bounds.min[0]);
                    end = end.max(bounds.max[0]);
                }
                if start - previous_end < 1.0 {
                    return false;
                }
                previous_end = end;
            }
            true
        }));
    }

    #[test]
    fn mixed_contest_fixture_roundtrips() {
        let instance = parse(
            include_str!("../../examples/contest_input.json"),
            Profile::Contest,
        );
        let options = SolveOptions {
            seed: 42,
            deadline: Instant::now() + Duration::from_secs(3),
        };
        let solution = HpfnSolver.solve(&instance, options).unwrap();
        assert!(!solution.sets.is_empty());
        verify_internal_roundtrip(&instance, &solution).unwrap();
    }

    #[test]
    fn falls_back_when_only_one_cell_fits_or_the_deadline_is_short() {
        let instance = parse(
            r#"{"L":100,"W":40,"pieces":[
                {"id":"P","quantity":1,"vertices":[[0,0],[65,0],[65,39],[0,39]]}
            ]}"#,
            Profile::Generic,
        );
        for (budget, expected_sets) in
            [(Duration::from_secs(2), 1), (Duration::from_millis(200), 0)]
        {
            let deadline = Instant::now() + budget;
            let solution = HpfnSolver
                .solve(&instance, SolveOptions { seed: 42, deadline })
                .unwrap();
            assert!(Instant::now() <= deadline);
            assert_eq!(solution.sets.len(), expected_sets);
            verify_internal_roundtrip(&instance, &solution).unwrap();
        }
    }
}
