//! Official flat submission format and strict export gate.

use std::error::Error;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;

use crate::contest_rules::Profile;
use crate::geometry::{RigidTransform, subtract};
use crate::input::{InputError, decode, deserialize_objects, present, read_json};
use crate::model::{Instance, Point, Shape, Solution};
use crate::validate::{ValidationError, validate, validate_official};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OfficialSolution {
    #[serde(deserialize_with = "deserialize_objects")]
    pub placements: Vec<OfficialPlacement>,
}

#[derive(Debug, Deserialize, Serialize)]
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
