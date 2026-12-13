use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use serde::Serialize;

use crate::contest_io::{OfficialPlacement, OfficialSolution, SetId};
use crate::contest_rules::GAP_MM;
use crate::geometry::{
    Bounds, PlacedShape, RigidTransform, Separation, edges, finite_point, fit_polygon,
};
use crate::model::{Instance, Placement, Shape, Solution};

#[derive(Clone, Debug, Serialize)]
pub struct Location {
    pub set_index: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub set_id: Option<SetId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placement_index: Option<usize>,
}

impl fmt::Display for Location {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(id) = &self.set_id {
            write!(formatter, "set_id {}", id.as_str())?;
        } else {
            write!(formatter, "sets[{}]", self.set_index)?;
        }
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
    pub other: Option<Box<Location>>,
    pub message: String,
}

impl ValidationError {
    fn at(location: &Location, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            location: location.clone(),
            other: None,
            message: message.into(),
        }
    }

    fn with_other(mut self, other: &Location) -> Self {
        self.other = Some(Box::new(other.clone()));
        self
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.location)?;
        if let Some(other) = &self.other {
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

#[derive(Debug, Serialize)]
pub struct SetDiagnostics {
    pub submitted_sets: usize,
    pub sets_without_detected_violations: usize,
    pub implicated_sets: Vec<Location>,
}

pub struct ValidationReport<'a> {
    pub result: Result<ValidatedLayout<'a>, ValidationError>,
    pub diagnostics: SetDiagnostics,
}

#[derive(Clone, Copy)]
enum Pose<'a> {
    Internal(&'a Placement),
    Official(&'a OfficialPlacement),
}

impl<'a> Pose<'a> {
    fn piece_id(self) -> &'a str {
        match self {
            Self::Internal(placement) => &placement.piece_id,
            Self::Official(placement) => &placement.piece_id,
        }
    }
}

struct CandidateSet<'a> {
    id: Option<SetId>,
    placements: Vec<(usize, Pose<'a>)>,
}

struct PlacedPiece {
    location: Location,
    shape: PlacedShape,
    bounds: Bounds,
}

pub fn validate<'a>(
    instance: &'a Instance,
    solution: &Solution,
) -> Result<ValidatedLayout<'a>, ValidationError> {
    inspect_internal(instance, solution).result
}

pub fn validate_official<'a>(
    instance: &'a Instance,
    solution: &OfficialSolution,
) -> Result<ValidatedLayout<'a>, ValidationError> {
    inspect_official(instance, solution).result
}

pub fn inspect_internal<'a>(instance: &'a Instance, solution: &Solution) -> ValidationReport<'a> {
    let sets = solution
        .sets
        .iter()
        .map(|set| CandidateSet {
            id: None,
            placements: set
                .placements
                .iter()
                .map(Pose::Internal)
                .enumerate()
                .collect(),
        })
        .collect();
    inspect(instance, sets)
}

pub fn inspect_official<'a>(
    instance: &'a Instance,
    solution: &OfficialSolution,
) -> ValidationReport<'a> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (index, placement) in solution.placements.iter().enumerate() {
        groups
            .entry(placement.set_id.clone())
            .or_default()
            .push((index, Pose::Official(placement)));
    }
    let sets = groups
        .into_iter()
        .map(|(id, placements)| CandidateSet {
            id: Some(id),
            placements,
        })
        .collect();
    inspect(instance, sets)
}

fn inspect<'a>(instance: &'a Instance, sets: Vec<CandidateSet<'_>>) -> ValidationReport<'a> {
    let epsilon = instance.profile().epsilon_mm();
    let clearance = GAP_MM - epsilon;
    let mut placed = Vec::new();
    let mut used_length_mm = 0.0_f64;
    let mut implicated = vec![false; sets.len()];
    let mut first_error = None;
    let mut record = |error: ValidationError| {
        implicated[error.location.set_index] = true;
        if let Some(other) = &error.other {
            implicated[other.set_index] = true;
        }
        if first_error.is_none() {
            first_error = Some(error);
        }
    };

    for (set_index, set) in sets.iter().enumerate() {
        let location = Location {
            set_index,
            set_id: set.id.clone(),
            placement_index: None,
        };
        let mut counts = vec![0_usize; instance.pieces.len()];
        for &(index, pose) in &set.placements {
            let location = Location {
                placement_index: Some(index),
                ..location.clone()
            };
            let id = pose.piece_id();
            let Some(&index) = instance.piece_indices.get(id) else {
                record(ValidationError::at(
                    &location,
                    "unknown_piece",
                    format!("unknown piece ID {id:?}"),
                ));
                continue;
            };
            let piece = &instance.pieces[index];
            counts[index] += 1;
            if counts[index] > piece.quantity as usize {
                record(ValidationError::at(
                    &location,
                    "wrong_quantity",
                    format!(
                        "piece {id:?} requires exactly {} copies in each set",
                        piece.quantity
                    ),
                ));
            }

            let shape = match position(&piece.shape, pose, epsilon, &location) {
                Ok(shape) => shape,
                Err(error) => {
                    record(error);
                    continue;
                }
            };
            let Some(bounds) = shape.bounds() else {
                record(ValidationError::at(
                    &location,
                    "invalid_geometry",
                    "positioned geometry is outside the supported numeric range",
                ));
                continue;
            };
            if bounds.min[0] < -epsilon
                || bounds.min[1] < -epsilon
                || bounds.max[0] - instance.length_mm > epsilon
                || bounds.max[1] - instance.width_mm > epsilon
            {
                record(ValidationError::at(
                    &location,
                    "out_of_bounds",
                    format!("piece {id:?} extends outside the sheet"),
                ));
            }
            used_length_mm = used_length_mm.max(bounds.max[0]);
            placed.push(PlacedPiece {
                location,
                shape,
                bounds,
            });
        }
        for (piece, actual) in instance.pieces.iter().zip(counts) {
            if actual < piece.quantity as usize {
                record(ValidationError::at(
                    &location,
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
            if first.bounds.clears(second.bounds, clearance) {
                continue;
            }
            let (code, message) = match first.shape.separation(&second.shape, clearance) {
                Ok(Separation::Clear) => continue,
                Ok(Separation::Intersects) => (
                    "intersection",
                    "pieces overlap, touch or contain one another",
                ),
                Ok(Separation::TooClose) => (
                    "insufficient_clearance",
                    "piece clearance is below the acceptance threshold",
                ),
                Err(_) => (
                    "invalid_geometry",
                    "pair geometry is outside the supported numeric range",
                ),
            };
            record(
                ValidationError::at(&first.location, code, message).with_other(&second.location),
            );
        }
    }

    let implicated_sets: Vec<_> = implicated
        .into_iter()
        .enumerate()
        .filter(|(_, invalid)| *invalid)
        .map(|(set_index, _)| Location {
            set_index,
            set_id: sets[set_index].id.clone(),
            placement_index: None,
        })
        .collect();
    let diagnostics = SetDiagnostics {
        submitted_sets: sets.len(),
        sets_without_detected_violations: sets.len() - implicated_sets.len(),
        implicated_sets,
    };
    let result = match first_error {
        Some(error) => Err(error),
        None => Ok(ValidatedLayout {
            instance,
            complete_sets: sets.len(),
            used_length_mm: used_length_mm.min(instance.length_mm),
        }),
    };
    ValidationReport {
        result,
        diagnostics,
    }
}

fn position(
    shape: &Shape,
    pose: Pose<'_>,
    epsilon: f64,
    location: &Location,
) -> Result<PlacedShape, ValidationError> {
    let error = |code, message| ValidationError::at(location, code, message);
    match (shape, pose) {
        (Shape::Polygon(polygon), Pose::Internal(pose)) => {
            let transform = RigidTransform::from_degrees(pose.rotation_deg, pose.translation_mm)
                .ok_or_else(|| {
                    error(
                        "invalid_transform",
                        "expected a finite angle and translation",
                    )
                })?;
            checked_polygon(
                polygon
                    .local_vertices()
                    .iter()
                    .map(|&point| transform.apply(point))
                    .collect(),
                location,
            )
        }
        (Shape::Polygon(polygon), Pose::Official(pose)) => {
            let (Some(vertices), None) = (&pose.vertices, &pose.center) else {
                return Err(error(
                    "shape_mismatch",
                    "polygon placement requires vertices only",
                ));
            };
            if vertices.len() != polygon.vertices().len() {
                return Err(error(
                    "vertex_count",
                    "submitted and original vertex counts differ",
                ));
            }
            let fitted = fit_polygon(polygon, vertices, epsilon).ok_or_else(|| {
                error(
                    "rigid_fit",
                    "ordered vertices exceed the proper rigid-fit tolerance",
                )
            })?;
            checked_polygon(fitted, location)
        }
        (Shape::Circle(circle), Pose::Internal(pose)) => {
            if !pose.rotation_deg.is_finite() || !finite_point(pose.translation_mm) {
                return Err(error(
                    "invalid_transform",
                    "expected a finite angle and center",
                ));
            }
            Ok(PlacedShape::Circle {
                center: pose.translation_mm,
                radius: circle.radius_mm(),
            })
        }
        (Shape::Circle(circle), Pose::Official(pose)) => {
            let (Some(center), None) = (pose.center, &pose.vertices) else {
                return Err(error(
                    "shape_mismatch",
                    "circle placement requires center only",
                ));
            };
            if !finite_point(center) {
                return Err(error("invalid_transform", "expected a finite center"));
            }
            Ok(PlacedShape::Circle {
                center,
                radius: circle.radius_mm(),
            })
        }
    }
}

fn checked_polygon(
    vertices: Vec<crate::model::Point>,
    location: &Location,
) -> Result<PlacedShape, ValidationError> {
    if !vertices.iter().copied().all(finite_point) || edges(&vertices).any(|(a, b)| a == b) {
        return Err(ValidationError::at(
            location,
            "invalid_transform",
            "positioned polygon is outside the supported numeric range",
        ));
    }
    Ok(PlacedShape::Polygon(vertices))
}
