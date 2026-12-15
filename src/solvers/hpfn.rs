use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

use super::affinity::RustLaneResources;
use super::common::{
    DEADLINE_GUARD, SOLVER_GAP_MM, build_placed_shape, past_deadline, upper_bound_sets,
};
use super::maxrects::MaxRectsSolver;
use super::sparrow::{CellLayout, solve_strip_cell, solve_strip_cell_until};
use crate::benchmark::solver::{SharedIncumbent, SolveError, SolveOptions, Solver};
use crate::contest::io::verify_internal_roundtrip;
use crate::layout::model::{Instance, Solution};
use crate::validation::geometry::{Bounds, PlacedShape, within_sheet};

const MAX_CELL_SETS: usize = 4;
const MAX_ORIENTED_CELLS: usize = 2 * MAX_CELL_SETS;
const WARM_START_BUDGET: Duration = Duration::from_millis(200);
const PITCH_GAP_MM: f64 = SOLVER_GAP_MM + 2e-4;
const LENGTH_TOLERANCE_MM: f64 = 1e-6;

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
        Ok(solve_hpfn(
            instance,
            options,
            None,
            None,
            &mut |solution, _| publish(solution),
        ))
    }
}

pub(crate) fn run_hpfn_with_shared(
    instance: &Instance,
    options: SolveOptions,
    shared: Arc<SharedIncumbent>,
    reports: SyncSender<Solution>,
    resources: RustLaneResources,
) {
    solve_hpfn(
        instance,
        options,
        Some(&shared),
        Some(resources),
        &mut |solution, length| {
            if shared.try_accept_verified(solution.clone(), length) {
                // A full notification queue cannot displace the shared incumbent.
                let _ = reports.try_send(solution.clone());
            }
        },
    );
}

fn solve_hpfn(
    instance: &Instance,
    options: SolveOptions,
    shared: Option<&SharedIncumbent>,
    resources: Option<RustLaneResources>,
    publish: &mut dyn FnMut(&Solution, f64),
) -> Solution {
    let stopped = || shared.is_some_and(SharedIncumbent::is_cancelled);
    let started = Instant::now();
    let upper = upper_bound_sets(instance);
    if upper == 0 || past_deadline(options.deadline) || stopped() {
        return Solution::default();
    }

    let search_end = options.deadline - DEADLINE_GUARD;
    let warm_end = (started + WARM_START_BUDGET).min(search_end);
    let mut best = MaxRectsSolver::warm_start(instance, warm_end);
    let mut best_length = f64::INFINITY;
    if !best.sets.is_empty() {
        if let Ok(report) = verify_internal_roundtrip(instance, &best) {
            best_length = report.metrics.used_length_mm;
            if Instant::now() < search_end {
                publish(&best, best_length);
            }
        } else {
            best = Solution::default();
        }
    }

    let budget = options.deadline.saturating_duration_since(started);
    let reserve = budget
        .mul_f64(0.15)
        .clamp(Duration::from_millis(250), Duration::from_secs(2))
        .min(budget);
    let cells_end = options.deadline - reserve;
    let mut pool = Vec::new();
    let max_k = upper.min(MAX_CELL_SETS);
    for k in 1..=max_k {
        let now = Instant::now();
        if now >= cells_end || stopped() {
            break;
        }
        let remaining = cells_end - now;
        let cell_end = now + remaining / (max_k - k + 1) as u32;
        let seed = options.seed.wrapping_add((k - 1) as u64);
        let cell = if let Some(shared) = shared {
            solve_strip_cell_until(
                instance,
                k,
                seed,
                cell_end,
                shared.new_attempt_stop(),
                stopped,
                resources,
            )
        } else {
            solve_strip_cell(
                instance,
                k,
                seed,
                cell_end,
                Arc::new(AtomicBool::new(false)),
            )
        };
        if let Some(cell) = cell
            && let Some(cell) = OrientedCell::new(instance, cell, search_end)
        {
            pool.push(cell);
        }
    }

    if stopped() {
        return best;
    }

    // Keep a verified periodic layout available before spending time on pitch searches.
    if let Some(fallback) = aabb_fallback(
        &pool,
        instance.length_mm(),
        upper,
        best.sets.len(),
        search_end,
    ) && let Some(used_length) =
        improvement_length(instance, &fallback, &best, best_length, search_end)
    {
        best = fallback;
        best_length = used_length;
        if Instant::now() < search_end {
            publish(&best, best_length);
        }
    }

    let original_count = pool.len();
    for i in 0..original_count {
        if stopped() {
            return best;
        }
        if let Some(rotated) = pool[i].rotate_half_turn(instance, search_end) {
            pool.push(rotated);
        }
    }
    if pool.is_empty() || Instant::now() >= search_end || stopped() {
        return best;
    }

    let mut scratch = polygon_scratch(&pool);
    let now = Instant::now();
    // Reserve part of the post-cell budget for the DP and verification.
    let pitch_end = now + search_end.saturating_duration_since(now).mul_f64(0.6);
    let pitch = pitch_matrix_until(&pool, pitch_end, &mut scratch, stopped);
    if stopped() {
        return best;
    }
    let length = instance.length_mm();
    let rows = mixed_tiling_dp(&pool, &pitch, length, upper, search_end);
    'counts: for count in (best.sets.len().max(1)..rows.len()).rev() {
        if Instant::now() >= search_end || stopped() {
            break;
        }
        let mut endings: Vec<_> = pool
            .iter()
            .enumerate()
            .filter_map(|(i, cell)| {
                let end = rows[count][i]?.start_x + cell.length();
                (count > best.sets.len() || end < best_length - LENGTH_TOLERANCE_MM)
                    .then_some((i, end))
            })
            .collect();
        endings.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (last, _) in endings {
            if Instant::now() >= search_end || stopped() {
                break 'counts;
            }
            let sequence = trace_tiling(&pool, &rows, count, last);
            let Some(solution) =
                materialize(&pool, &pitch, &sequence, length, search_end, &mut scratch)
            else {
                continue;
            };
            if let Some(used_length) =
                improvement_length(instance, &solution, &best, best_length, search_end)
            {
                best_length = used_length;
                best = solution;
                if Instant::now() < search_end {
                    publish(&best, best_length);
                }
                break 'counts;
            }
        }
    }
    best
}

struct OrientedCell {
    layout: CellLayout,
    shapes: Vec<(PlacedShape, Bounds)>,
    by_right: Vec<usize>,
    by_left: Vec<usize>,
}

impl OrientedCell {
    fn new(instance: &Instance, layout: CellLayout, deadline: Instant) -> Option<Self> {
        let mut shapes = Vec::new();
        for pose in layout.sets.iter().flat_map(|set| &set.placements) {
            if Instant::now() >= deadline {
                return None;
            }
            let piece = &instance.pieces()[*instance.piece_indices.get(&pose.piece_id)?];
            let (shape, bounds) =
                build_placed_shape(piece, pose.rotation_deg, pose.translation_mm)?;
            if !within_sheet(
                bounds,
                layout.used_length_mm,
                instance.width_mm(),
                instance.profile().epsilon_mm(),
            ) {
                return None;
            }
            shapes.push((shape, bounds));
        }
        if shapes.is_empty() {
            return None;
        }
        let mut by_right: Vec<_> = (0..shapes.len()).collect();
        by_right.sort_by(|&a, &b| shapes[b].1.max[0].total_cmp(&shapes[a].1.max[0]));
        let mut by_left = by_right.clone();
        by_left.sort_by(|&a, &b| shapes[a].1.min[0].total_cmp(&shapes[b].1.min[0]));
        Some(Self {
            layout,
            shapes,
            by_left,
            by_right,
        })
    }

    fn rotate_half_turn(&self, instance: &Instance, deadline: Instant) -> Option<Self> {
        if Instant::now() >= deadline {
            return None;
        }
        let mut sets = self.layout.sets.clone();
        for pose in sets.iter_mut().flat_map(|set| &mut set.placements) {
            pose.rotation_deg = (pose.rotation_deg + 180.0).rem_euclid(360.0);
            pose.translation_mm = [
                self.length() - pose.translation_mm[0],
                instance.width_mm() - pose.translation_mm[1],
            ];
        }
        Self::new(
            instance,
            CellLayout {
                sets,
                used_length_mm: self.length(),
            },
            deadline,
        )
    }

    fn length(&self) -> f64 {
        self.layout.used_length_mm
    }

    fn set_count(&self) -> usize {
        self.layout.sets.len()
    }

    fn append_at(&self, solution: &mut Solution, dx: f64) {
        for set in &self.layout.sets {
            let mut set = set.clone();
            for pose in &mut set.placements {
                pose.translation_mm[0] += dx;
            }
            solution.sets.push(set);
        }
    }
}

fn improvement_length(
    instance: &Instance,
    solution: &Solution,
    best: &Solution,
    best_length: f64,
    deadline: Instant,
) -> Option<f64> {
    if solution.sets.len() < best.sets.len() || Instant::now() >= deadline {
        return None;
    }
    let used_length = verify_internal_roundtrip(instance, solution)
        .ok()?
        .metrics
        .used_length_mm;
    (solution.sets.len() > best.sets.len() || used_length < best_length - LENGTH_TOLERANCE_MM)
        .then_some(used_length)
}

fn aabb_fallback(
    pool: &[OrientedCell],
    length: f64,
    upper: usize,
    min_sets: usize,
    deadline: Instant,
) -> Option<Solution> {
    let (cell, copies, _, _) = pool
        .iter()
        .filter_map(|cell| {
            let stride = cell.length() + SOLVER_GAP_MM;
            let copies = (((length + SOLVER_GAP_MM) / stride).floor() as usize)
                .min(upper / cell.set_count());
            let sets = copies * cell.set_count();
            (copies > 0 && sets >= min_sets).then_some((
                cell,
                copies,
                sets,
                stride * copies as f64 - SOLVER_GAP_MM,
            ))
        })
        .max_by(|a, b| a.2.cmp(&b.2).then_with(|| b.3.total_cmp(&a.3)))?;
    let mut solution = Solution::default();
    for j in 0..copies {
        if Instant::now() >= deadline {
            return None;
        }
        cell.append_at(&mut solution, j as f64 * (cell.length() + SOLVER_GAP_MM));
    }
    Some(solution)
}

fn polygon_scratch(pool: &[OrientedCell]) -> PlacedShape {
    let capacity = pool
        .iter()
        .flat_map(|cell| &cell.shapes)
        .filter_map(|(shape, _)| match shape {
            PlacedShape::Polygon(vertices) => Some(vertices.len()),
            PlacedShape::Circle { .. } => None,
        })
        .max()
        .unwrap_or(0);
    PlacedShape::Polygon(Vec::with_capacity(capacity))
}

fn cells_clear(
    a: &OrientedCell,
    b: &OrientedCell,
    dx: f64,
    deadline: Instant,
    scratch: &mut PlacedShape,
) -> bool {
    let a_right = a.shapes[a.by_right[0]].1.max[0];
    for &j in &b.by_left {
        let (shape, bounds) = &b.shapes[j];
        let shifted_bounds = Bounds {
            min: [bounds.min[0] + dx, bounds.min[1]],
            max: [bounds.max[0] + dx, bounds.max[1]],
        };
        if a_right + PITCH_GAP_MM <= shifted_bounds.min[0] {
            break;
        }
        if Instant::now() >= deadline {
            return false;
        }
        let mut neighbors = a
            .by_right
            .iter()
            .map(|&i| &a.shapes[i])
            .take_while(|(_, bounds)| bounds.max[0] + PITCH_GAP_MM > shifted_bounds.min[0])
            .filter(|(_, bounds)| !bounds.clears(shifted_bounds, PITCH_GAP_MM));
        let Some(first) = neighbors.next() else {
            continue;
        };
        // Translate only pieces that need an exact check. Reuse vertex storage across probes.
        let circle;
        let shifted = match shape {
            PlacedShape::Polygon(vertices) => {
                let PlacedShape::Polygon(buffer) = scratch else {
                    unreachable!("pitch scratch is a polygon");
                };
                buffer.clear();
                buffer.extend(vertices.iter().map(|&[x, y]| [x + dx, y]));
                &*scratch
            }
            PlacedShape::Circle { center, radius } => {
                circle = PlacedShape::Circle {
                    center: [center[0] + dx, center[1]],
                    radius: *radius,
                };
                &circle
            }
        };
        if !std::iter::once(first)
            .chain(neighbors)
            .all(|(shape, bounds)| {
                Instant::now() < deadline
                    && shape.clears(*bounds, shifted, shifted_bounds, PITCH_GAP_MM)
            })
        {
            return false;
        }
    }
    true
}

fn first_clear_offset(
    lower: f64,
    upper: f64,
    deadline: Instant,
    mut clear: impl FnMut(f64) -> bool,
) -> Option<f64> {
    if lower > upper || Instant::now() >= deadline {
        return None;
    }
    if clear(lower) {
        return Some(lower);
    }
    let step = ((upper - lower) / 40.0).clamp(2.0, 10.0);
    let mut lo = lower;
    while lo < upper && Instant::now() < deadline {
        let mut hi = (lo + step).min(upper);
        if hi <= lo {
            break;
        }
        if clear(hi) {
            // Scan before refining because clearance between concave cells is nonmonotonic.
            for _ in 0..16 {
                if Instant::now() >= deadline {
                    break;
                }
                let mid = f64::midpoint(lo, hi);
                if clear(mid) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            return Some(hi);
        }
        lo = hi;
    }
    None
}

fn min_pitch(
    a: &OrientedCell,
    b: &OrientedCell,
    deadline: Instant,
    scratch: &mut PlacedShape,
) -> f64 {
    let lower = (a.length() - b.length()).max(0.0);
    let upper = a.length() + PITCH_GAP_MM;
    first_clear_offset(lower, upper, deadline, |dx| {
        cells_clear(a, b, dx, deadline, scratch)
    })
    .unwrap_or(upper)
}

type PitchMatrix = [[f64; MAX_ORIENTED_CELLS]; MAX_ORIENTED_CELLS];

fn pitch_matrix_until(
    pool: &[OrientedCell],
    deadline: Instant,
    scratch: &mut PlacedShape,
    should_stop: impl Fn() -> bool,
) -> PitchMatrix {
    let mut pitch = [[0.0; MAX_ORIENTED_CELLS]; MAX_ORIENTED_CELLS];
    for (a, row) in pool.iter().zip(&mut pitch) {
        for (b, entry) in pool.iter().zip(row) {
            *entry = if should_stop() {
                a.length() + PITCH_GAP_MM
            } else {
                min_pitch(a, b, deadline, scratch)
            };
        }
    }
    pitch
}

#[derive(Clone, Copy)]
struct DpState {
    start_x: f64,
    parent: Option<usize>,
}

type DpRow = [Option<DpState>; MAX_ORIENTED_CELLS];

fn mixed_tiling_dp(
    pool: &[OrientedCell],
    pitch: &PitchMatrix,
    length: f64,
    upper: usize,
    deadline: Instant,
) -> Vec<DpRow> {
    // Grow only to reachable counts. The area bound can be much larger on sparse layouts.
    let mut rows = vec![[None; MAX_ORIENTED_CELLS]];
    for (i, cell) in pool.iter().enumerate() {
        let count = cell.set_count();
        if count <= upper && cell.length() <= length {
            rows.resize(rows.len().max(count + 1), [None; MAX_ORIENTED_CELLS]);
            rows[count][i] = Some(DpState {
                start_x: 0.0,
                parent: None,
            });
        }
    }
    let mut count = 1;
    while count < rows.len() && Instant::now() < deadline {
        for (i, state) in rows[count].into_iter().enumerate() {
            let Some(state) = state else { continue };
            for (j, next) in pool.iter().enumerate() {
                let Some(next_count) = count.checked_add(next.set_count()) else {
                    continue;
                };
                let next_start = state.start_x + pitch[i][j];
                if next_count > upper || next_start + next.length() > length {
                    continue;
                }
                if next_count >= rows.len() {
                    rows.resize(next_count + 1, [None; MAX_ORIENTED_CELLS]);
                }
                let entry = &mut rows[next_count][j];
                if entry.is_none_or(|current| next_start < current.start_x) {
                    *entry = Some(DpState {
                        start_x: next_start,
                        parent: Some(i),
                    });
                }
            }
        }
        count += 1;
    }
    rows
}

fn trace_tiling(
    pool: &[OrientedCell],
    rows: &[DpRow],
    mut count: usize,
    mut last: usize,
) -> Vec<usize> {
    let mut sequence = Vec::new();
    while let Some(state) = rows[count][last] {
        sequence.push(last);
        count -= pool[last].set_count();
        let Some(parent) = state.parent else { break };
        last = parent;
    }
    sequence.reverse();
    sequence
}

fn materialize(
    pool: &[OrientedCell],
    pitch: &PitchMatrix,
    sequence: &[usize],
    length: f64,
    deadline: Instant,
    scratch: &mut PlacedShape,
) -> Option<Solution> {
    let mut solution = Solution::default();
    let mut placed: Vec<(usize, f64)> = Vec::new();
    for &i in sequence {
        if Instant::now() >= deadline {
            return None;
        }
        let cell = &pool[i];
        let start = if let Some(&(previous, x)) = placed.last() {
            let previous_end = x + pool[previous].length();
            let proposed = (x + pitch[previous][i]).max(previous_end - cell.length());
            let safe = previous_end + PITCH_GAP_MM + LENGTH_TOLERANCE_MM;
            first_clear_offset(
                proposed,
                safe.max(proposed).min(length - cell.length()),
                deadline,
                |at| {
                    placed
                        .iter()
                        .rev()
                        .take_while(|&&(j, x)| {
                            x + pool[j].length() + PITCH_GAP_MM + LENGTH_TOLERANCE_MM > at
                        })
                        .all(|&(j, x)| cells_clear(&pool[j], cell, at - x, deadline, scratch))
                },
            )?
        } else {
            0.0
        };
        if start + cell.length() > length {
            return None;
        }
        cell.append_at(&mut solution, start);
        placed.push((i, start));
    }
    Some(solution)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::contest::rules::Profile;
    use crate::layout::input::parse_instance_with_profile;
    use crate::layout::model::PlacedSet;
    use crate::solvers::common::make_placement;

    fn parse(json: &str, profile: Profile) -> Instance {
        parse_instance_with_profile(Path::new("hpfn.json"), json, profile).unwrap()
    }

    #[test]
    fn periodic_tiling_improves_the_warm_start_and_roundtrips() {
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
    }

    fn cell(
        instance: &Instance,
        starts: &[[f64; 2]],
        length: f64,
        deadline: Instant,
    ) -> OrientedCell {
        let sets = starts
            .iter()
            .map(|&start| PlacedSet {
                placements: vec![make_placement("P", 0.0, start)],
            })
            .collect();
        OrientedCell::new(
            instance,
            CellLayout {
                sets,
                used_length_mm: length,
            },
            deadline,
        )
        .unwrap()
    }

    #[test]
    fn half_turn_and_pitch_fit_two_triangles_in_one_aabb_length() {
        let instance = parse(
            r#"{"L":100,"W":90,"pieces":[
                {"id":"P","quantity":1,"vertices":[[0,0],[90,0],[0,90]]}
            ]}"#,
            Profile::Generic,
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        let original = cell(&instance, &[[0.0, 0.0]], 90.0, deadline);
        let rotated = original.rotate_half_turn(&instance, deadline).unwrap();
        let pose = &rotated.layout.sets[0].placements[0];
        assert_eq!(pose.rotation_deg, 180.0);
        assert_eq!(pose.translation_mm, [90.0, 90.0]);

        let pool = [original, rotated];
        let mut scratch = polygon_scratch(&pool);
        let pitch = pitch_matrix_until(&pool, deadline, &mut scratch, || false);
        assert!(pitch[0][1] < 2.0);
        assert!(
            aabb_fallback(&pool, 100.0, 2, 0, deadline)
                .unwrap()
                .sets
                .len()
                == 1
        );
        let solution = materialize(&pool, &pitch, &[0, 1], 100.0, deadline, &mut scratch).unwrap();
        let metrics = verify_internal_roundtrip(&instance, &solution)
            .unwrap()
            .metrics;
        assert_eq!(metrics.complete_sets, 2);
        assert!(metrics.used_length_mm < 92.0);
    }

    #[test]
    fn mixed_tiling_dp_fills_the_tail_with_a_smaller_cell() {
        let instance = parse(
            r#"{"L":23,"W":22,"pieces":[
                {"id":"P","quantity":1,"vertices":[[0,0],[10,0],[10,10],[0,10]]}
            ]}"#,
            Profile::Generic,
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        let pool = [
            cell(&instance, &[[0.0, 0.0]], 10.0, deadline),
            cell(&instance, &[[0.0, 0.0], [5.0, 12.0]], 15.0, deadline),
        ];
        let mut scratch = polygon_scratch(&pool);
        let pitch = pitch_matrix_until(&pool, deadline, &mut scratch, || false);
        assert!(pitch[0][0] * 2.0 + pool[0].length() > 23.0);
        assert!(pitch[1][1] + pool[1].length() > 23.0);
        let rows = mixed_tiling_dp(&pool, &pitch, 23.0, upper_bound_sets(&instance), deadline);
        assert_eq!(rows.len() - 1, 3);
        let sequence = trace_tiling(&pool, &rows, 3, 0);
        assert_eq!(sequence, [1, 0]);
        let solution = materialize(&pool, &pitch, &sequence, 23.0, deadline, &mut scratch).unwrap();
        assert_eq!(
            verify_internal_roundtrip(&instance, &solution)
                .unwrap()
                .metrics
                .complete_sets,
            3
        );
    }

    #[test]
    fn materialize_pushes_past_an_overlap_with_the_cell_two_back() {
        let instance = parse(
            r#"{"L":45,"W":22,"pieces":[
                {"id":"P","quantity":1,"vertices":[[0,0],[20,0],[20,10],[0,10]]}
            ]}"#,
            Profile::Generic,
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        let pool = [
            cell(&instance, &[[0.0, 0.0]], 20.0, deadline),
            cell(&instance, &[[0.0, 12.0]], 20.0, deadline),
        ];
        let mut scratch = polygon_scratch(&pool);
        let pitch = pitch_matrix_until(&pool, deadline, &mut scratch, || false);
        assert_eq!(pitch[0][1], 0.0);
        assert_eq!(pitch[1][0], 0.0);
        assert!(materialize(&pool, &pitch, &[0, 1, 0], 40.0, deadline, &mut scratch).is_none());
        let solution =
            materialize(&pool, &pitch, &[0, 1, 0], 45.0, deadline, &mut scratch).unwrap();
        let third_x = solution.sets[2].placements[0].translation_mm[0];
        assert!((21.0..21.001).contains(&third_x));
        verify_internal_roundtrip(&instance, &solution).unwrap();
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

    #[test]
    fn shared_hpfn_lane_publishes_a_verified_warm_start() {
        let instance = parse(
            r#"{"L":100,"W":40,"pieces":[
                {"id":"P","quantity":1,"vertices":[[0,0],[65,0],[65,39],[0,39]]}
            ]}"#,
            Profile::Generic,
        );
        let shared = Arc::new(SharedIncumbent::new(1, 4000.0, instance.set_area_mm2()));
        let (reports, candidates) = std::sync::mpsc::sync_channel(1);
        run_hpfn_with_shared(
            &instance,
            SolveOptions {
                seed: 42,
                deadline: Instant::now() + Duration::from_secs(2),
            },
            Arc::clone(&shared),
            reports,
            RustLaneResources::unpinned(3),
        );
        let report = verify_internal_roundtrip(&instance, &candidates.try_recv().unwrap()).unwrap();
        assert_eq!(report.metrics.complete_sets, 1);
        assert_eq!(shared.snapshot().unwrap().1, report.metrics.used_length_mm);
        assert!(shared.is_cancelled());
    }
}
