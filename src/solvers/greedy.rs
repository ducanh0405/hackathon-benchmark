use std::time::Instant;

use crate::benchmark::solver::{SolveError, SolveOptions, Solver};
use crate::layout::model::{Instance, PlacedSet, Solution};
use crate::validation::geometry::Bounds;

use super::common::{
    CARDINAL_ANGLES, Orientation, PieceSpec, SOLVER_GAP_MM, aabbs_conflict, anchor_for_box_origin,
    expand_set_specs, make_placement, pack_incremental_sets, past_deadline,
};

#[derive(Clone)]
struct GreedyState {
    sheet_l: f64,
    sheet_w: f64,
    placed: Vec<Bounds>,
    max_x: f64,
}

impl GreedyState {
    fn new(sheet_l: f64, sheet_w: f64) -> Self {
        Self {
            sheet_l,
            sheet_w,
            placed: Vec::new(),
            max_x: 0.0,
        }
    }

    fn candidate_coords(&self) -> (Vec<f64>, Vec<f64>) {
        let mut xs = Vec::with_capacity(self.placed.len() + 1);
        let mut ys = Vec::with_capacity(self.placed.len() + 1);
        xs.push(0.0);
        ys.push(0.0);
        for b in &self.placed {
            xs.push(b.max[0] + SOLVER_GAP_MM);
            ys.push(b.max[1] + SOLVER_GAP_MM);
        }
        xs.sort_by(f64::total_cmp);
        xs.dedup();
        ys.sort_by(f64::total_cmp);
        ys.dedup();
        (xs, ys)
    }

    fn place_piece(&mut self, spec: &PieceSpec<'_>, deadline: Instant) -> Option<(f64, [f64; 2])> {
        let (xs, ys) = self.candidate_coords();
        let mut best: Option<(f64, f64, f64, Bounds, &Orientation)> = None;

        for &x in &xs {
            if past_deadline(deadline) {
                return None;
            }
            for orient in &spec.orientations {
                if x + orient.width > self.sheet_l {
                    continue;
                }
                let new_max_x = self.max_x.max(x + orient.width);
                if let Some(&(best_max_x, _, _, _, _)) = best.as_ref()
                    && new_max_x > best_max_x
                {
                    continue;
                }
                for &y in &ys {
                    if y + orient.height > self.sheet_w {
                        continue;
                    }
                    let cand = Bounds {
                        min: [x, y],
                        max: [x + orient.width, y + orient.height],
                    };
                    if self
                        .placed
                        .iter()
                        .any(|&other| aabbs_conflict(cand, other, SOLVER_GAP_MM))
                    {
                        continue;
                    }
                    let better = best
                        .as_ref()
                        .is_none_or(|&(best_max_x, best_x, best_y, _, _)| {
                            new_max_x < best_max_x
                                || (new_max_x == best_max_x
                                    && (x < best_x || (x == best_x && y < best_y)))
                        });
                    if better {
                        best = Some((new_max_x, x, y, cand, orient));
                    }
                    break;
                }
            }
        }

        let (new_max_x, x, y, cand, orient) = best?;
        self.placed.push(cand);
        self.max_x = new_max_x;
        Some((orient.angle_deg, anchor_for_box_origin(orient, x, y)))
    }
}

/// Greedy AABB baseline minimizing used sheet length (`max_x`) then `(x, y)`.
#[derive(Default)]
pub struct GreedySolver;

impl Solver for GreedySolver {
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
        let mut state = GreedyState::new(instance.length_mm(), instance.width_mm());

        Ok(pack_incremental_sets(
            instance,
            options.deadline,
            publish,
            |deadline| {
                let mut trial = state.clone();
                let mut placements = Vec::with_capacity(specs.len());
                for spec in &specs {
                    if past_deadline(deadline) {
                        return None;
                    }
                    let (angle_deg, translation_mm) = trial.place_piece(spec, deadline)?;
                    placements.push(make_placement(&spec.piece.id, angle_deg, translation_mm));
                }
                state = trial;
                Some(PlacedSet { placements })
            },
        ))
    }
}
