use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use super::input::deserialize_objects;
use crate::contest::rules::Profile;

pub type Point = [f64; 2];

#[derive(Debug, Serialize)]
pub struct Instance {
    #[serde(skip)]
    pub(crate) profile: Profile,
    #[serde(rename = "L")]
    pub(crate) length_mm: f64,
    #[serde(rename = "W")]
    pub(crate) width_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) allowed_angles: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) defects: Option<Vec<DefectRect>>,
    pub(crate) pieces: Vec<PieceType>,
    #[serde(skip)]
    pub(crate) piece_indices: HashMap<String, usize>,
    #[serde(skip)]
    pub(crate) set_area_mm2: f64,
}

impl Instance {
    pub fn profile(&self) -> Profile {
        self.profile
    }

    pub fn length_mm(&self) -> f64 {
        self.length_mm
    }

    pub fn width_mm(&self) -> f64 {
        self.width_mm
    }

    pub fn allowed_angles(&self) -> Option<&[f64]> {
        self.allowed_angles.as_deref()
    }

    pub fn defects(&self) -> Option<&[DefectRect]> {
        self.defects.as_deref()
    }

    pub fn pieces(&self) -> &[PieceType] {
        &self.pieces
    }

    pub fn set_area_mm2(&self) -> f64 {
        self.set_area_mm2
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DefectRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Serialize)]
pub struct PieceType {
    pub id: String,
    pub quantity: u32,
    #[serde(flatten)]
    pub shape: Shape,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Shape {
    Polygon(Polygon),
    Circle(Circle),
}

#[derive(Debug, Serialize)]
pub struct Circle {
    pub(crate) radius: Box<RawValue>,
    #[serde(skip)]
    pub(crate) radius_mm: f64,
}

impl Circle {
    pub fn radius_mm(&self) -> f64 {
        self.radius_mm
    }
}

#[derive(Debug, Serialize)]
pub struct Polygon {
    pub(crate) vertices: Vec<Point>,
    #[serde(skip)]
    pub(crate) local_vertices: Vec<Point>,
}

impl Polygon {
    pub fn vertices(&self) -> &[Point] {
        &self.vertices
    }

    pub fn anchor(&self) -> Point {
        self.vertices[0]
    }

    pub fn local_vertices(&self) -> &[Point] {
        &self.local_vertices
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Solution {
    #[serde(deserialize_with = "deserialize_objects")]
    pub sets: Vec<PlacedSet>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlacedSet {
    #[serde(deserialize_with = "deserialize_objects")]
    pub placements: Vec<Placement>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub piece_id: String,
    pub rotation_deg: f64,
    pub translation_mm: Point,
}
