//! Official flat submission format and strict export gate.

use std::error::Error;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;

use super::rules::Profile;
use crate::layout::input::{InputError, decode, deserialize_objects, present, read_json};
use crate::layout::model::{Instance, Point, Shape, Solution};
use crate::validation::evaluate::{EvaluationError, Metrics, evaluate};
use crate::validation::geometry::{RigidTransform, subtract};
use crate::validation::validate::{ValidationError, inspect_official, validate, validate_official};

#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OfficialSolution {
    #[serde(deserialize_with = "deserialize_objects")]
    pub placements: Vec<OfficialPlacement>,
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OfficialPlacement {
    pub set_id: SetId,
    pub piece_id: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub vertices: Option<Vec<Point>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub center: Option<Point>,
}

/// Preserve the complete JSON integer identifier, including values beyond machine integers.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SetId(Arc<str>);

impl SetId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<usize> for SetId {
    fn from(id: usize) -> Self {
        Self(Arc::from(id.to_string()))
    }
}

impl<'de> Deserialize<'de> for SetId {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(decoder)?;
        let token = raw.get();
        let digits = token.strip_prefix('-').unwrap_or(token);
        if digits.is_empty() || !digits.bytes().all(|digit| digit.is_ascii_digit()) {
            return Err(serde::de::Error::custom("set_id must be a JSON integer"));
        }
        Ok(Self(Arc::from(if digits == "0" { "0" } else { token })))
    }
}

impl Serialize for SetId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        RawValue::from_string(self.as_str().to_owned())
            .map_err(serde::ser::Error::custom)?
            .serialize(serializer)
    }
}

pub fn read_official(file: &Path) -> Result<OfficialSolution, InputError> {
    parse_official(file, &read_json(file)?)
}

pub fn parse_official(file: &Path, json: &str) -> Result<OfficialSolution, InputError> {
    decode(file, json)
}

#[derive(Debug)]
pub enum ExportError {
    Profile,
    Invalid(ValidationError),
    Serialize(serde_json::Error),
    Parse(InputError),
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Profile => f.write_str("official export requires a contest-profile input"),
            Self::Invalid(error) => error.fmt(f),
            Self::Serialize(error) => error.fmt(f),
            Self::Parse(error) => error.fmt(f),
        }
    }
}

impl Error for ExportError {}

/// Marshal a strict-valid internal solution and revalidate the exact bytes to be submitted.
pub fn export_official(instance: &Instance, solution: &Solution) -> Result<String, ExportError> {
    if instance.profile() != Profile::Contest {
        return Err(ExportError::Profile);
    }
    validate(instance, solution).map_err(ExportError::Invalid)?;
    let json = encode_validated(instance, solution).map_err(ExportError::Serialize)?;
    let submitted = parse_official(Path::new("<export>"), &json).map_err(ExportError::Parse)?;
    validate_official(instance, &submitted).map_err(ExportError::Invalid)?;
    Ok(json)
}

#[derive(Debug)]
pub struct RoundtripReport {
    /// The serialized submission that was re-read and re-validated.
    pub json: String,
    pub placements: usize,
    pub metrics: Metrics,
}

#[derive(Debug)]
pub enum RoundtripError {
    Serialize(serde_json::Error),
    Parse(InputError),
    Invalid(ValidationError),
    Evaluation(EvaluationError),
    Mismatch { field: &'static str, detail: String },
}

impl fmt::Display for RoundtripError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Serialize(error) => error.fmt(f),
            Self::Parse(error) => error.fmt(f),
            Self::Invalid(error) => error.fmt(f),
            Self::Evaluation(error) => error.fmt(f),
            Self::Mismatch { field, detail } => {
                write!(f, "round trip changed {field}: {detail}")
            }
        }
    }
}

impl Error for RoundtripError {}

fn same_metrics(left: &Metrics, right: &Metrics) -> bool {
    left.complete_sets == right.complete_sets
        && left.waste_area_mm2.to_bits() == right.waste_area_mm2.to_bits()
        && left.used_length_mm.to_bits() == right.used_length_mm.to_bits()
}

/// Validate `submission`, serialize it, parse the bytes again, require an identical
/// structure and bit-identical numbers, then validate and score the parsed copy.
pub fn verify_official_roundtrip(
    instance: &Instance,
    submission: &OfficialSolution,
) -> Result<RoundtripReport, RoundtripError> {
    let original = inspect_official(instance, submission)
        .result
        .map_err(RoundtripError::Invalid)?;
    let expected = evaluate(&original).map_err(RoundtripError::Evaluation)?;

    let json = serde_json::to_string(submission).map_err(RoundtripError::Serialize)?;
    let parsed = parse_official(Path::new("<roundtrip>"), &json).map_err(RoundtripError::Parse)?;
    if parsed.placements.len() != submission.placements.len() {
        return Err(RoundtripError::Mismatch {
            field: "placements",
            detail: format!(
                "{} became {}",
                submission.placements.len(),
                parsed.placements.len()
            ),
        });
    }
    if let Some(index) = parsed
        .placements
        .iter()
        .zip(&submission.placements)
        .position(|(after, before)| after != before)
    {
        return Err(RoundtripError::Mismatch {
            field: "placement",
            detail: format!("placements[{index}] differs after parsing"),
        });
    }

    let layout = inspect_official(instance, &parsed)
        .result
        .map_err(RoundtripError::Invalid)?;
    let metrics = evaluate(&layout).map_err(RoundtripError::Evaluation)?;
    if !same_metrics(&metrics, &expected) {
        return Err(RoundtripError::Mismatch {
            field: "metrics",
            detail: "parsed copy scores differently".to_owned(),
        });
    }
    Ok(RoundtripReport {
        json,
        placements: parsed.placements.len(),
        metrics,
    })
}

/// Validate an internal solution, convert it to the official format and round-trip it.
pub fn verify_internal_roundtrip(
    instance: &Instance,
    solution: &Solution,
) -> Result<RoundtripReport, RoundtripError> {
    let internal = validate(instance, solution).map_err(RoundtripError::Invalid)?;
    let internal = evaluate(&internal).map_err(RoundtripError::Evaluation)?;
    let json = encode_validated(instance, solution).map_err(RoundtripError::Serialize)?;
    let submission = parse_official(Path::new("<export>"), &json).map_err(RoundtripError::Parse)?;
    let report = verify_official_roundtrip(instance, &submission)?;
    if report.metrics.complete_sets != internal.complete_sets {
        return Err(RoundtripError::Mismatch {
            field: "complete_sets",
            detail: format!(
                "internal {} vs official {}",
                internal.complete_sets, report.metrics.complete_sets
            ),
        });
    }
    Ok(RoundtripReport { json, ..report })
}

/// Caller must first validate the internal solution against this instance.
pub(crate) fn encode_validated(
    instance: &Instance,
    solution: &Solution,
) -> Result<String, serde_json::Error> {
    let mut placements = Vec::new();
    for (index, set) in solution.sets.iter().enumerate() {
        for pose in &set.placements {
            let piece = &instance.pieces[instance.piece_indices[&pose.piece_id]];
            let (vertices, center) = match &piece.shape {
                Shape::Polygon(polygon) => {
                    let transform =
                        RigidTransform::from_degrees(pose.rotation_deg, pose.translation_mm)
                            .expect("validated transform");
                    let points = polygon
                        .vertices()
                        .iter()
                        .map(|&point| transform.apply(subtract(point, polygon.anchor())))
                        .collect();
                    (Some(points), None)
                }
                Shape::Circle(_) => (None, Some(pose.translation_mm)),
            };
            placements.push(OfficialPlacement {
                set_id: SetId::from(index + 1),
                piece_id: pose.piece_id.clone(),
                vertices,
                center,
            });
        }
    }
    serde_json::to_string(&OfficialSolution { placements })
}
