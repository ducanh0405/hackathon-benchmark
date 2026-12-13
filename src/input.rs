use std::collections::HashMap;
use std::error::Error;
use std::fmt;
use std::fs;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

use serde::de::{DeserializeOwned, MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};

use crate::geometry::{
    area, between, edges, finite_point, orientation, segments_intersect, subtract,
};
use crate::model::{Instance, PieceType, Point, Polygon, Shape, Solution};

#[derive(Debug, Serialize)]
pub struct InputError {
    pub file: PathBuf,
    pub code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub piece_id: Option<String>,
    pub message: String,
}

impl InputError {
    fn new(file: &Path, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            file: file.to_owned(),
            code,
            field: None,
            piece_id: None,
            message: message.into(),
        }
    }

    fn at(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into());
        self
    }

    fn for_piece(mut self, id: &str) -> Self {
        self.piece_id = Some(id.to_owned());
        self
    }
}

impl fmt::Display for InputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.file.display())?;
        if let Some(field) = &self.field {
            write!(formatter, " ({field})")?;
        }
        if let Some(id) = &self.piece_id {
            write!(formatter, " [piece {id:?}]")?;
        }
        write!(formatter, ": {}", self.message)
    }
}

impl Error for InputError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInstance {
    #[serde(rename = "L")]
    length_mm: f64,
    #[serde(rename = "W")]
    width_mm: f64,
    #[serde(deserialize_with = "deserialize_objects")]
    pieces: Vec<RawPiece>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPiece {
    id: String,
    quantity: u32,
    vertices: Vec<Point>,
}

struct JsonObject<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for JsonObject<T> {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
            type Value = JsonObject<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<M: MapAccess<'de>>(self, fields: M) -> Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(fields)).map(JsonObject)
            }
        }

        decoder.deserialize_map(ObjectVisitor(PhantomData))
    }
}

pub(crate) fn deserialize_objects<'de, D, T>(decoder: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Vec::<JsonObject<T>>::deserialize(decoder)
        .map(|objects| objects.into_iter().map(|JsonObject(value)| value).collect())
}

fn read_json(file: &Path) -> Result<String, InputError> {
    fs::read_to_string(file).map_err(|error| InputError::new(file, "read_error", error.to_string()))
}

fn decode<T: DeserializeOwned>(file: &Path, json: &str) -> Result<T, InputError> {
    let mut decoder = serde_json::Deserializer::from_str(json);
    let JsonObject(value) = serde_path_to_error::deserialize(&mut decoder).map_err(|error| {
        let field = error.path().to_string();
        let mut diagnostic = InputError::new(file, "invalid_json", error.inner().to_string());
        if field != "." {
            diagnostic = diagnostic.at(field);
        }
        diagnostic
    })?;
    decoder
        .end()
        .map_err(|error| InputError::new(file, "invalid_json", error.to_string()))?;
    Ok(value)
}

pub fn read_instance(file: &Path) -> Result<Instance, InputError> {
    parse_instance(file, &read_json(file)?)
}

pub fn read_solution(file: &Path) -> Result<Solution, InputError> {
    parse_solution(file, &read_json(file)?)
}

pub fn parse_solution(file: &Path, json: &str) -> Result<Solution, InputError> {
    decode(file, json.strip_prefix('\u{feff}').unwrap_or(json))
}

pub fn parse_instance(file: &Path, json: &str) -> Result<Instance, InputError> {
    let json = json.strip_prefix('\u{feff}').unwrap_or(json);
    let raw: RawInstance = decode(file, json).map_err(|mut error| {
        if let Some(id) = error
            .field
            .as_deref()
            .and_then(|field| piece_id(json, field))
        {
            error = error.for_piece(&id);
        }
        error
    })?;
    for (field, dimension) in [("L", raw.length_mm), ("W", raw.width_mm)] {
        if !dimension.is_finite() || dimension <= 0.0 {
            return Err(InputError::new(
                file,
                "invalid_dimension",
                "expected a positive finite dimension",
            )
            .at(field));
        }
    }
    let sheet_area = raw.length_mm * raw.width_mm;
    if !sheet_area.is_finite() || sheet_area == 0.0 {
        return Err(InputError::new(
            file,
            "invalid_dimension",
            "sheet area is outside the supported numeric range",
        )
        .at("L, W"));
    }
    if raw.pieces.is_empty() {
        return Err(
            InputError::new(file, "empty_recipe", "expected at least one piece type").at("pieces"),
        );
    }

    let mut pieces = Vec::with_capacity(raw.pieces.len());
    let mut piece_indices = HashMap::with_capacity(raw.pieces.len());
    let mut set_area_mm2 = 0.0;
    for (index, piece) in raw.pieces.into_iter().enumerate() {
        let error = |code, field, message| {
            InputError::new(file, code, message)
                .at(format!("pieces[{index}].{field}"))
                .for_piece(&piece.id)
        };
        if piece.id.trim().is_empty() {
            return Err(error("empty_id", "id", "expected a nonempty piece ID"));
        }
        if piece_indices.insert(piece.id.clone(), index).is_some() {
            return Err(error(
                "duplicate_id",
                "id",
                "piece ID already occurs in this recipe",
            ));
        }
        if piece.quantity == 0 {
            return Err(error(
                "invalid_quantity",
                "quantity",
                "expected a positive integer quantity",
            ));
        }

        let (local_vertices, piece_area) = normalize_polygon(&piece.vertices)
            .map_err(|problem| error("invalid_polygon", "vertices", problem))?;
        set_area_mm2 += piece_area * f64::from(piece.quantity);
        if !set_area_mm2.is_finite() {
            return Err(error(
                "non_finite_area",
                "vertices",
                "set area is outside the supported numeric range",
            ));
        }
        pieces.push(PieceType {
            id: piece.id,
            quantity: piece.quantity,
            shape: Shape::Polygon(Polygon {
                vertices: piece.vertices,
                local_vertices,
            }),
        });
    }

    Ok(Instance {
        length_mm: raw.length_mm,
        width_mm: raw.width_mm,
        pieces,
        piece_indices,
        set_area_mm2,
    })
}

fn piece_id(json: &str, field: &str) -> Option<String> {
    let (index, _) = field.strip_prefix("pieces[")?.split_once(']')?;
    let index: usize = index.parse().ok()?;
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    Some(
        value
            .get("pieces")?
            .get(index)?
            .get("id")?
            .as_str()?
            .to_owned(),
    )
}

fn normalize_polygon(vertices: &[Point]) -> Result<(Vec<Point>, f64), &'static str> {
    let vertices = if vertices.len() > 1 && vertices.first() == vertices.last() {
        &vertices[..vertices.len() - 1]
    } else {
        vertices
    };
    if vertices.len() < 3 {
        return Err("expected at least three vertices");
    }
    if !vertices.iter().copied().all(finite_point) {
        return Err("expected finite vertex coordinates");
    }
    if edges(vertices).any(|(a, b)| a == b) {
        return Err("polygon has a zero-length edge");
    }

    let numeric_error = |_| "polygon is outside the supported numeric range";
    let count = vertices.len();
    for (index, &b) in vertices.iter().enumerate() {
        let a = vertices[(index + count - 1) % count];
        let c = vertices[(index + 1) % count];
        if orientation(a, b, c).map_err(numeric_error)?.is_eq() && !between(a, c, b) {
            return Err("adjacent edges overlap by turning back on themselves");
        }
    }
    for (i, (a, b)) in edges(vertices).enumerate() {
        for (j, (c, d)) in edges(vertices).enumerate().skip(i + 2) {
            if i == 0 && j == count - 1 {
                continue;
            }
            if segments_intersect(a, b, c, d).map_err(numeric_error)? {
                return Err("non-adjacent edges intersect or touch");
            }
        }
    }

    let anchor = vertices[0];
    let local: Vec<_> = vertices
        .iter()
        .map(|&point| subtract(point, anchor))
        .collect();
    if !local.iter().copied().all(finite_point) || edges(&local).any(|(a, b)| a == b) {
        return Err("polygon loses coordinate precision at its local origin");
    }
    let piece_area = area(&local);
    if !piece_area.is_finite() || piece_area == 0.0 {
        return Err("expected a positive finite polygon area");
    }
    Ok((local, piece_area))
}
