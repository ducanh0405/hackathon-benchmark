use std::time::Instant;

use crate::benchmark::solver::{SolveError, SolveOptions, Solver};
use crate::contest::rules::Profile;
use crate::layout::model::{Instance, PlacedSet, Placement, Point, Shape, Solution};
use crate::validation::geometry::{Bounds, PlacedShape, within_sheet};

use super::common::{
    CARDINAL_ANGLES, DEADLINE_GUARD, FINE_ANGLES, Orientation, PieceSpec, Rng, SOLVER_GAP_MM,
    anchor_for_box_origin, build_placed_shape, make_placement, pack_incremental_sets,
    past_deadline, piece_area, piece_orientations, upper_bound_sets,
};

/// Active strip window behind `max_x` kept open for nesting into concavities.
// shortcut: search active 500mm frontier window, widen if huge pieces leave deep left pockets
const FRONTIER_WINDOW_MM: f64 = 500.0;

#[derive(Clone)]
struct BlfState {
    sheet_l: f64,
    sheet_w: f64,
    placed: Vec<(PlacedShape, Bounds)>,
    max_x: f64,
}

impl BlfState {
    fn new(instance: &Instance) -> Self {
        let placed = if instance.profile() == Profile::Generic {
            instance
                .defects()
                .unwrap_or_default()
                .iter()
                .map(|defect| {
                    let max = [defect.x + defect.w, defect.y + defect.h];
                    let shape = PlacedShape::Polygon(vec![
                        [defect.x, defect.y],
                        [max[0], defect.y],
                        max,
                        [defect.x, max[1]],
                    ]);
                    let bounds = Bounds {
                        min: [defect.x, defect.y],
                        max,
                    };
                    (shape, bounds)
                })
                .collect()
        } else {
            Vec::new()
        };
        Self {
            sheet_l: instance.length_mm(),
            sheet_w: instance.width_mm(),
            placed,
            max_x: 0.0,
        }
    }

    fn x_floor(&self, piece_w: f64) -> f64 {
        (self.max_x - FRONTIER_WINDOW_MM.max(piece_w * 1.1)).max(0.0)
    }

    fn candidate_ys(&self, x_min: f64) -> Vec<f64> {
        let cutoff = x_min - SOLVER_GAP_MM - 1e-3;
        let mut ys = Vec::with_capacity(65);
        ys.push(0.0);
        for (shape, b) in &self.placed {
            if b.max[0] < cutoff {
                continue;
            }
            ys.push(b.min[1]);
            ys.push(b.max[1] + SOLVER_GAP_MM);
            // Include interior horizontal ledges of concave polygons so pockets are probed.
            if let PlacedShape::Polygon(verts) = shape {
                let n = verts.len();
                for i in 0..n {
                    let a = verts[i];
                    let c = verts[(i + 1) % n];
                    if (a[1] - c[1]).abs() <= 1e-3 && a[1] > b.min[1] + 1.0 && a[1] < b.max[1] - 1.0
                    {
                        ys.push(a[1] + SOLVER_GAP_MM);
                    }
                }
            }
        }
        dedup_coords(&mut ys, 1e-4);
        // shortcut: thin y-candidates above 32 to 4mm spacing, blf_nfp uses exact NFP vertices
        if ys.len() > 32 {
            dedup_coords(&mut ys, 4.0);
        }
        ys
    }

    fn compact_position(
        &self,
        spec: &PieceSpec<'_>,
        orient: &Orientation,
        x_min: f64,
        [mut x, mut y]: Point,
        frontier: &[usize],
        probe: &mut PlacedShape,
    ) -> Option<(Bounds, Point)> {
        let fits = |tx: f64, ty: f64, probe: &mut PlacedShape| -> bool {
            if tx < x_min
                || ty < 0.0
                || tx + orient.width > self.sheet_l
                || ty + orient.height > self.sheet_w
            {
                return false;
            }
            let bounds = fill_probe(spec, orient, tx, ty, probe);
            if !within_sheet(bounds, self.sheet_l, self.sheet_w, 0.0) {
                return false;
            }
            frontier.iter().all(|&idx| {
                let (other_shape, other_bounds) = &self.placed[idx];
                probe.clears(bounds, other_shape, *other_bounds, SOLVER_GAP_MM)
            })
        };

        let mut lo = x_min;
        let mut hi = x;
        for _ in 0..8 {
            let mid = 0.5 * (lo + hi);
            if fits(mid, y, probe) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        x = hi;

        let mut lo = 0.0;
        let mut hi = y;
        for _ in 0..8 {
            let mid = 0.5 * (lo + hi);
            if fits(x, mid, probe) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        y = hi;

        if !fits(x, y, probe) {
            return None;
        }
        let bounds = fill_probe(spec, orient, x, y, probe);
        Some((bounds, anchor_for_box_origin(orient, x, y)))
    }

    fn place_piece(&mut self, spec: &PieceSpec<'_>, deadline: Instant) -> Option<(f64, Point)> {
        let max_w = spec
            .orientations
            .iter()
            .map(|o| o.width)
            .fold(0.0_f64, f64::max);
        let x_min = self.x_floor(max_w);
        let cutoff = x_min - SOLVER_GAP_MM - 1e-3;
        let frontier: Vec<usize> = self
            .placed
            .iter()
            .enumerate()
            .filter_map(|(i, (_, b))| (b.max[0] >= cutoff).then_some(i))
            .collect();
        let ys = self.candidate_ys(x_min);
        let mut band = Vec::with_capacity(frontier.len());
        let mut xs = Vec::with_capacity(64);
        let mut best: Option<(f64, f64, f64, PlacedShape, Bounds, Point)> = None;

        for orient in &spec.orientations {
            if orient.width > self.sheet_l || orient.height > self.sheet_w {
                continue;
            }
            if past_deadline(deadline) {
                return None;
            }
            let mut probe = new_probe(spec, orient);
            let mut orient_best: Option<(f64, f64)> = None;

            'y_loop: for &y in &ys {
                if y + orient.height > self.sheet_w {
                    continue;
                }
                if past_deadline(deadline) {
                    return None;
                }

                let y_lo = y - SOLVER_GAP_MM - 1e-3;
                let y_hi = y + orient.height + SOLVER_GAP_MM + 1e-3;
                band.clear();
                xs.clear();
                xs.push(x_min);
                for &idx in &frontier {
                    let (shape, b) = &self.placed[idx];
                    if b.max[1] >= y_lo && b.min[1] <= y_hi {
                        band.push(idx);
                        push_band_xs(shape, *b, y_lo, y_hi, x_min, &mut xs);
                    }
                }
                dedup_coords(&mut xs, 1e-4);

                for &x in &xs {
                    if x < x_min || x + orient.width > self.sheet_l {
                        continue;
                    }
                    if let Some((bx, by)) = orient_best
                        && (x > bx + 1e-6 || ((x - bx).abs() <= 1e-6 && y >= by))
                    {
                        break;
                    }
                    if let Some(&(gbx, _, _, _, _, _)) = best.as_ref()
                        && x - orient.width > gbx
                    {
                        break;
                    }
                    let bounds = fill_probe(spec, orient, x, y, &mut probe);
                    if fits_band(
                        &probe,
                        bounds,
                        self.sheet_l,
                        self.sheet_w,
                        &self.placed,
                        &mut band,
                    ) {
                        orient_best = Some((x, y));
                        if (x - x_min).abs() <= 1e-6 && y == 0.0 {
                            break 'y_loop;
                        }
                        break;
                    }
                }
            }

            let Some((ox, oy)) = orient_best else {
                continue;
            };
            let Some((bounds, translation)) =
                self.compact_position(spec, orient, x_min, [ox, oy], &frontier, &mut probe)
            else {
                continue;
            };
            let px = bounds.min[0];
            let py = bounds.min[1];
            let better = best.as_ref().is_none_or(|&(bx, by, _, _, _, _)| {
                px < bx - 1e-6 || ((px - bx).abs() <= 1e-6 && py < by - 1e-6)
            });
            if better {
                best = Some((px, py, orient.angle_deg, probe, bounds, translation));
            }
        }

        let (_, _, angle_deg, shape, bounds, translation) = best?;
        self.max_x = self.max_x.max(bounds.max[0]);
        self.placed.push((shape, bounds));
        Some((angle_deg, translation))
    }
}

pub(crate) fn new_probe(spec: &PieceSpec<'_>, orient: &Orientation) -> PlacedShape {
    match &spec.piece.shape {
        Shape::Circle(c) => PlacedShape::Circle {
            center: [0.0, 0.0],
            radius: c.radius_mm(),
        },
        Shape::Polygon(_) => PlacedShape::Polygon(Vec::with_capacity(orient.shifted_points.len())),
    }
}

#[inline]
pub(crate) fn fill_probe(
    spec: &PieceSpec<'_>,
    orient: &Orientation,
    x: f64,
    y: f64,
    probe: &mut PlacedShape,
) -> Bounds {
    match (probe, &spec.piece.shape) {
        (PlacedShape::Circle { center, .. }, Shape::Circle(c)) => {
            let r = c.radius_mm();
            *center = [x + r, y + r];
        }
        (PlacedShape::Polygon(verts), Shape::Polygon(_)) => {
            verts.clear();
            verts.extend(
                orient
                    .shifted_points
                    .iter()
                    .map(|&[px, py]| [px + x, py + y]),
            );
        }
        _ => unreachable!(),
    }
    Bounds {
        min: [x, y],
        max: [x + orient.width, y + orient.height],
    }
}

fn fits_band(
    probe: &PlacedShape,
    bounds: Bounds,
    sheet_l: f64,
    sheet_w: f64,
    placed: &[(PlacedShape, Bounds)],
    band: &mut [usize],
) -> bool {
    if !within_sheet(bounds, sheet_l, sheet_w, 0.0) {
        return false;
    }
    for i in 0..band.len() {
        let (other_shape, other_bounds) = &placed[band[i]];
        if !probe.clears(bounds, other_shape, *other_bounds, SOLVER_GAP_MM) {
            band.swap(0, i);
            return false;
        }
    }
    true
}

fn push_band_xs(
    shape: &PlacedShape,
    bounds: Bounds,
    y_lo: f64,
    y_hi: f64,
    x_min: f64,
    xs: &mut Vec<f64>,
) {
    if bounds.max[0] + SOLVER_GAP_MM >= x_min {
        xs.push(bounds.max[0] + SOLVER_GAP_MM);
    }
    match shape {
        PlacedShape::Circle {
            center: [cx, cy],
            radius,
        } => {
            let dy = if *cy < y_lo {
                y_lo - *cy
            } else if *cy > y_hi {
                *cy - y_hi
            } else {
                0.0
            };
            let r_eff = *radius + SOLVER_GAP_MM;
            if dy < r_eff {
                let x = *cx + (r_eff * r_eff - dy * dy).sqrt();
                if x >= x_min {
                    xs.push(x);
                }
            }
        }
        PlacedShape::Polygon(verts) => {
            let mut max_x = f64::NEG_INFINITY;
            let n = verts.len();
            for k in 0..n {
                let a = verts[k];
                let b = verts[(k + 1) % n];
                if a[1] >= y_lo && a[1] <= y_hi {
                    max_x = max_x.max(a[0]);
                }
                let dy = b[1] - a[1];
                if dy.abs() > 1e-12 {
                    for clip_y in [y_lo, y_hi] {
                        if (a[1] < clip_y) != (b[1] < clip_y) {
                            let t = (clip_y - a[1]) / dy;
                            max_x = max_x.max(a[0] + t * (b[0] - a[0]));
                        }
                    }
                }
            }
            if max_x.is_finite() && max_x + SOLVER_GAP_MM >= x_min {
                xs.push(max_x + SOLVER_GAP_MM);
            }
        }
    }
}

fn dedup_coords(coords: &mut Vec<f64>, min_step: f64) {
    coords.sort_by(f64::total_cmp);
    let mut out: Vec<f64> = Vec::with_capacity(coords.len());
    for &c in coords.iter() {
        if out.last().is_none_or(|&prev| c - prev > min_step) {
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
    let mut state = BlfState::new(instance);
    pack_incremental_sets(instance, deadline, publish, |dl| {
        let mut trial = state.clone();
        let mut placements: Vec<Placement> = Vec::with_capacity(specs.len());
        for spec in specs {
            if past_deadline(dl) {
                return None;
            }
            let (angle_deg, translation_mm) = trial.place_piece(spec, dl)?;
            placements.push(make_placement(&spec.piece.id, angle_deg, translation_mm));
        }
        state = trial;
        Some(PlacedSet { placements })
    })
}

fn blf_specs<'a>(instance: &'a Instance, defaults: &[f64]) -> Vec<PieceSpec<'a>> {
    let constrained_angles = if instance.profile() == Profile::Generic {
        instance.allowed_angles()
    } else {
        None
    };
    let angles = constrained_angles.unwrap_or(defaults);
    let mut specs = Vec::new();
    for (piece_idx, piece) in instance.pieces().iter().enumerate() {
        let mut orientations = piece_orientations(piece, angles);
        if constrained_angles.is_some() && matches!(&piece.shape, Shape::Circle(_)) {
            orientations = angles
                .first()
                .and_then(|angle| {
                    orientations.first().cloned().map(|mut orientation| {
                        orientation.angle_deg = *angle;
                        orientation
                    })
                })
                .into_iter()
                .collect();
        }
        for _ in 0..piece.quantity {
            specs.push(PieceSpec {
                piece_idx,
                piece,
                area: piece_area(piece),
                orientations: orientations.clone(),
            });
        }
    }
    specs.sort_by(|a, b| {
        b.area
            .total_cmp(&a.area)
            .then_with(|| a.piece.id.cmp(&b.piece.id))
    });
    specs
}

pub(crate) fn solution_used_length(instance: &Instance, solution: &Solution) -> f64 {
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
        let specs = blf_specs(instance, &CARDINAL_ANGLES);
        Ok(run_blf_ordering(
            instance,
            &specs,
            options.deadline,
            publish,
        ))
    }
}

pub(crate) fn consider_solution(
    instance: &Instance,
    best: &mut Option<(usize, f64, Solution)>,
    candidate: Solution,
    deadline: Instant,
    publish: &mut dyn FnMut(&Solution),
) {
    let sets = candidate.sets.len();
    let used = solution_used_length(instance, &candidate);
    let better = best.as_ref().is_none_or(|(best_sets, best_used, _)| {
        sets > *best_sets || (sets == *best_sets && used < *best_used)
    });
    if better {
        if !past_deadline(deadline) {
            publish(&candidate);
        }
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
        if upper == 0 || past_deadline(options.deadline) {
            return Ok(Solution::default());
        }
        let base_cardinal = blf_specs(instance, &CARDINAL_ANGLES);
        if base_cardinal
            .iter()
            .any(|spec| spec.orientations.is_empty())
        {
            return Ok(Solution::default());
        }
        let mut best: Option<(usize, f64, Solution)> = None;

        // Pass 1: area-descending, 4 cardinal angles, with the full deadline.
        let initial = run_blf_ordering(instance, &base_cardinal, options.deadline, &mut |s| {
            consider_solution(instance, &mut best, s.clone(), options.deadline, publish);
        });
        consider_solution(instance, &mut best, initial, options.deadline, publish);

        if best.as_ref().is_some_and(|(s, _, _)| *s >= upper) || past_deadline(options.deadline) {
            return Ok(best.map_or_else(Solution::default, |(_, _, s)| s));
        }

        let base_fine = blf_specs(instance, &FINE_ANGLES);
        let mut by_height = base_fine.clone();
        by_height.sort_by(|a, b| {
            let ha = a.orientations[0].height;
            let hb = b.orientations[0].height;
            hb.total_cmp(&ha).then_with(|| b.area.total_cmp(&a.area))
        });
        // Divide usable time, leaving the shared guard outside each slice.
        let start = Instant::now() + DEADLINE_GUARD;
        let rem2 = options.deadline.saturating_duration_since(start);
        let pass2_dl = (start + rem2 / 4).min(options.deadline);
        let sol = run_blf_ordering(instance, &by_height, pass2_dl, &mut |_| {});
        consider_solution(instance, &mut best, sol, options.deadline, publish);

        // Pass 3..10: seeded random permutations split evenly across remaining budget.
        let mut rng = Rng::new(options.seed);
        let mut shuffled = base_fine;
        let random_passes = 8_u32;
        for pass in 0..random_passes {
            if past_deadline(options.deadline) || best.as_ref().is_some_and(|(s, _, _)| *s >= upper)
            {
                break;
            }
            let left = random_passes - pass;
            let start = Instant::now() + DEADLINE_GUARD;
            let rem = options.deadline.saturating_duration_since(start);
            let pass_dl = (start + rem / left).min(options.deadline);
            rng.shuffle(&mut shuffled);
            let sol = run_blf_ordering(instance, &shuffled, pass_dl, &mut |_| {});
            consider_solution(instance, &mut best, sol, options.deadline, publish);
        }

        Ok(best.map_or_else(Solution::default, |(_, _, s)| s))
    }
}
