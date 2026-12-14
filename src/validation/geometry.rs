use std::cmp::Ordering;

use robust::{Coord, orient2d};

use crate::layout::model::{Point, Polygon};

#[derive(Debug)]
pub(crate) struct NumericError;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Bounds {
    pub min: Point,
    pub max: Point,
}

impl Bounds {
    pub fn of(points: &[Point]) -> Self {
        let mut bounds = Self {
            min: points[0],
            max: points[0],
        };
        for &[x, y] in &points[1..] {
            bounds.min = [bounds.min[0].min(x), bounds.min[1].min(y)];
            bounds.max = [bounds.max[0].max(x), bounds.max[1].max(y)];
        }
        bounds
    }

    fn distance(self, other: Self) -> f64 {
        let dx = (self.min[0] - other.max[0])
            .max(other.min[0] - self.max[0])
            .max(0.0);
        let dy = (self.min[1] - other.max[1])
            .max(other.min[1] - self.max[1])
            .max(0.0);
        dx.hypot(dy)
    }

    pub fn clears(self, other: Self, clearance: f64) -> bool {
        let distance = self.distance(other);
        if distance <= clearance {
            return false;
        }
        // Rounded circle bounds can be slightly narrower than their exact extents.
        let scale = self
            .min
            .into_iter()
            .chain(self.max)
            .chain(other.min)
            .chain(other.max)
            .map(f64::abs)
            .fold(0.0, f64::max);
        distance - clearance > 8.0 * f64::EPSILON * scale
    }

    fn contains(self, [x, y]: Point) -> bool {
        (self.min[0]..=self.max[0]).contains(&x) && (self.min[1]..=self.max[1]).contains(&y)
    }
}

pub(crate) fn edges(vertices: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    vertices
        .iter()
        .copied()
        .zip(vertices.iter().copied().cycle().skip(1))
}

pub(crate) fn finite_point([x, y]: Point) -> bool {
    x.is_finite() && y.is_finite()
}

pub(crate) fn subtract([x, y]: Point, [origin_x, origin_y]: Point) -> Point {
    [x - origin_x, y - origin_y]
}

pub(crate) fn signed_area(vertices: &[Point]) -> f64 {
    let mut sum = 0.0;
    let mut correction = 0.0;
    for ([ax, ay], [bx, by]) in edges(vertices) {
        let term = (ax * by - ay * bx) - correction;
        let next = sum + term;
        correction = (next - sum) - term;
        sum = next;
    }
    sum * 0.5
}

pub(crate) fn orientation(a: Point, b: Point, c: Point) -> Result<Ordering, NumericError> {
    let coord = |[x, y]: Point| Coord { x, y };
    let determinant = orient2d(coord(a), coord(b), coord(c));
    if !determinant.is_finite() {
        return Err(NumericError);
    }
    Ok(determinant.partial_cmp(&0.0).expect("finite orientation"))
}

pub(crate) fn segments_intersect(
    a: Point,
    b: Point,
    c: Point,
    d: Point,
) -> Result<bool, NumericError> {
    let ab = Bounds::of(&[a, b]);
    let cd = Bounds::of(&[c, d]);
    if ab.distance(cd) > 0.0 {
        return Ok(false);
    }

    let ac = orientation(a, b, c)?;
    let ad = orientation(a, b, d)?;
    let ca = orientation(c, d, a)?;
    let cb = orientation(c, d, b)?;
    let opposite =
        |first: Ordering, second: Ordering| first != second && !first.is_eq() && !second.is_eq();

    Ok((opposite(ac, ad) && opposite(ca, cb))
        || (ac.is_eq() && ab.contains(c))
        || (ad.is_eq() && ab.contains(d))
        || (ca.is_eq() && cd.contains(a))
        || (cb.is_eq() && cd.contains(b)))
}

pub(crate) fn between(a: Point, b: Point, point: Point) -> bool {
    Bounds::of(&[a, b]).contains(point)
}

fn contains(polygon: &[Point], point: Point) -> Result<bool, NumericError> {
    let mut inside = false;
    for (a, b) in edges(polygon) {
        // Include just one end of each edge so a ray through a vertex counts once.
        let upward = a[1] <= point[1] && point[1] < b[1];
        let downward = b[1] <= point[1] && point[1] < a[1];
        if (upward && orientation(a, b, point)?.is_gt())
            || (downward && orientation(a, b, point)?.is_lt())
        {
            inside = !inside;
        }
    }
    Ok(inside)
}

fn point_segment_distance(point: Point, a: Point, b: Point) -> Result<f64, NumericError> {
    let [dx, dy] = subtract(b, a);
    let [px, py] = subtract(point, a);
    let length = dx.hypot(dy);
    if !length.is_finite() || length == 0.0 {
        return Err(NumericError);
    }
    let ux = dx / length;
    let uy = dy / length;
    let projection = px * ux + py * uy;
    let distance = if projection <= 0.0 {
        px.hypot(py)
    } else if projection >= length {
        let [qx, qy] = subtract(point, b);
        qx.hypot(qy)
    } else {
        (px * uy - py * ux).abs()
    };
    if !distance.is_finite() {
        return Err(NumericError);
    }
    Ok(distance)
}

pub(crate) enum Separation {
    Intersects,
    TooClose,
    Clear,
}

fn polygon_separation(
    first: &[Point],
    second: &[Point],
    clearance: f64,
) -> Result<Separation, NumericError> {
    let mut too_close = false;
    for (a, b) in edges(first) {
        for (c, d) in edges(second) {
            if segments_intersect(a, b, c, d)? {
                return Ok(Separation::Intersects);
            }
            if !too_close && !Bounds::of(&[a, b]).clears(Bounds::of(&[c, d]), clearance) {
                too_close = point_segment_distance(a, c, d)? < clearance
                    || point_segment_distance(b, c, d)? < clearance
                    || point_segment_distance(c, a, b)? < clearance
                    || point_segment_distance(d, a, b)? < clearance;
            }
        }
    }
    if contains(first, second[0])? || contains(second, first[0])? {
        return Ok(Separation::Intersects);
    }
    Ok(if too_close {
        Separation::TooClose
    } else {
        Separation::Clear
    })
}

#[derive(Clone, Debug)]
pub(crate) enum PlacedShape {
    Polygon(Vec<Point>),
    Circle { center: Point, radius: f64 },
}

impl PlacedShape {
    pub fn bounds(&self) -> Option<Bounds> {
        let bounds = match self {
            Self::Polygon(vertices) => Bounds::of(vertices),
            Self::Circle {
                center: [x, y],
                radius,
            } => Bounds {
                min: [x - radius, y - radius],
                max: [x + radius, y + radius],
            },
        };
        (finite_point(bounds.min) && finite_point(bounds.max)).then_some(bounds)
    }

    pub fn separation(&self, other: &Self, clearance: f64) -> Result<Separation, NumericError> {
        match (self, other) {
            (Self::Polygon(a), Self::Polygon(b)) => polygon_separation(a, b, clearance),
            (
                Self::Circle {
                    center: a,
                    radius: ra,
                },
                Self::Circle {
                    center: b,
                    radius: rb,
                },
            ) => {
                let [dx, dy] = subtract(*a, *b);
                classify_distance(dx.hypot(dy), ra + rb, clearance)
            }
            (Self::Polygon(vertices), Self::Circle { center, radius })
            | (Self::Circle { center, radius }, Self::Polygon(vertices)) => {
                if contains(vertices, *center)? {
                    return Ok(Separation::Intersects);
                }
                let mut distance = f64::INFINITY;
                for (a, b) in edges(vertices) {
                    distance = distance.min(point_segment_distance(*center, a, b)?);
                }
                classify_distance(distance, *radius, clearance)
            }
        }
    }

    /// Allocation-free boolean clearance check with edge-box pruning and immediate early exit.
    pub fn clears(
        &self,
        my_bounds: Bounds,
        other: &Self,
        other_bounds: Bounds,
        clearance: f64,
    ) -> bool {
        if my_bounds.clears(other_bounds, clearance) {
            return true;
        }
        match (self, other) {
            (
                Self::Circle {
                    center: a,
                    radius: ra,
                },
                Self::Circle {
                    center: b,
                    radius: rb,
                },
            ) => {
                let [dx, dy] = subtract(*a, *b);
                matches!(
                    classify_distance(dx.hypot(dy), ra + rb, clearance),
                    Ok(Separation::Clear)
                )
            }
            (Self::Polygon(vertices), Self::Circle { center, radius }) => {
                polygon_clears_circle(vertices, my_bounds, *center, *radius, clearance)
            }
            (Self::Circle { center, radius }, Self::Polygon(vertices)) => {
                polygon_clears_circle(vertices, other_bounds, *center, *radius, clearance)
            }
            (Self::Polygon(first), Self::Polygon(second)) => {
                if my_bounds.contains(second[0]) && !matches!(contains(first, second[0]), Ok(false))
                {
                    return false;
                }
                if other_bounds.contains(first[0])
                    && !matches!(contains(second, first[0]), Ok(false))
                {
                    return false;
                }
                for (a, b) in edges(first) {
                    let ab = Bounds::of(&[a, b]);
                    if ab.clears(other_bounds, clearance) {
                        continue;
                    }
                    for (c, d) in edges(second) {
                        let cd = Bounds::of(&[c, d]);
                        if ab.clears(cd, clearance) {
                            continue;
                        }
                        if !matches!(segments_intersect(a, b, c, d), Ok(false)) {
                            return false;
                        }
                        if point_segment_distance(a, c, d).map_or(true, |dist| dist < clearance)
                            || point_segment_distance(b, c, d).map_or(true, |dist| dist < clearance)
                            || point_segment_distance(c, a, b).map_or(true, |dist| dist < clearance)
                            || point_segment_distance(d, a, b).map_or(true, |dist| dist < clearance)
                        {
                            return false;
                        }
                    }
                }
                true
            }
        }
    }
}

fn polygon_clears_circle(
    vertices: &[Point],
    poly_bounds: Bounds,
    center: Point,
    radius: f64,
    clearance: f64,
) -> bool {
    if poly_bounds.contains(center) && !matches!(contains(vertices, center), Ok(false)) {
        return false;
    }
    let limit = radius + clearance;
    let circle_box = Bounds {
        min: [center[0], center[1]],
        max: [center[0], center[1]],
    };
    for (a, b) in edges(vertices) {
        if Bounds::of(&[a, b]).clears(circle_box, limit) {
            continue;
        }
        if point_segment_distance(center, a, b).map_or(true, |dist| dist < limit) {
            return false;
        }
    }
    true
}

fn classify_distance(
    distance: f64,
    contact_limit: f64,
    clearance: f64,
) -> Result<Separation, NumericError> {
    if !distance.is_finite() || !contact_limit.is_finite() {
        return Err(NumericError);
    }
    Ok(if distance <= contact_limit {
        Separation::Intersects
    } else if distance < contact_limit + clearance {
        Separation::TooClose
    } else {
        Separation::Clear
    })
}

#[derive(Clone, Copy)]
pub(crate) struct RigidTransform {
    sin: f64,
    cos: f64,
    translation: Point,
}

impl RigidTransform {
    pub fn from_degrees(angle: f64, translation: Point) -> Option<Self> {
        if !angle.is_finite() || !finite_point(translation) {
            return None;
        }
        let (sin, cos) = (angle % 360.0).to_radians().sin_cos();
        Some(Self {
            sin,
            cos,
            translation,
        })
    }

    pub fn apply(self, point: Point) -> Point {
        let [x, y] = rotate(point, self.sin, self.cos);
        [x + self.translation[0], y + self.translation[1]]
    }
}

fn rotate([x, y]: Point, sin: f64, cos: f64) -> Point {
    [x * cos - y * sin, x * sin + y * cos]
}

fn mean(vertices: &[Point]) -> Point {
    let count = vertices.len() as f64;
    vertices.iter().fold([0.0, 0.0], |[sx, sy], &[x, y]| {
        [sx + x / count, sy + y / count]
    })
}

#[derive(Debug)]
pub(crate) enum FitError {
    VertexCount,
    NonFinite,
    Degenerate,
    Residual(f64),
}

#[derive(Debug)]
pub(crate) struct RigidFit {
    pub vertices: Vec<Point>,
}

/// Fits one SO(2) rotation plus translation to all submitted vertices and checks that the
/// largest per-vertex residual is at most `epsilon`.
pub(crate) fn fit_rigid(
    polygon: &Polygon,
    submitted: &[Point],
    epsilon: f64,
) -> Result<RigidFit, FitError> {
    if submitted.len() != polygon.vertices().len() {
        return Err(FitError::VertexCount);
    }
    if !submitted.iter().copied().all(finite_point) {
        return Err(FitError::NonFinite);
    }
    let source: Vec<_> = polygon
        .vertices()
        .iter()
        .map(|&point| subtract(point, polygon.anchor()))
        .collect();
    let target_anchor = submitted[0];
    let target: Vec<_> = submitted
        .iter()
        .map(|&point| subtract(point, target_anchor))
        .collect();
    let source_mean = mean(&source);
    let target_mean = mean(&target);
    let (dot, cross) = source
        .iter()
        .zip(&target)
        .fold((0.0, 0.0), |(dot, cross), (&p, &q)| {
            let [px, py] = subtract(p, source_mean);
            let [qx, qy] = subtract(q, target_mean);
            (dot + px * qx + py * qy, cross + px * qy - py * qx)
        });
    if !dot.is_finite() || !cross.is_finite() {
        return Err(FitError::NonFinite);
    }
    if dot == 0.0 && cross == 0.0 {
        return Err(FitError::Degenerate);
    }
    let (sin, cos) = cross.atan2(dot).sin_cos();
    let mut max_residual = 0.0_f64;
    let mut vertices = Vec::with_capacity(source.len());
    for (&p, &q) in source.iter().zip(&target) {
        let [rx, ry] = rotate(subtract(p, source_mean), sin, cos);
        let point = [rx + target_mean[0], ry + target_mean[1]];
        let [dx, dy] = subtract(point, q);
        let world = [point[0] + target_anchor[0], point[1] + target_anchor[1]];
        let residual = dx.hypot(dy);
        if !residual.is_finite() || !finite_point(world) {
            return Err(FitError::NonFinite);
        }
        max_residual = max_residual.max(residual);
        vertices.push(world);
    }
    if max_residual > epsilon {
        return Err(FitError::Residual(max_residual));
    }
    Ok(RigidFit { vertices })
}

/// Whether a placed shape's bounds lie within the sheet, allowing `epsilon` of slack.
pub(crate) fn within_sheet(bounds: Bounds, length: f64, width: f64, epsilon: f64) -> bool {
    !(bounds.min[0] < -epsilon
        || bounds.min[1] < -epsilon
        || bounds.max[0] - length > epsilon
        || bounds.max[1] - width > epsilon)
}

/// All index pairs `i < j`: the reference implementation for the grid.
pub(crate) fn all_pairs(count: usize) -> Vec<(usize, usize)> {
    (0..count)
        .flat_map(|i| (i + 1..count).map(move |j| (i, j)))
        .collect()
}

/// Conservative uniform-grid broad phase. Every pair whose boxes are closer than
/// `2 * inflate` is returned, sorted, without duplicates. Extra pairs are allowed;
/// missing pairs are not.
pub(crate) fn candidate_pairs(
    boxes: &[Bounds],
    inflate: f64,
    cell: f64,
    max_cells: usize,
) -> Vec<(usize, usize)> {
    use std::collections::HashMap;

    let scale = boxes
        .iter()
        .flat_map(|b| b.min.into_iter().chain(b.max))
        .map(f64::abs)
        .fold(0.0, f64::max);
    let inflate = inflate + 8.0 * f64::EPSILON * scale;
    let index = |value: f64| (value / cell).floor() as i64;

    let mut ranges = Vec::with_capacity(boxes.len());
    let mut grid = HashMap::<(i64, i64), Vec<usize>>::new();
    let mut oversized = Vec::new();
    for (i, bounds) in boxes.iter().enumerate() {
        let range = (
            index(bounds.min[0] - inflate),
            index(bounds.min[1] - inflate),
            index(bounds.max[0] + inflate),
            index(bounds.max[1] + inflate),
        );
        ranges.push(range);
        let columns = i128::from(range.2) - i128::from(range.0) + 1;
        let rows = i128::from(range.3) - i128::from(range.1) + 1;
        if columns * rows > max_cells as i128 {
            oversized.push(i);
            continue;
        }
        for x in range.0..=range.2 {
            for y in range.1..=range.3 {
                grid.entry((x, y)).or_default().push(i);
            }
        }
    }

    let mut pairs = Vec::new();
    for (&(x, y), members) in &grid {
        for (k, &a) in members.iter().enumerate() {
            for &b in &members[k + 1..] {
                // Emit only from the smallest cell shared by both boxes.
                if (x, y) == (ranges[a].0.max(ranges[b].0), ranges[a].1.max(ranges[b].1)) {
                    pairs.push((a.min(b), a.max(b)));
                }
            }
        }
    }
    for &o in &oversized {
        for j in 0..boxes.len() {
            if j != o && !(oversized.contains(&j) && j < o) {
                pairs.push((o.min(j), o.max(j)));
            }
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    pairs
}
