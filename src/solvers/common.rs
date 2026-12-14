use std::time::{Duration, Instant};

use crate::contest::rules::GAP_MM;
use crate::layout::model::{Instance, PieceType, PlacedSet, Placement, Point, Shape, Solution};
use crate::validation::geometry::{Bounds, PlacedShape, RigidTransform};

/// Small safety margin above `GAP_MM` to absorb floating-point rounding on export.
pub(crate) const SOLVER_GAP_MM: f64 = GAP_MM + 1e-5;

/// Stop searching before `deadline` so final verification/return never trips `elapsed > budget`.
pub(crate) const DEADLINE_GUARD: Duration = Duration::from_millis(200);

#[inline]
pub(crate) fn past_deadline(deadline: Instant) -> bool {
    Instant::now() + DEADLINE_GUARD >= deadline
}

pub(crate) const CARDINAL_ANGLES: [f64; 4] = [0.0, 90.0, 180.0, 270.0];
pub(crate) const FINE_ANGLES: [f64; 8] = [0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0];

#[derive(Clone, Debug)]
pub(crate) struct Orientation {
    pub angle_deg: f64,
    pub local_bounds: Bounds,
    pub width: f64,
    pub height: f64,
    /// Pre-rotated polygon vertices shifted so `local_bounds.min` sits at `(0, 0)`.
    pub shifted_points: Vec<Point>,
}

#[derive(Clone, Debug)]
pub(crate) struct PieceSpec<'a> {
    pub piece_idx: usize,
    pub piece: &'a PieceType,
    pub area: f64,
    pub orientations: Vec<Orientation>,
}

/// Theoretical upper bound on complete sets that can fit on the sheet by area.
pub(crate) fn upper_bound_sets(instance: &Instance) -> usize {
    let sheet_area = instance.length_mm() * instance.width_mm();
    let set_area = instance.set_area_mm2();
    if !set_area.is_finite() || set_area <= 0.0 {
        return 0;
    }
    (sheet_area / set_area).floor() as usize
}

/// Build orientation variants for a single piece type.
pub(crate) fn piece_orientations(piece: &PieceType, angles: &[f64]) -> Vec<Orientation> {
    match &piece.shape {
        Shape::Circle(circle) => {
            let r = circle.radius_mm();
            let local_bounds = Bounds {
                min: [-r, -r],
                max: [r, r],
            };
            vec![Orientation {
                angle_deg: 0.0,
                local_bounds,
                width: 2.0 * r,
                height: 2.0 * r,
                shifted_points: Vec::new(),
            }]
        }
        Shape::Polygon(polygon) => angles
            .iter()
            .filter_map(|&angle_deg| {
                let transform = RigidTransform::from_degrees(angle_deg, [0.0, 0.0])?;
                let points: Vec<Point> = polygon
                    .local_vertices()
                    .iter()
                    .map(|&p| transform.apply(p))
                    .collect();
                let local_bounds = Bounds::of(&points);
                let shifted_points = points
                    .into_iter()
                    .map(|[x, y]| [x - local_bounds.min[0], y - local_bounds.min[1]])
                    .collect();
                Some(Orientation {
                    angle_deg,
                    local_bounds,
                    width: local_bounds.max[0] - local_bounds.min[0],
                    height: local_bounds.max[1] - local_bounds.min[1],
                    shifted_points,
                })
            })
            .collect(),
    }
}

pub(crate) fn piece_area(piece: &PieceType) -> f64 {
    match &piece.shape {
        Shape::Circle(c) => std::f64::consts::PI * c.radius_mm() * c.radius_mm(),
        Shape::Polygon(p) => {
            let verts = p.local_vertices();
            let mut sum = 0.0;
            for i in 0..verts.len() {
                let a = verts[i];
                let b = verts[(i + 1) % verts.len()];
                sum += a[0] * b[1] - a[1] * b[0];
            }
            (sum * 0.5).abs()
        }
    }
}

/// Expand all piece types in one set according to their `quantity`, sorted by descending area.
pub(crate) fn expand_set_specs<'a>(instance: &'a Instance, angles: &[f64]) -> Vec<PieceSpec<'a>> {
    let mut specs = Vec::new();
    for (piece_idx, piece) in instance.pieces().iter().enumerate() {
        let area = piece_area(piece);
        let orientations = piece_orientations(piece, angles);
        for _ in 0..piece.quantity {
            specs.push(PieceSpec {
                piece_idx,
                piece,
                area,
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

/// Compute `translation_mm` so that the rotated piece's AABB bottom-left is at `(x, y)`.
pub(crate) fn anchor_for_box_origin(orient: &Orientation, x: f64, y: f64) -> Point {
    [
        x - orient.local_bounds.min[0],
        y - orient.local_bounds.min[1],
    ]
}

/// Construct a `PlacedShape` and its AABB for exact geometric checks.
pub(crate) fn build_placed_shape(
    piece: &PieceType,
    angle_deg: f64,
    translation_mm: Point,
) -> Option<(PlacedShape, Bounds)> {
    let shape = match &piece.shape {
        Shape::Circle(circle) => PlacedShape::Circle {
            center: translation_mm,
            radius: circle.radius_mm(),
        },
        Shape::Polygon(polygon) => {
            let transform = RigidTransform::from_degrees(angle_deg, translation_mm)?;
            let vertices: Vec<Point> = polygon
                .local_vertices()
                .iter()
                .map(|&p| transform.apply(p))
                .collect();
            PlacedShape::Polygon(vertices)
        }
    };
    let bounds = shape.bounds()?;
    Some((shape, bounds))
}

/// Check whether two AABBs overlap when inflated by `gap` (i.e. closer than `gap`).
pub(crate) fn aabbs_conflict(a: Bounds, b: Bounds, gap: f64) -> bool {
    !(a.max[0] + gap <= b.min[0]
        || b.max[0] + gap <= a.min[0]
        || a.max[1] + gap <= b.min[1]
        || b.max[1] + gap <= a.min[1])
}

/// Incremental set-packing loop: packs complete sets one by one until upper bound,
/// deadline, or no more sets fit, publishing each newly completed solution.
pub(crate) fn pack_incremental_sets<F>(
    instance: &Instance,
    deadline: Instant,
    publish: &mut dyn FnMut(&Solution),
    mut pack_next_set: F,
) -> Solution
where
    F: FnMut(Instant) -> Option<PlacedSet>,
{
    let upper = upper_bound_sets(instance);
    let mut solution = Solution::default();
    let mut dirty = false;
    for _ in 0..upper {
        if past_deadline(deadline) {
            break;
        }
        let Some(set) = pack_next_set(deadline) else {
            break;
        };
        solution.sets.push(set);
        dirty = true;
        if (solution.sets.len() == 1 || solution.sets.len() % 4 == 0) && !past_deadline(deadline) {
            publish(&solution);
            dirty = false;
        }
    }
    if dirty && !past_deadline(deadline) {
        publish(&solution);
    }
    solution
}

pub(crate) fn make_placement(piece_id: &str, angle_deg: f64, translation_mm: Point) -> Placement {
    Placement {
        piece_id: piece_id.to_owned(),
        rotation_deg: angle_deg,
        translation_mm,
    }
}

/// Deterministic splitmix64/LCG PRNG for reproducible multi-start orderings.
pub(crate) struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_add(0x9E37_79B9_7F4A_7C15))
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0
    }

    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = (self.next_u64() as usize) % (i + 1);
            slice.swap(i, j);
        }
    }
}
