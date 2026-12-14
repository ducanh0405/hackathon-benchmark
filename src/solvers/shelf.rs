use std::time::Instant;

use crate::benchmark::solver::{SolveError, SolveOptions, Solver};
use crate::layout::model::{Instance, PlacedSet, Solution};

use super::common::{
    CARDINAL_ANGLES, Orientation, PieceSpec, SOLVER_GAP_MM, anchor_for_box_origin,
    expand_set_specs, make_placement, pack_incremental_sets,
};

#[derive(Clone)]
struct ShelfState {
    sheet_l: f64,
    sheet_w: f64,
    cursor_x: f64,
    shelf_y: f64,
    shelf_height: f64,
}

impl ShelfState {
    fn new(sheet_l: f64, sheet_w: f64) -> Self {
        Self {
            sheet_l,
            sheet_w,
            cursor_x: 0.0,
            shelf_y: 0.0,
            shelf_height: 0.0,
        }
    }

    fn place_piece(&mut self, spec: &PieceSpec<'_>) -> Option<(f64, [f64; 2])> {
        let mut best_current: Option<(&Orientation, f64)> = None;
        let mut best_next: Option<&Orientation> = None;

        for orient in &spec.orientations {
            if orient.width > self.sheet_l || orient.height > self.sheet_w {
                continue;
            }
            let x_start = if self.cursor_x == 0.0 {
                0.0
            } else {
                self.cursor_x + SOLVER_GAP_MM
            };
            if x_start + orient.width <= self.sheet_l
                && self.shelf_y + orient.height <= self.sheet_w
            {
                let new_shelf_h = self.shelf_height.max(orient.height);
                let replace = best_current.as_ref().is_none_or(|(_, h)| new_shelf_h < *h);
                if replace {
                    best_current = Some((orient, new_shelf_h));
                }
            }
            let replace_next = best_next
                .as_ref()
                .is_none_or(|best| orient.height < best.height);
            if replace_next {
                best_next = Some(orient);
            }
        }

        if let Some((orient, new_shelf_h)) = best_current {
            let x = if self.cursor_x == 0.0 {
                0.0
            } else {
                self.cursor_x + SOLVER_GAP_MM
            };
            let y = self.shelf_y;
            self.cursor_x = x + orient.width;
            self.shelf_height = new_shelf_h;
            return Some((orient.angle_deg, anchor_for_box_origin(orient, x, y)));
        }

        if let Some(orient) = best_next {
            let next_y = if self.shelf_height == 0.0 {
                self.shelf_y
            } else {
                self.shelf_y + self.shelf_height + SOLVER_GAP_MM
            };
            if next_y + orient.height <= self.sheet_w && orient.width <= self.sheet_l {
                self.shelf_y = next_y;
                self.shelf_height = orient.height;
                self.cursor_x = orient.width;
                return Some((orient.angle_deg, anchor_for_box_origin(orient, 0.0, next_y)));
            }
        }

        None
    }
}

/// Fast row-by-row shelf packing baseline using rotated piece AABBs.
#[derive(Default)]
pub struct ShelfSolver;

impl Solver for ShelfSolver {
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
        let mut specs = expand_set_specs(instance, &CARDINAL_ANGLES);
        // Sort by minimum bounding height descending for tighter shelf rows.
        specs.sort_by(|a, b| {
            let ha = a
                .orientations
                .iter()
                .map(|o| o.height)
                .fold(f64::INFINITY, f64::min);
            let hb = b
                .orientations
                .iter()
                .map(|o| o.height)
                .fold(f64::INFINITY, f64::min);
            hb.total_cmp(&ha).then_with(|| b.area.total_cmp(&a.area))
        });

        let mut state = ShelfState::new(instance.length_mm(), instance.width_mm());
        Ok(pack_incremental_sets(
            instance,
            options.deadline,
            publish,
            |deadline| {
                let mut trial = state.clone();
                let mut placements = Vec::with_capacity(specs.len());
                for spec in &specs {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    let (angle_deg, translation_mm) = trial.place_piece(spec)?;
                    placements.push(make_placement(&spec.piece.id, angle_deg, translation_mm));
                }
                state = trial;
                Some(PlacedSet { placements })
            },
        ))
    }
}
