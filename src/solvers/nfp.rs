use std::collections::HashMap;
use std::time::Instant;

use crate::benchmark::solver::{SolveError, SolveOptions, Solver};
use crate::layout::model::{Instance, PlacedSet, Placement, Point, Shape, Solution};
use crate::validation::geometry::{Bounds, PlacedShape, within_sheet};

use super::blf::{consider_solution, fill_probe, new_probe};
use super::common::{
    CARDINAL_ANGLES, FINE_ANGLES, Orientation, PieceSpec, Rng, SOLVER_GAP_MM,
    anchor_for_box_origin, expand_set_specs, make_placement, pack_incremental_sets, past_deadline,
    upper_bound_sets,
};

// shortcut: search active 600mm frontier window, widen if huge pieces leave deep left pockets
const FRONTIER_WINDOW_MM: f64 = 600.0;
const MAX_NFP_OUTLINE_VERTICES: usize = 24;

type Segment = (Point, Point);
type NfpKey = (usize, usize, usize, usize);

#[derive(Clone)]
enum NfpOutline {
    Polygon(Vec<Point>),
    Circle(f64),
}

#[derive(Clone)]
struct PlacedEntry {
    piece_idx: usize,
    orient_idx: usize,
    origin: Point,
    shape: PlacedShape,
    bounds: Bounds,
}

fn simplify_outline(points: &[Point], max_vertices: usize) -> Vec<Point> {
    if points.len() <= max_vertices {
        return points.to_vec();
    }
    let mut cur = points.to_vec();
    for cos_thresh in [0.999, 0.995, 0.985, 0.97, 0.94] {
        if cur.len() <= max_vertices {
            break;
        }
        let mut next = Vec::with_capacity(cur.len());
        let n = cur.len();
        for i in 0..n {
            let a = cur[(i + n - 1) % n];
            let b = cur[i];
            let c = cur[(i + 1) % n];
            let u = [b[0] - a[0], b[1] - a[1]];
            let v = [c[0] - b[0], c[1] - b[1]];
            let lu = u[0].hypot(u[1]);
            let lv = v[0].hypot(v[1]);
            if lu <= 1e-9 || lv <= 1e-9 {
                continue;
            }
            let cos_turn = (u[0] * v[0] + u[1] * v[1]) / (lu * lv);
            let cross = u[0] * v[1] - u[1] * v[0];
            // Keep concave (reflex) corners and sharp convex turns.
            if cross < 0.0 || cos_turn < cos_thresh || next.len() + (n - i) <= 4 {
                next.push(b);
            }
        }
        if next.len() >= 3 {
            cur = next;
        }
    }
    if cur.len() > max_vertices {
        let step = cur.len() as f64 / max_vertices as f64;
        cur = (0..max_vertices)
            .map(|k| cur[((k as f64) * step) as usize % cur.len()])
            .collect();
    }
    cur
}

fn build_outline(piece: &Shape, orient: &Orientation) -> NfpOutline {
    match piece {
        Shape::Circle(c) => NfpOutline::Circle(c.radius_mm()),
        Shape::Polygon(_) => NfpOutline::Polygon(simplify_outline(
            &orient.shifted_points,
            MAX_NFP_OUTLINE_VERTICES,
        )),
    }
}

fn support_span(points: &[Point], normal: Point, tangent: Point) -> (Point, Point) {
    let mut min_dot = f64::INFINITY;
    for &p in points {
        min_dot = min_dot.min(p[0] * normal[0] + p[1] * normal[1]);
    }
    let mut min_t = f64::INFINITY;
    let mut max_t = f64::NEG_INFINITY;
    let mut p_min = points[0];
    let mut p_max = points[0];
    for &p in points {
        let d = p[0] * normal[0] + p[1] * normal[1];
        if d <= min_dot + 1e-4 {
            let t = p[0] * tangent[0] + p[1] * tangent[1];
            if t < min_t {
                min_t = t;
                p_min = p;
            }
            if t > max_t {
                max_t = t;
                p_max = p;
            }
        }
    }
    (p_min, p_max)
}

fn emit_poly_vs_poly(a: &[Point], b: &[Point], g: f64, out: &mut Vec<Segment>) {
    let na = a.len();
    for i in 0..na {
        let a1 = a[i];
        let a2 = a[(i + 1) % na];
        let dx = a2[0] - a1[0];
        let dy = a2[1] - a1[1];
        let len = dx.hypot(dy);
        if len <= 1e-9 {
            continue;
        }
        let n = [dy / len, -dx / len];
        let t = [dx / len, dy / len];
        let (b_min, b_max) = support_span(b, n, t);
        let p1 = [a1[0] + g * n[0] - b_max[0], a1[1] + g * n[1] - b_max[1]];
        let p2 = [a2[0] + g * n[0] - b_min[0], a2[1] + g * n[1] - b_min[1]];
        out.push((p1, p2));
    }

    let nb = b.len();
    for i in 0..nb {
        let b1 = b[i];
        let b2 = b[(i + 1) % nb];
        let dx = b2[0] - b1[0];
        let dy = b2[1] - b1[1];
        let len = dx.hypot(dy);
        if len <= 1e-9 {
            continue;
        }
        let n = [dy / len, -dx / len];
        let t = [dx / len, dy / len];
        let (a_min, a_max) = support_span(a, n, t);
        let p1 = [a_max[0] - g * n[0] - b1[0], a_max[1] - g * n[1] - b1[1]];
        let p2 = [a_min[0] - g * n[0] - b2[0], a_min[1] - g * n[1] - b2[1]];
        out.push((p1, p2));
    }
}

fn emit_corner_bevels(
    vertex: Point,
    shift: Point,
    n_prev: Point,
    n_next: Point,
    radius: f64,
    out: &mut Vec<Segment>,
) {
    // Only convex corners in CCW order sweep an outward circular arc.
    if n_prev[0] * n_next[1] - n_prev[1] * n_next[0] <= 1e-6 {
        return;
    }
    let mid = [n_prev[0] + n_next[0], n_prev[1] + n_next[1]];
    let len = mid[0].hypot(mid[1]);
    if len <= 1e-9 {
        return;
    }
    let n_mid = [mid[0] / len, mid[1] / len];
    let p0 = [
        vertex[0] + radius * n_prev[0] + shift[0],
        vertex[1] + radius * n_prev[1] + shift[1],
    ];
    let pm = [
        vertex[0] + radius * n_mid[0] + shift[0],
        vertex[1] + radius * n_mid[1] + shift[1],
    ];
    let p1 = [
        vertex[0] + radius * n_next[0] + shift[0],
        vertex[1] + radius * n_next[1] + shift[1],
    ];
    out.push((p0, pm));
    out.push((pm, p1));
}

fn compute_nfp_segments(a: &NfpOutline, b: &NfpOutline, g: f64) -> Vec<Segment> {
    let mut out = Vec::new();
    match (a, b) {
        (NfpOutline::Polygon(pa), NfpOutline::Polygon(pb)) => {
            emit_poly_vs_poly(pa, pb, g, &mut out);
        }
        (NfpOutline::Circle(ra), NfpOutline::Circle(rb)) => {
            let cx = ra - rb;
            let cy = ra - rb;
            let r = ra + rb + g;
            let steps = 16;
            for k in 0..steps {
                let a0 = (k as f64) * std::f64::consts::TAU / (steps as f64);
                let a1 = ((k + 1) as f64) * std::f64::consts::TAU / (steps as f64);
                out.push((
                    [cx + r * a0.cos(), cy + r * a0.sin()],
                    [cx + r * a1.cos(), cy + r * a1.sin()],
                ));
            }
        }
        (NfpOutline::Polygon(pa), NfpOutline::Circle(rb)) => {
            let r = rb + g;
            let shift = [-rb, -rb];
            let n = pa.len();
            let mut normals = Vec::with_capacity(n);
            for i in 0..n {
                let a1 = pa[i];
                let a2 = pa[(i + 1) % n];
                let dx = a2[0] - a1[0];
                let dy = a2[1] - a1[1];
                let len = dx.hypot(dy);
                if len <= 1e-9 {
                    normals.push([0.0, 0.0]);
                    continue;
                }
                let norm = [dy / len, -dx / len];
                normals.push(norm);
                out.push((
                    [
                        a1[0] + r * norm[0] + shift[0],
                        a1[1] + r * norm[1] + shift[1],
                    ],
                    [
                        a2[0] + r * norm[0] + shift[0],
                        a2[1] + r * norm[1] + shift[1],
                    ],
                ));
            }
            for i in 0..n {
                let prev = normals[(i + n - 1) % n];
                let next = normals[i];
                emit_corner_bevels(pa[i], shift, prev, next, r, &mut out);
            }
        }
        (NfpOutline::Circle(ra), NfpOutline::Polygon(pb)) => {
            let r = ra + g;
            let n = pb.len();
            for i in 0..n {
                let b1 = pb[i];
                let b2 = pb[(i + 1) % n];
                let dx = b2[0] - b1[0];
                let dy = b2[1] - b1[1];
                let len = dx.hypot(dy);
                if len <= 1e-9 {
                    continue;
                }
                let norm = [dy / len, -dx / len];
                out.push((
                    [ra - r * norm[0] - b1[0], ra - r * norm[1] - b1[1]],
                    [ra - r * norm[0] - b2[0], ra - r * norm[1] - b2[1]],
                ));
            }
        }
    }
    out
}

#[inline]
fn seg_bounds(s: Segment) -> Bounds {
    Bounds {
        min: [s.0[0].min(s.1[0]), s.0[1].min(s.1[1])],
        max: [s.0[0].max(s.1[0]), s.0[1].max(s.1[1])],
    }
}

#[inline]
fn bounds_overlap(a: Bounds, b: Bounds) -> bool {
    !(a.max[0] < b.min[0] - 1e-6
        || b.max[0] < a.min[0] - 1e-6
        || a.max[1] < b.min[1] - 1e-6
        || b.max[1] < a.min[1] - 1e-6)
}

#[inline]
fn in_ifp(p: Point, ifp: Bounds) -> bool {
    p[0] >= ifp.min[0] - 1e-6
        && p[0] <= ifp.max[0] + 1e-6
        && p[1] >= ifp.min[1] - 1e-6
        && p[1] <= ifp.max[1] + 1e-6
}

fn segment_intersection(s1: Segment, s2: Segment) -> Option<Point> {
    let (a, b) = s1;
    let (c, d) = s2;
    let r = [b[0] - a[0], b[1] - a[1]];
    let s = [d[0] - c[0], d[1] - c[1]];
    let denom = r[0] * s[1] - r[1] * s[0];
    if denom.abs() <= 1e-10 {
        return None;
    }
    let ac = [c[0] - a[0], c[1] - a[1]];
    let t = (ac[0] * s[1] - ac[1] * s[0]) / denom;
    let u = (ac[0] * r[1] - ac[1] * r[0]) / denom;
    if (-1e-7..=1.0 + 1e-7).contains(&t) && (-1e-7..=1.0 + 1e-7).contains(&u) {
        Some([a[0] + t * r[0], a[1] + t * r[1]])
    } else {
        None
    }
}

fn clip_to_ifp_boundaries(s: Segment, ifp: Bounds, out: &mut Vec<Point>) {
    let (a, b) = s;
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    if in_ifp(a, ifp) {
        out.push(a);
    }
    if in_ifp(b, ifp) {
        out.push(b);
    }
    if dy.abs() > 1e-10 {
        for y in [ifp.min[1], ifp.max[1]] {
            let t = (y - a[1]) / dy;
            if (-1e-7..=1.0 + 1e-7).contains(&t) {
                let p = [a[0] + t * dx, y];
                if in_ifp(p, ifp) {
                    out.push(p);
                }
            }
        }
    }
    if dx.abs() > 1e-10 {
        for x in [ifp.min[0], ifp.max[0]] {
            let t = (x - a[0]) / dx;
            if (-1e-7..=1.0 + 1e-7).contains(&t) {
                let p = [x, a[1] + t * dy];
                if in_ifp(p, ifp) {
                    out.push(p);
                }
            }
        }
    }
}

struct NfpCache {
    outlines: Vec<Vec<NfpOutline>>,
    templates: HashMap<NfpKey, Vec<Segment>>,
}

impl NfpCache {
    fn new(specs: &[PieceSpec<'_>]) -> Self {
        let max_idx = specs.iter().map(|s| s.piece_idx).max().unwrap_or(0) + 1;
        let mut outlines = vec![Vec::new(); max_idx];
        for spec in specs {
            if outlines[spec.piece_idx].is_empty() {
                outlines[spec.piece_idx] = spec
                    .orientations
                    .iter()
                    .map(|o| build_outline(&spec.piece.shape, o))
                    .collect();
            }
        }
        Self {
            outlines,
            templates: HashMap::new(),
        }
    }

    fn get(
        &mut self,
        type_a: usize,
        orient_a: usize,
        type_b: usize,
        orient_b: usize,
    ) -> &[Segment] {
        let key = (type_a, orient_a, type_b, orient_b);
        self.templates.entry(key).or_insert_with(|| {
            compute_nfp_segments(
                &self.outlines[type_a][orient_a],
                &self.outlines[type_b][orient_b],
                SOLVER_GAP_MM,
            )
        })
    }
}

#[derive(Clone)]
struct NfpState {
    sheet_l: f64,
    sheet_w: f64,
    placed: Vec<PlacedEntry>,
    max_x: f64,
}

impl NfpState {
    fn new(sheet_l: f64, sheet_w: f64) -> Self {
        Self {
            sheet_l,
            sheet_w,
            placed: Vec::new(),
            max_x: 0.0,
        }
    }

    fn x_floor(&self, piece_w: f64) -> f64 {
        (self.max_x - FRONTIER_WINDOW_MM.max(piece_w * 1.1)).max(0.0)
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
                let other = &self.placed[idx];
                probe.clears(bounds, &other.shape, other.bounds, SOLVER_GAP_MM)
            })
        };

        let mut lo = x_min;
        let mut hi = x;
        for _ in 0..6 {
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
        for _ in 0..6 {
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

    fn generate_candidates(
        &self,
        spec: &PieceSpec<'_>,
        orient_idx: usize,
        ifp: Bounds,
        frontier: &[usize],
        cache: &mut NfpCache,
        deadline: Instant,
    ) -> Option<Vec<Point>> {
        let orient = &spec.orientations[orient_idx];
        let mut candidates = Vec::with_capacity(256);
        candidates.push([ifp.min[0], ifp.min[1]]);
        candidates.push([ifp.min[0], ifp.max[1]]);

        // Collect shifted NFP segments intersecting IFP per frontier piece.
        let mut piece_segs: Vec<(Bounds, Vec<(Segment, Bounds)>)> =
            Vec::with_capacity(frontier.len());
        for &idx in frontier {
            if past_deadline(deadline) {
                return None;
            }
            let entry = &self.placed[idx];
            let segs = cache.get(
                entry.piece_idx,
                entry.orient_idx,
                spec.piece_idx,
                orient_idx,
            );
            let ox = entry.origin[0];
            let oy = entry.origin[1];
            let mut filtered = Vec::new();
            for &(s0, s1) in segs {
                let shifted = ([s0[0] + ox, s0[1] + oy], [s1[0] + ox, s1[1] + oy]);
                let sb = seg_bounds(shifted);
                if bounds_overlap(sb, ifp) {
                    clip_to_ifp_boundaries(shifted, ifp, &mut candidates);
                    filtered.push((shifted, sb));
                }
            }
            if !filtered.is_empty() {
                piece_segs.push((entry.bounds, filtered));
            }
        }

        // Self-intersections within each concave piece's NFP yield exact inner-pocket corners.
        for (_, segs) in &piece_segs {
            for i in 0..segs.len() {
                if i & 15 == 0 && past_deadline(deadline) {
                    return None;
                }
                let (s1, b1) = segs[i];
                for &(s2, b2) in &segs[i + 1..] {
                    if !bounds_overlap(b1, b2) {
                        continue;
                    }
                    if let Some(p) = segment_intersection(s1, s2)
                        && in_ifp(p, ifp)
                    {
                        candidates.push(p);
                    }
                }
            }
        }

        // Pairwise NFP intersections between nearby placed pieces yield tight interlocking vertices.
        let reach = orient.width.max(orient.height) + 2.0 * SOLVER_GAP_MM;
        for i in 0..piece_segs.len() {
            let (ba, ref segs_a) = piece_segs[i];
            for (bb, segs_b) in &piece_segs[i + 1..] {
                if past_deadline(deadline) {
                    return None;
                }
                if ba.clears(*bb, reach) {
                    continue;
                }
                for &(s1, b1) in segs_a {
                    for &(s2, b2) in segs_b {
                        if !bounds_overlap(b1, b2) {
                            continue;
                        }
                        if let Some(p) = segment_intersection(s1, s2)
                            && in_ifp(p, ifp)
                        {
                            candidates.push(p);
                        }
                    }
                }
            }
        }

        for p in &mut candidates {
            p[0] = p[0].clamp(ifp.min[0], ifp.max[0]);
            p[1] = p[1].clamp(ifp.min[1], ifp.max[1]);
        }
        candidates.sort_by(|a, b| a[0].total_cmp(&b[0]).then_with(|| a[1].total_cmp(&b[1])));
        let mut deduped: Vec<Point> = Vec::with_capacity(candidates.len());
        for p in candidates {
            let dup = deduped.last().is_some_and(|prev| {
                (p[0] - prev[0]).abs() <= 1e-3 && (p[1] - prev[1]).abs() <= 1e-3
            });
            if !dup {
                deduped.push(p);
            }
        }
        Some(deduped)
    }

    fn place_piece(
        &mut self,
        spec: &PieceSpec<'_>,
        cache: &mut NfpCache,
        deadline: Instant,
    ) -> Option<(usize, f64, Point)> {
        let max_w = spec
            .orientations
            .iter()
            .map(|o| o.width)
            .fold(0.0_f64, f64::max);
        let x_min = self.x_floor(max_w);
        let cutoff = x_min - SOLVER_GAP_MM - 1e-3;
        let mut frontier: Vec<usize> = self
            .placed
            .iter()
            .enumerate()
            .filter_map(|(i, e)| (e.bounds.max[0] >= cutoff).then_some(i))
            .collect();

        let mut best: Option<(f64, f64, usize, f64, PlacedShape, Bounds, Point)> = None;

        for (orient_idx, orient) in spec.orientations.iter().enumerate() {
            if orient.width > self.sheet_l || orient.height > self.sheet_w {
                continue;
            }
            if past_deadline(deadline) {
                return None;
            }
            let ifp = Bounds {
                min: [x_min, 0.0],
                max: [
                    (self.sheet_l - orient.width).max(x_min),
                    (self.sheet_w - orient.height).max(0.0),
                ],
            };
            if x_min + orient.width > self.sheet_l {
                continue;
            }
            let candidates =
                self.generate_candidates(spec, orient_idx, ifp, &frontier, cache, deadline)?;
            let mut probe = new_probe(spec, orient);
            let mut first_valid: Option<Point> = None;

            for (probe_idx, [cx, cy]) in candidates.into_iter().enumerate() {
                if probe_idx & 31 == 0 && past_deadline(deadline) {
                    return None;
                }
                if let Some(&(gbx, _, _, _, _, _, _)) = best.as_ref()
                    && cx - orient.width > gbx + 1e-6
                {
                    break;
                }
                let bounds = fill_probe(spec, orient, cx, cy, &mut probe);
                if fits_frontier(
                    &probe,
                    bounds,
                    self.sheet_l,
                    self.sheet_w,
                    &self.placed,
                    &mut frontier,
                ) {
                    first_valid = Some([cx, cy]);
                    break;
                }
            }

            let Some(pt) = first_valid else {
                continue;
            };
            let Some((bounds, translation)) =
                self.compact_position(spec, orient, x_min, pt, &frontier, &mut probe)
            else {
                continue;
            };
            let px = bounds.min[0];
            let py = bounds.min[1];
            let better = best.as_ref().is_none_or(|&(bx, by, _, _, _, _, _)| {
                px < bx - 1e-6 || ((px - bx).abs() <= 1e-6 && py < by - 1e-6)
            });
            if better {
                best = Some((
                    px,
                    py,
                    orient_idx,
                    orient.angle_deg,
                    probe,
                    bounds,
                    translation,
                ));
            }
        }

        let (_, _, orient_idx, angle_deg, shape, bounds, translation) = best?;
        self.max_x = self.max_x.max(bounds.max[0]);
        self.placed.push(PlacedEntry {
            piece_idx: spec.piece_idx,
            orient_idx,
            origin: bounds.min,
            shape,
            bounds,
        });
        Some((orient_idx, angle_deg, translation))
    }
}

fn fits_frontier(
    probe: &PlacedShape,
    bounds: Bounds,
    sheet_l: f64,
    sheet_w: f64,
    placed: &[PlacedEntry],
    frontier: &mut [usize],
) -> bool {
    if !within_sheet(bounds, sheet_l, sheet_w, 0.0) {
        return false;
    }
    for i in 0..frontier.len() {
        let other = &placed[frontier[i]];
        if !probe.clears(bounds, &other.shape, other.bounds, SOLVER_GAP_MM) {
            frontier.swap(0, i);
            return false;
        }
    }
    true
}

fn run_nfp_ordering(
    instance: &Instance,
    specs: &[PieceSpec<'_>],
    cache: &mut NfpCache,
    deadline: Instant,
    publish: &mut dyn FnMut(&Solution),
) -> Solution {
    let mut state = NfpState::new(instance.length_mm(), instance.width_mm());
    pack_incremental_sets(instance, deadline, publish, |dl| {
        let mut trial = state.clone();
        let mut placements: Vec<Placement> = Vec::with_capacity(specs.len());
        for spec in specs {
            if past_deadline(dl) {
                return None;
            }
            let (_, angle_deg, translation_mm) = trial.place_piece(spec, cache, dl)?;
            placements.push(make_placement(&spec.piece.id, angle_deg, translation_mm));
        }
        state = trial;
        Some(PlacedSet { placements })
    })
}

/// NFP/IFP-guided Bottom-Left Fill solver with exact polygon/circle verification.
#[derive(Default)]
pub struct BlfNfpSolver;

impl Solver for BlfNfpSolver {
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
        let mut cache_cardinal = NfpCache::new(&base_cardinal);
        let mut best: Option<(usize, f64, Solution)> = None;

        let now = Instant::now();
        let total = options.deadline.saturating_duration_since(now);
        let pass1_dl = (now + total.mul_f64(0.45)).min(options.deadline);
        let initial = run_nfp_ordering(
            instance,
            &base_cardinal,
            &mut cache_cardinal,
            pass1_dl,
            &mut |s| consider_solution(instance, &mut best, s.clone(), options.deadline, publish),
        );
        consider_solution(instance, &mut best, initial, options.deadline, publish);

        if best.as_ref().is_some_and(|(s, _, _)| *s >= upper) || past_deadline(options.deadline) {
            return Ok(best.map_or_else(Solution::default, |(_, _, s)| s));
        }

        // Pass 2: bounding-height descending with cardinal angles.
        let rem2 = options.deadline.saturating_duration_since(Instant::now());
        let pass2_dl = (Instant::now() + rem2.mul_f64(0.30)).min(options.deadline);
        let mut by_height = base_cardinal.clone();
        by_height.sort_by(|a, b| {
            let ha = a.orientations[0].height;
            let hb = b.orientations[0].height;
            hb.total_cmp(&ha).then_with(|| b.area.total_cmp(&a.area))
        });
        let sol = run_nfp_ordering(
            instance,
            &by_height,
            &mut cache_cardinal,
            pass2_dl,
            &mut |_| {},
        );
        consider_solution(instance, &mut best, sol, options.deadline, publish);

        // Pass 3..6: seeded random shuffles alternating cardinal and fine angles.
        let base_fine = expand_set_specs(instance, &FINE_ANGLES);
        let mut cache_fine = NfpCache::new(&base_fine);
        let mut rng = Rng::new(options.seed);
        let mut shuf_cardinal = base_cardinal;
        let mut shuf_fine = base_fine;
        let random_passes = 4_u32;
        for pass in 0..random_passes {
            if past_deadline(options.deadline) || best.as_ref().is_some_and(|(s, _, _)| *s >= upper)
            {
                break;
            }
            let left = random_passes - pass;
            let rem = options.deadline.saturating_duration_since(Instant::now());
            let pass_dl = (Instant::now() + rem / left).min(options.deadline);
            let sol = if pass % 2 == 0 {
                rng.shuffle(&mut shuf_cardinal);
                run_nfp_ordering(
                    instance,
                    &shuf_cardinal,
                    &mut cache_cardinal,
                    pass_dl,
                    &mut |_| {},
                )
            } else {
                rng.shuffle(&mut shuf_fine);
                run_nfp_ordering(instance, &shuf_fine, &mut cache_fine, pass_dl, &mut |_| {})
            };
            consider_solution(instance, &mut best, sol, options.deadline, publish);
        }

        Ok(best.map_or_else(Solution::default, |(_, _, s)| s))
    }
}
