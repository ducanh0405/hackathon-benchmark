use std::cmp::Ordering;

use robust::{Coord, orient2d};

use crate::model::{Point, Polygon};

#[derive(Debug)]
pub(crate) struct NumericError;

#[derive(Clone, Copy)]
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

/// Ordered least-squares fit constrained to a proper rotation, with maximum point residual.
pub(crate) fn fit_polygon(
    polygon: &Polygon,
    submitted: &[Point],
    epsilon: f64,
) -> Option<Vec<Point>> {
    if submitted.len() != polygon.vertices().len() || !submitted.iter().copied().all(finite_point) {
        return None;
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
        return None;
    }
    let (sin, cos) = cross.atan2(dot).sin_cos();
    let fitted: Vec<_> = source
        .iter()
        .zip(&target)
        .map(|(&p, &q)| {
            let [rx, ry] = rotate(subtract(p, source_mean), sin, cos);
            let point = [rx + target_mean[0], ry + target_mean[1]];
            let [dx, dy] = subtract(point, q);
            let world = [point[0] + target_anchor[0], point[1] + target_anchor[1]];
            (dx.hypot(dy) <= epsilon && finite_point(world)).then_some(world)
        })
        .collect::<Option<_>>()?;
    Some(
        fitted
            .into_iter()
            .take(polygon.local_vertices().len())
            .collect(),
    )
}
