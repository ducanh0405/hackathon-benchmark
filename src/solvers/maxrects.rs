use std::time::Instant;

use crate::benchmark::solver::{SolveError, SolveOptions, Solver};
use crate::layout::model::{Instance, PlacedSet, Solution};

use super::common::{
    CARDINAL_ANGLES, DEADLINE_GUARD, Orientation, PieceSpec, SOLVER_GAP_MM, anchor_for_box_origin,
    expand_set_specs, make_placement, pack_incremental_sets,
};

#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn contains(self, other: Rect) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.x + other.w <= self.x + self.w
            && other.y + other.h <= self.y + self.h
    }

    fn intersects(self, other: Rect) -> bool {
        !(other.x >= self.x + self.w
            || other.x + other.w <= self.x
            || other.y >= self.y + self.h
            || other.y + other.h <= self.y)
    }
}

#[derive(Clone)]
struct MaxRectsState {
    sheet_l: f64,
    sheet_w: f64,
    free_rects: Vec<Rect>,
}

impl MaxRectsState {
    fn new(sheet_l: f64, sheet_w: f64) -> Self {
        Self {
            sheet_l,
            sheet_w,
            free_rects: vec![Rect {
                x: 0.0,
                y: 0.0,
                w: sheet_l,
                h: sheet_w,
            }],
        }
    }

    fn place_bssf(&mut self, spec: &PieceSpec<'_>) -> Option<(f64, [f64; 2])> {
        let mut best: Option<(f64, f64, Rect, &Orientation)> = None;
        for &free in &self.free_rects {
            for orient in &spec.orientations {
                if orient.width <= free.w && orient.height <= free.h {
                    let leftover_w = free.w - orient.width;
                    let leftover_h = free.h - orient.height;
                    let short_side = leftover_w.min(leftover_h);
                    let long_side = leftover_w.max(leftover_h);
                    let better =
                        best.as_ref()
                            .is_none_or(|&(best_short, best_long, best_rect, _)| {
                                short_side < best_short
                                    || (short_side == best_short
                                        && (long_side < best_long
                                            || (long_side == best_long
                                                && (free.x < best_rect.x
                                                    || (free.x == best_rect.x
                                                        && free.y < best_rect.y)))))
                            });
                    if better {
                        best = Some((short_side, long_side, free, orient));
                    }
                }
            }
        }

        let (_, _, chosen_free, orient) = best?;
        let placed = Rect {
            x: chosen_free.x,
            y: chosen_free.y,
            w: orient.width,
            h: orient.height,
        };
        let inflated = Rect {
            x: (placed.x - SOLVER_GAP_MM).max(0.0),
            y: (placed.y - SOLVER_GAP_MM).max(0.0),
            w: ((placed.x + placed.w + SOLVER_GAP_MM).min(self.sheet_l)
                - (placed.x - SOLVER_GAP_MM).max(0.0)),
            h: ((placed.y + placed.h + SOLVER_GAP_MM).min(self.sheet_w)
                - (placed.y - SOLVER_GAP_MM).max(0.0)),
        };

        self.split_free_rects(inflated);
        Some((
            orient.angle_deg,
            anchor_for_box_origin(orient, placed.x, placed.y),
        ))
    }

    fn split_free_rects(&mut self, used: Rect) {
        let mut next = Vec::with_capacity(self.free_rects.len() * 2);
        for &free in &self.free_rects {
            if !free.intersects(used) {
                next.push(free);
                continue;
            }
            if used.x > free.x {
                next.push(Rect {
                    x: free.x,
                    y: free.y,
                    w: used.x - free.x,
                    h: free.h,
                });
            }
            if used.x + used.w < free.x + free.w {
                let right = used.x + used.w;
                next.push(Rect {
                    x: right,
                    y: free.y,
                    w: (free.x + free.w) - right,
                    h: free.h,
                });
            }
            if used.y > free.y {
                next.push(Rect {
                    x: free.x,
                    y: free.y,
                    w: free.w,
                    h: used.y - free.y,
                });
            }
            if used.y + used.h < free.y + free.h {
                let top = used.y + used.h;
                next.push(Rect {
                    x: free.x,
                    y: top,
                    w: free.w,
                    h: (free.y + free.h) - top,
                });
            }
        }
        // Prune degenerate or contained free rectangles.
        next.retain(|r| r.w > 0.0 && r.h > 0.0);
        let mut pruned = Vec::with_capacity(next.len());
        for (i, &rect) in next.iter().enumerate() {
            let dominated = next
                .iter()
                .enumerate()
                .any(|(j, &other)| i != j && other.contains(rect));
            if !dominated {
                pruned.push(rect);
            }
        }
        self.free_rects = pruned;
    }
}

/// MaxRects Best Short Side Fit (BSSF) baseline with gap-inflated free-rect splitting.
#[derive(Default)]
pub struct MaxRectsSolver;

impl Solver for MaxRectsSolver {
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
        Ok(Self::pack(
            instance,
            options.deadline,
            options.deadline,
            publish,
        ))
    }
}

impl MaxRectsSolver {
    pub(crate) fn warm_start(instance: &Instance, cutoff: Instant) -> Solution {
        Self::pack(instance, cutoff + DEADLINE_GUARD, cutoff, &mut |_| {})
    }

    fn pack(
        instance: &Instance,
        deadline: Instant,
        cutoff: Instant,
        publish: &mut dyn FnMut(&Solution),
    ) -> Solution {
        let specs = expand_set_specs(instance, &CARDINAL_ANGLES);
        let mut state = MaxRectsState::new(instance.length_mm(), instance.width_mm());

        pack_incremental_sets(instance, deadline, publish, |_| {
            let mut trial = state.clone();
            let mut placements = Vec::with_capacity(specs.len());
            for spec in &specs {
                if Instant::now() >= cutoff {
                    return None;
                }
                let (angle_deg, translation_mm) = trial.place_bssf(spec)?;
                placements.push(make_placement(&spec.piece.id, angle_deg, translation_mm));
            }
            state = trial;
            Some(PlacedSet { placements })
        })
    }
}
