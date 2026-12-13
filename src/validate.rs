use std::error::Error;
use std::fmt;

use serde::Serialize;

use crate::geometry::{Bounds, Separation, TOLERANCE_MM, edges, finite_point, separation};
use crate::model::{Instance, Placement, Point, Polygon, Shape, Solution};

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Location {
    pub set_index: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placement_index: Option<usize>,
}

impl fmt::Display for Location {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "sets[{}]", self.set_index)?;
        if let Some(placement) = self.placement_index {
            write!(formatter, ".placements[{placement}]")?;
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub struct ValidationError {
    pub code: &'static str,
    pub location: Location,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other: Option<Location>,
    pub message: String,
}

impl ValidationError {
    fn at(location: Location, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            location,
            other: None,
            message: message.into(),
        }
    }

    fn with_other(mut self, other: Location) -> Self {
        self.other = Some(other);
        self
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.location)?;
        if let Some(other) = self.other {
            write!(formatter, " and {other}")?;
        }
        write!(formatter, ": {}", self.message)
    }
}

impl Error for ValidationError {}

#[derive(Debug)]
pub struct ValidatedLayout<'a> {
    instance: &'a Instance,
    complete_sets: usize,
    used_length_mm: f64,
}

impl<'a> ValidatedLayout<'a> {
    pub(crate) fn instance(&self) -> &'a Instance {
        self.instance
    }

    pub fn complete_sets(&self) -> usize {
        self.complete_sets
    }

    pub fn used_length_mm(&self) -> f64 {
        self.used_length_mm
    }
}

struct PlacedPolygon {
    location: Location,
    vertices: Vec<Point>,
    bounds: Bounds,
}

pub fn validate<'a>(
    instance: &'a Instance,
    solution: &Solution,
) -> Result<ValidatedLayout<'a>, ValidationError> {
    let mut placed = Vec::new();
    let mut used_length_mm = 0.0_f64;
    for (set_index, set) in solution.sets.iter().enumerate() {
        let mut counts = vec![0; instance.pieces.len()];
        for (placement_index, placement) in set.placements.iter().enumerate() {
            let location = Location {
                set_index,
                placement_index: Some(placement_index),
            };
            let Some(&index) = instance.piece_indices.get(&placement.piece_id) else {
                return Err(ValidationError::at(
                    location,
                    "unknown_piece",
                    format!("unknown piece ID {:?}", placement.piece_id),
                ));
            };
            let piece = &instance.pieces[index];
            if counts[index] == piece.quantity {
                return Err(ValidationError::at(
                    location,
                    "wrong_quantity",
                    format!(
                        "piece {:?} requires exactly {} copies in each set",
                        piece.id, piece.quantity
                    ),
                ));
            }
            counts[index] += 1;

            let Shape::Polygon(polygon) = &piece.shape;
            let vertices = transform(polygon, placement, location)?;
            let bounds = Bounds::of(&vertices);
            if bounds.min[0] < -TOLERANCE_MM
                || bounds.min[1] < -TOLERANCE_MM
                || bounds.max[0] - instance.length_mm > TOLERANCE_MM
                || bounds.max[1] - instance.width_mm > TOLERANCE_MM
            {
                return Err(ValidationError::at(
                    location,
                    "out_of_bounds",
                    format!("piece {:?} extends outside the sheet", piece.id),
                ));
            }

            used_length_mm = used_length_mm.max(bounds.max[0]);
            placed.push(PlacedPolygon {
                location,
                vertices,
                bounds,
            });
        }
        for (piece, actual) in instance.pieces.iter().zip(counts) {
            if actual != piece.quantity {
                let location = Location {
                    set_index,
                    placement_index: None,
                };
                return Err(ValidationError::at(
                    location,
                    "wrong_quantity",
                    format!(
                        "piece {:?} requires {} copies, found {actual}",
                        piece.id, piece.quantity
                    ),
                ));
            }
        }
    }

    for (index, first) in placed.iter().enumerate() {
        for second in &placed[index + 1..] {
            if first.bounds.clears(second.bounds) {
                continue;
            }
            let error = |code, message| {
                ValidationError::at(first.location, code, message).with_other(second.location)
            };
            match separation(&first.vertices, &second.vertices).map_err(|_| {
                error(
                    "invalid_geometry",
                    "pair geometry is outside the supported numeric range",
                )
            })? {
                Separation::Intersects => {
                    return Err(error(
                        "intersection",
                        "pieces overlap, touch or contain one another",
                    ));
                }
                Separation::TooClose => {
                    return Err(error(
                        "insufficient_clearance",
                        "piece clearance is below 1 mm",
                    ));
                }
                Separation::Clear => {}
            }
        }
    }

    Ok(ValidatedLayout {
        instance,
        complete_sets: solution.sets.len(),
        used_length_mm,
    })
}

fn transform(
    polygon: &Polygon,
    placement: &Placement,
    location: Location,
) -> Result<Vec<Point>, ValidationError> {
    if !placement.rotation_deg.is_finite() || !finite_point(placement.translation_mm) {
        return Err(ValidationError::at(
            location,
            "invalid_transform",
            "expected a finite angle and translation",
        ));
    }
    let radians = (placement.rotation_deg % 360.0).to_radians();
    let (sin, cos) = radians.sin_cos();
    let [tx, ty] = placement.translation_mm;
    let vertices: Vec<_> = polygon
        .local_vertices()
        .iter()
        .map(|&[x, y]| [x * cos - y * sin + tx, x * sin + y * cos + ty])
        .collect();
    if !vertices.iter().copied().all(finite_point) || edges(&vertices).any(|(a, b)| a == b) {
        return Err(ValidationError::at(
            location,
            "invalid_transform",
            "positioned polygon is outside the supported numeric range",
        ));
    }
    Ok(vertices)
}
