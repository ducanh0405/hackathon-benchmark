use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use serde::Serialize;

use super::geometry::{
    Bounds, FitError, PlacedShape, RigidTransform, Separation, all_pairs, candidate_pairs, edges,
    finite_point, fit_rigid, within_sheet,
};
use crate::contest::io::{OfficialPlacement, OfficialSolution, SetId};
use crate::contest::rules::{GRID_CELL_MM, MAX_CELLS_PER_PIECE, Profile};
use crate::layout::model::{Instance, Placement, Point, Shape, Solution};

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

/// Stable machine-readable violation codes.
pub mod codes {
    pub const UNKNOWN_PIECE: &str = "unknown_piece";
    pub const WRONG_QUANTITY: &str = "wrong_quantity";
    pub const SHAPE_MISMATCH: &str = "shape_mismatch";
    pub const VERTEX_COUNT: &str = "vertex_count";
    pub const RIGID_FIT: &str = "rigid_fit";
    pub const INVALID_TRANSFORM: &str = "invalid_transform";
    pub const INVALID_GEOMETRY: &str = "invalid_geometry";
    pub const OUT_OF_BOUNDS: &str = "out_of_bounds";
    pub const INTERSECTION: &str = "intersection";
    pub const INSUFFICIENT_CLEARANCE: &str = "insufficient_clearance";
    pub const DEFECT_CONFLICT: &str = "defect_conflict";
    pub const DISALLOWED_ANGLE: &str = "disallowed_angle";
}

#[derive(Debug, Serialize)]
pub struct ValidationViolation {
    pub code: &'static str,
    pub location: Location,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other: Option<Box<Location>>,
    pub message: String,
    /// Measured quantity (rigid-fit residual in mm), when the check has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured: Option<f64>,
    /// Threshold the measurement was compared with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threshold: Option<f64>,
}

pub type ValidationError = ValidationViolation;

impl ValidationViolation {
    fn at(location: &Location, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            location: location.clone(),
            other: None,
            message: message.into(),
            measured: None,
            threshold: None,
        }
    }

    fn measuring(mut self, measured: f64, threshold: f64) -> Self {
        self.measured = Some(measured);
        self.threshold = Some(threshold);
        self
    }

    fn with_other(mut self, other: &Location) -> Self {
        self.other = Some(Box::new(other.clone()));
        self
    }
}

impl fmt::Display for ValidationViolation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.location)?;
        if let Some(other) = &self.other {
            write!(formatter, " and {other}")?;
        }
        write!(formatter, ": {}", self.message)
    }
}

impl Error for ValidationViolation {}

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
    /// Sets with no detected violation (for the diagnostic `DropInvalidSets` mode).
    pub valid_sets: Vec<Location>,
}

/// Pair-selection strategy. `Grid` is the default; `BruteForce` is the O(N^2) oracle.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BroadPhase {
    #[default]
    Grid,
    BruteForce,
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
    inspect_internal_with(instance, solution, BroadPhase::Grid)
}

pub fn inspect_internal_with<'a>(
    instance: &'a Instance,
    solution: &Solution,
    broad_phase: BroadPhase,
) -> ValidationReport<'a> {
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
    inspect(instance, sets, broad_phase)
}

pub fn inspect_official<'a>(
    instance: &'a Instance,
    solution: &OfficialSolution,
) -> ValidationReport<'a> {
    inspect_official_with(instance, solution, BroadPhase::Grid)
}

pub fn inspect_official_with<'a>(
    instance: &'a Instance,
    solution: &OfficialSolution,
    broad_phase: BroadPhase,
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
    inspect(instance, sets, broad_phase)
}

fn inspect<'a>(
    instance: &'a Instance,
    sets: Vec<CandidateSet<'_>>,
    broad_phase: BroadPhase,
) -> ValidationReport<'a> {
    let epsilon = instance.profile().epsilon_mm();
    let clearance = instance.profile().clearance_mm();
    let generic_constraints = instance.profile() == Profile::Generic;
    let defect_shapes: Vec<_> = if generic_constraints {
        instance
            .defects()
            .unwrap_or_default()
            .iter()
            .map(|defect| {
                let x2 = defect.x + defect.w;
                let y2 = defect.y + defect.h;
                let bounds = Bounds {
                    min: [defect.x, defect.y],
                    max: [x2, y2],
                };
                let shape = PlacedShape::Polygon(vec![
                    [defect.x, defect.y],
                    [x2, defect.y],
                    [x2, y2],
                    [defect.x, y2],
                ]);
                (shape, bounds)
            })
            .collect()
    } else {
        Vec::new()
    };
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
            if !within_sheet(bounds, instance.length_mm, instance.width_mm, epsilon) {
                record(ValidationError::at(
                    &location,
                    "out_of_bounds",
                    format!("piece {id:?} extends outside the sheet"),
                ));
            }
            if generic_constraints
                && let (Some(allowed), Pose::Internal(placement)) =
                    (instance.allowed_angles(), pose)
                && !angle_is_allowed(placement.rotation_deg, allowed)
            {
                record(ValidationError::at(
                    &location,
                    codes::DISALLOWED_ANGLE,
                    "piece rotation is not included in allowed_angles",
                ));
            }
            if generic_constraints {
                for (defect_shape, defect_bounds) in &defect_shapes {
                    if bounds.clears(*defect_bounds, clearance) {
                        continue;
                    }
                    if !matches!(
                        shape.separation(defect_shape, clearance),
                        Ok(Separation::Clear)
                    ) {
                        record(ValidationError::at(
                            &location,
                            codes::DEFECT_CONFLICT,
                            "piece overlaps, touches, or is too close to a defect rectangle",
                        ));
                        break;
                    }
                }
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

    let pairs = match broad_phase {
        BroadPhase::Grid => {
            let boxes: Vec<_> = placed.iter().map(|piece| piece.bounds).collect();
            candidate_pairs(
                &boxes,
                instance.profile().broad_phase_inflate_mm(),
                GRID_CELL_MM,
                MAX_CELLS_PER_PIECE,
            )
        }
        BroadPhase::BruteForce => all_pairs(placed.len()),
    };
    for (a, b) in pairs {
        let (first, second) = (&placed[a], &placed[b]);
        if first.bounds.clears(second.bounds, clearance) {
            continue;
        }
        let (code, message) = match first.shape.separation(&second.shape, clearance) {
            Ok(Separation::Clear) => continue,
            Ok(Separation::Intersects) => (
                codes::INTERSECTION,
                "pieces overlap, touch or contain one another",
            ),
            Ok(Separation::TooClose) => (
                codes::INSUFFICIENT_CLEARANCE,
                "piece clearance is below the acceptance threshold",
            ),
            Err(_) => (
                codes::INVALID_GEOMETRY,
                "pair geometry is outside the supported numeric range",
            ),
        };
        record(
            ValidationViolation::at(&first.location, code, message).with_other(&second.location),
        );
    }

    let location_of = |set_index: usize| Location {
        set_index,
        set_id: sets[set_index].id.clone(),
        placement_index: None,
    };
    let implicated_sets: Vec<_> = (0..sets.len())
        .filter(|&index| implicated[index])
        .map(location_of)
        .collect();
    let valid_sets: Vec<_> = (0..sets.len())
        .filter(|&index| !implicated[index])
        .map(location_of)
        .collect();
    let diagnostics = SetDiagnostics {
        submitted_sets: sets.len(),
        sets_without_detected_violations: valid_sets.len(),
        implicated_sets,
        valid_sets,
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

fn angle_is_allowed(angle: f64, allowed_angles: &[f64]) -> bool {
    if !angle.is_finite() {
        return false;
    }
    let angle = angle.rem_euclid(360.0);
    allowed_angles.iter().any(|allowed| {
        let difference = (angle - allowed.rem_euclid(360.0)).abs();
        difference.min(360.0 - difference) <= 1e-8
    })
}

fn position(
    shape: &Shape,
    pose: Pose<'_>,
    epsilon: f64,
    location: &Location,
) -> Result<PlacedShape, ValidationError> {
    let error = |code, message| ValidationViolation::at(location, code, message);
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
            let fit = fit_rigid(polygon, vertices, epsilon).map_err(|failure| match failure {
                FitError::Residual(residual) => error(
                    codes::RIGID_FIT,
                    "ordered vertices exceed the proper rigid-fit tolerance",
                )
                .measuring(residual, epsilon),
                FitError::VertexCount => error(
                    codes::VERTEX_COUNT,
                    "submitted and original vertex counts differ",
                ),
                FitError::NonFinite | FitError::Degenerate => error(
                    codes::RIGID_FIT,
                    "vertices cannot be fitted by a finite proper rigid motion",
                ),
            })?;
            checked_polygon(fit.vertices, location)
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
    vertices: Vec<Point>,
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
