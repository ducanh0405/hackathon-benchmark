use std::time::Instant;

use crate::benchmark::solver::{SolveError, SolveOptions, Solver};
use crate::layout::model::{Instance, PlacedSet, Placement, Point, Solution};
use crate::validation::geometry::{Bounds, PlacedShape};

use super::common::{
    CARDINAL_ANGLES, FINE_ANGLES, Orientation, PieceSpec, Rng, SOLVER_GAP_MM,
    anchor_for_box_origin, build_placed_shape, expand_set_specs, fits_without_collision,
    make_placement, pack_incremental_sets, upper_bound_sets,
};

#[derive(Clone)]
struct BlfState {
    sheet_l: f64,
    sheet_w: f64,
    placed: Vec<(PlacedShape, Bounds)>,
}

impl BlfState {
    fn new(sheet_l: f64, sheet_w: f64) -> Self {
        Self {
            sheet_l,
            sheet_w,
            placed: Vec::new(),
        }
    }

    fn candidate_axes(&self) -> (Vec<f64>, Vec<f64>) {
        let mut xs = Vec::with_capacity(self.placed.len() * 2 + 1);
        let mut ys = Vec::with_capacity(self.placed.len() * 2 + 1);
        xs.push(0.0);
        ys.push(0.0);
        for (_, b) in &self.placed {
            xs.push(b.min[0]);
            xs.push(b.max[0] + SOLVER_GAP_MM);
            ys.push(b.min[1]);
            ys.push(b.max[1] + SOLVER_GAP_MM);
        }
        dedup_coords(&mut xs);
        dedup_coords(&mut ys);
        (xs, ys)
    }

    fn try_at(
        &self,
        spec: &PieceSpec<'_>,
        orient: &Orientation,
        x: f64,
        y: f64,
    ) -> Option<(PlacedShape, Bounds, Point)> {
        if x < 0.0 || y < 0.0 || x + orient.width > self.sheet_l || y + orient.height > self.sheet_w
        {
            return None;
        }
        let translation = anchor_for_box_origin(orient, x, y);
        let (shape, bounds) = build_placed_shape(spec.piece, orient.angle_deg, translation)?;
        if fits_without_collision(
            &shape,
            bounds,
            self.sheet_l,
            self.sheet_w,
            &self.placed,
            SOLVER_GAP_MM,
        ) {
            Some((shape, bounds, translation))
        } else {
            None
        }
    }

    /// Slide `(x, y)` left then down by binary search to pack tightly into concavities.
    fn compact_position(
        &self,
        spec: &PieceSpec<'_>,
        orient: &Orientation,
        mut x: f64,
        mut y: f64,
    ) -> Option<(PlacedShape, Bounds, Point)> {
        // Slide left
        let mut lo = 0.0;
        let mut hi = x;
        for _ in 0..16 {
            let mid = 0.5 * (lo + hi);
            if self.try_at(spec, orient, mid, y).is_some() {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        x = hi;

        // Slide down
        let mut lo = 0.0;
        let mut hi = y;
        for _ in 0..16 {
            let mid = 0.5 * (lo + hi);
            if self.try_at(spec, orient, x, mid).is_some() {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        y = hi;

        self.try_at(spec, orient, x, y)
    }

    fn place_piece(&mut self, spec: &PieceSpec<'_>, deadline: Instant) -> Option<(f64, Point)> {
        let (xs, ys) = self.candidate_axes();
        let mut best: Option<(f64, f64, f64, PlacedShape, Bounds, Point)> = None;

        for &x in &xs {
            if Instant::now() >= deadline {
                break;
            }
            if let Some(&(best_x, _, _, _, _, _)) = best.as_ref()
                && x > best_x
            {
                break;
            }
            for &y in &ys {
                for orient in &spec.orientations {
                    if x + orient.width > self.sheet_l || y + orient.height > self.sheet_w {
                        continue;
                    }
                    if self.try_at(spec, orient, x, y).is_none() {
                        continue;
                    }
                    let Some((shape, bounds, translation)) =
                        self.compact_position(spec, orient, x, y)
                    else {
                        continue;
                    };
                    let px = bounds.min[0];
                    let py = bounds.min[1];
                    let better = best.as_ref().is_none_or(|&(bx, by, _, _, _, _)| {
                        px < bx - 1e-6 || ((px - bx).abs() <= 1e-6 && py < by - 1e-6)
                    });
                    if better {
                        best = Some((px, py, orient.angle_deg, shape, bounds, translation));
                    }
                    break;
                }
            }
        }

        let (_, _, angle_deg, shape, bounds, translation) = best?;
        self.placed.push((shape, bounds));
        Some((angle_deg, translation))
    }
}

fn dedup_coords(coords: &mut Vec<f64>) {
    coords.sort_by(f64::total_cmp);
    let mut out: Vec<f64> = Vec::with_capacity(coords.len());
    for &c in coords.iter() {
        if out.last().is_none_or(|&prev| (c - prev).abs() > 1e-6) {
            out.push(c);
        }
    }
    *coords = out;
}

fn run_blf_ordering(
    instance: &Instance,
    specs: &[PieceSpec<'_>],
    deadline: Instant,
    publish: &mut dyn FnMut(&Solution),
) -> Solution {
    let mut state = BlfState::new(instance.length_mm(), instance.width_mm());
    pack_incremental_sets(instance, deadline, publish, |dl| {
        let mut trial = state.clone();
        let mut placements: Vec<Placement> = Vec::with_capacity(specs.len());
        for spec in specs {
            if Instant::now() >= dl {
                return None;
            }
            let (angle_deg, translation_mm) = trial.place_piece(spec, dl)?;
            placements.push(make_placement(&spec.piece.id, angle_deg, translation_mm));
        }
        state = trial;
        Some(PlacedSet { placements })
    })
}

fn solution_used_length(instance: &Instance, solution: &Solution) -> f64 {
    let mut max_x = 0.0_f64;
    for set in &solution.sets {
        for placement in &set.placements {
            if let Some(piece) = instance
                .pieces()
                .iter()
                .find(|p| p.id == placement.piece_id)
                && let Some((_, bounds)) =
                    build_placed_shape(piece, placement.rotation_deg, placement.translation_mm)
            {
                max_x = max_x.max(bounds.max[0]);
            }
        }
    }
    max_x
}

/// Bottom-Left Fill heuristic using exact polygon/circle collision and compaction.
#[derive(Default)]
pub struct BlfSolver;

impl Solver for BlfSolver {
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
        let specs = expand_set_specs(instance, &CARDINAL_ANGLES);
        Ok(run_blf_ordering(
            instance,
            &specs,
            options.deadline,
            publish,
        ))
    }
}

fn consider_solution(
    instance: &Instance,
    best: &mut Option<(usize, f64, Solution)>,
    candidate: Solution,
    publish: &mut dyn FnMut(&Solution),
) {
    let sets = candidate.sets.len();
    let used = solution_used_length(instance, &candidate);
    let better = best.as_ref().is_none_or(|(best_sets, best_used, _)| {
        sets > *best_sets || (sets == *best_sets && used < *best_used)
    });
    if better {
        publish(&candidate);
        *best = Some((sets, used, candidate));
    }
}

/// Multi-start Bottom-Left Fill exploring multiple piece orderings and finer angles.
#[derive(Default)]
pub struct BlfMultiStartSolver;

impl Solver for BlfMultiStartSolver {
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
        let upper = upper_bound_sets(instance);
        let base_cardinal = expand_set_specs(instance, &CARDINAL_ANGLES);
        let base_fine = expand_set_specs(instance, &FINE_ANGLES);

        let mut best: Option<(usize, f64, Solution)> = None;

        // Pass 1: standard area-descending BLF with cardinal angles.
        let initial = run_blf_ordering(instance, &base_cardinal, options.deadline, &mut |s| {
            consider_solution(instance, &mut best, s.clone(), publish);
        });
        consider_solution(instance, &mut best, initial, publish);

        if best.as_ref().is_some_and(|(s, _, _)| *s >= upper) {
            return Ok(best.map_or_else(Solution::default, |(_, _, s)| s));
        }

        // Pass 2: bounding-height descending with fine angles.
        if Instant::now() < options.deadline {
            let mut by_height = base_fine.clone();
            by_height.sort_by(|a, b| {
                let ha = a.orientations[0].height;
                let hb = b.orientations[0].height;
                hb.total_cmp(&ha).then_with(|| b.area.total_cmp(&a.area))
            });
            let sol = run_blf_ordering(instance, &by_height, options.deadline, &mut |_| {});
            consider_solution(instance, &mut best, sol, publish);
        }

        // Pass 3+: seeded random permutations within remaining time budget.
        let mut rng = Rng::new(options.seed);
        let mut shuffled = base_fine;
        for _ in 0..8 {
            if Instant::now() >= options.deadline
                || best.as_ref().is_some_and(|(s, _, _)| *s >= upper)
            {
                break;
            }
            rng.shuffle(&mut shuffled);
            let sol = run_blf_ordering(instance, &shuffled, options.deadline, &mut |_| {});
            consider_solution(instance, &mut best, sol, publish);
        }

        Ok(best.map_or_else(Solution::default, |(_, _, s)| s))
    }
}
