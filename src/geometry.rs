use std::cmp::Ordering;

use robust::{Coord, orient2d};

use crate::model::Point;

pub(crate) const TOLERANCE_MM: f64 = 1e-9;
const MIN_CLEARANCE_MM: f64 = 1.0 - TOLERANCE_MM;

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

    pub fn clears(self, other: Self) -> bool {
        self.distance(other) >= MIN_CLEARANCE_MM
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

pub(crate) fn area(vertices: &[Point]) -> f64 {
    let mut sum = 0.0;
    let mut correction = 0.0;
    for ([ax, ay], [bx, by]) in edges(vertices) {
        let term = (ax * by - ay * bx) - correction;
        let next = sum + term;
        correction = (next - sum) - term;
        sum = next;
    }
    (sum * 0.5_f64).abs()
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

pub(crate) fn separation(first: &[Point], second: &[Point]) -> Result<Separation, NumericError> {
    let mut too_close = false;
    for (a, b) in edges(first) {
        for (c, d) in edges(second) {
            if segments_intersect(a, b, c, d)? {
                return Ok(Separation::Intersects);
            }
            if !too_close && !Bounds::of(&[a, b]).clears(Bounds::of(&[c, d])) {
                too_close = point_segment_distance(a, c, d)? < MIN_CLEARANCE_MM
                    || point_segment_distance(b, c, d)? < MIN_CLEARANCE_MM
                    || point_segment_distance(c, a, b)? < MIN_CLEARANCE_MM
                    || point_segment_distance(d, a, b)? < MIN_CLEARANCE_MM;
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
