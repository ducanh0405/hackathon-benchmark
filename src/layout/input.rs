use std::collections::HashMap;
use std::error::Error;
use std::fmt;
use std::fs;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

use serde::de::{DeserializeOwned, MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;

use super::model::{Circle, DefectRect, Instance, PieceType, Point, Polygon, Shape, Solution};
use crate::contest::rules::{self as contest_rules, Profile};
use crate::validation::geometry::{
    between, edges, finite_point, orientation, segments_intersect, signed_area, subtract,
};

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
    length_mm: InputNumber,
    #[serde(rename = "W")]
    width_mm: InputNumber,
    #[serde(default)]
    allowed_angles: Option<Vec<f64>>,
    #[serde(default)]
    defects: Option<Vec<DefectRect>>,
    #[serde(deserialize_with = "deserialize_objects")]
    pieces: Vec<RawPiece>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPiece {
    id: String,
    quantity: u32,
    #[serde(default, deserialize_with = "present")]
    vertices: Option<Vec<[InputNumber; 2]>>,
    #[serde(default, deserialize_with = "present")]
    radius: Option<InputNumber>,
}

struct InputNumber {
    value: f64,
    raw: Box<RawValue>,
}

impl<'de> Deserialize<'de> for InputNumber {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(decoder)?;
        let value = serde_json::from_str(raw.get()).map_err(serde::de::Error::custom)?;
        Ok(Self { value, raw })
    }
}

impl InputNumber {
    fn decimals(&self) -> i64 {
        let token = self.raw.get().trim_start_matches('-');
        let (mantissa, exponent) = token.split_once(['e', 'E']).unwrap_or((token, "0"));
        let exponent: i64 = exponent.parse().unwrap_or_else(|_| {
            if exponent.starts_with('-') {
                i64::MIN
            } else {
                i64::MAX
            }
        });
        if mantissa.bytes().all(|byte| byte == b'0' || byte == b'.') {
            return 0;
        }
        let fraction = mantissa
            .split_once('.')
            .map_or(0, |(_, fraction)| fraction.len());
        let trailing_zeros = mantissa
            .bytes()
            .rev()
            .filter(|&byte| byte != b'.')
            .take_while(|&byte| byte == b'0')
            .count();
        (fraction as i64 - trailing_zeros as i64)
            .saturating_sub(exponent)
            .max(0)
    }
}

pub(crate) fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    decoder: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(decoder).map(Some)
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

pub(crate) fn read_json(file: &Path) -> Result<String, InputError> {
    fs::read_to_string(file).map_err(|error| InputError::new(file, "read_error", error.to_string()))
}

pub(crate) fn decode<T: DeserializeOwned>(file: &Path, json: &str) -> Result<T, InputError> {
    let json = json.strip_prefix('\u{feff}').unwrap_or(json);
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
    read_instance_with_profile(file, Profile::Generic)
}

pub fn read_instance_with_profile(file: &Path, profile: Profile) -> Result<Instance, InputError> {
    parse_instance_with_profile(file, &read_json(file)?, profile)
}

pub fn read_solution(file: &Path) -> Result<Solution, InputError> {
    parse_solution(file, &read_json(file)?)
}

pub fn parse_solution(file: &Path, json: &str) -> Result<Solution, InputError> {
    decode(file, json)
}

pub fn parse_instance(file: &Path, json: &str) -> Result<Instance, InputError> {
    parse_instance_with_profile(file, json, Profile::Generic)
}

pub fn parse_instance_with_profile(
    file: &Path,
    json: &str,
    profile: Profile,
) -> Result<Instance, InputError> {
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
    let contest = profile == Profile::Contest;
    if contest && (raw.allowed_angles.is_some() || raw.defects.is_some()) {
        return Err(InputError::new(
            file,
            "generic_only_constraint",
            "allowed_angles and defects are only supported by the generic profile",
        ));
    }
    for (field, dimension, expected) in [
        ("L", &raw.length_mm, contest_rules::LENGTH_MM),
        ("W", &raw.width_mm, contest_rules::WIDTH_MM),
    ] {
        if !dimension.value.is_finite() || dimension.value <= 0.0 {
            return Err(InputError::new(
                file,
                "invalid_dimension",
                "expected a positive finite dimension",
            )
            .at(field));
        }
        if contest && (dimension.value != expected || dimension.decimals() != 0) {
            return Err(InputError::new(
                file,
                "contest_dimension",
                format!("expected exactly {expected} mm"),
            )
            .at(field));
        }
    }
    let sheet_area = raw.length_mm.value * raw.width_mm.value;
    if !sheet_area.is_finite() || sheet_area == 0.0 {
        return Err(InputError::new(
            file,
            "invalid_dimension",
            "sheet area is outside the supported numeric range",
        )
        .at("L, W"));
    }
    if raw
        .allowed_angles
        .as_ref()
        .is_some_and(|angles| angles.iter().any(|angle| !angle.is_finite()))
    {
        return Err(InputError::new(
            file,
            "invalid_allowed_angles",
            "rotation angles must be finite numbers",
        )
        .at("allowed_angles"));
    }
    if let Some(defects) = &raw.defects {
        for (index, defect) in defects.iter().enumerate() {
            let inside_sheet = defect.x >= 0.0
                && defect.y >= 0.0
                && defect.w > 0.0
                && defect.h > 0.0
                && (defect.x + defect.w).is_finite()
                && (defect.y + defect.h).is_finite()
                && defect.x + defect.w <= raw.length_mm.value
                && defect.y + defect.h <= raw.width_mm.value;
            if !defect.x.is_finite()
                || !defect.y.is_finite()
                || !defect.w.is_finite()
                || !defect.h.is_finite()
                || !inside_sheet
            {
                return Err(InputError::new(
                    file,
                    "invalid_defect",
                    "defect rectangles must have finite positive dimensions within the sheet",
                )
                .at(format!("defects[{index}]")));
            }
        }
    }
    if raw.pieces.is_empty() {
        return Err(
            InputError::new(file, "empty_recipe", "expected at least one piece type").at("pieces"),
        );
    }
    if contest && raw.pieces.len() > contest_rules::MAX_TYPES {
        return Err(InputError::new(
            file,
            "too_many_types",
            format!("maximum {} types", contest_rules::MAX_TYPES),
        )
        .at("pieces"));
    }

    let mut pieces = Vec::with_capacity(raw.pieces.len());
    let mut piece_indices = HashMap::with_capacity(raw.pieces.len());
    let mut set_area_mm2 = 0.0;
    let mut total_quantity = 0_u64;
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
        total_quantity += u64::from(piece.quantity);
        if contest && total_quantity > contest_rules::MAX_PIECES_PER_SET {
            return Err(error(
                "too_many_pieces",
                "quantity",
                "total quantity exceeds the contest maximum",
            ));
        }
        let (shape, piece_area) = match (piece.vertices, piece.radius) {
            (Some(vertices), None) => {
                if contest
                    && !(contest_rules::MIN_POLYGON_VERTICES..=contest_rules::MAX_POLYGON_VERTICES)
                        .contains(&vertices.len())
                {
                    return Err(error(
                        "vertex_count",
                        "vertices",
                        "number of listed vertices is outside contest limits",
                    ));
                }
                if contest
                    && vertices
                        .iter()
                        .flatten()
                        .any(|number| number.decimals() > contest_rules::MAX_COORDINATE_DECIMALS)
                {
                    return Err(error(
                        "vertex_precision",
                        "vertices",
                        "coordinates require more than six fractional decimal places",
                    ));
                }
                let vertices: Vec<_> = vertices
                    .into_iter()
                    .map(|point| point.map(|number| number.value))
                    .collect();
                let (local_vertices, piece_area) = normalize_polygon(&vertices, contest)
                    .map_err(|problem| error("invalid_polygon", "vertices", problem))?;
                (
                    Shape::Polygon(Polygon {
                        vertices,
                        local_vertices,
                    }),
                    piece_area,
                )
            }
            (None, Some(radius)) => {
                let value = radius.value;
                if !value.is_finite()
                    || value <= 0.0
                    || (contest
                        && (value < contest_rules::MIN_CIRCLE_RADIUS_MM || radius.decimals() != 0))
                {
                    return Err(error(
                        "invalid_radius",
                        "radius",
                        "expected a positive finite radius and an integer radius in contest mode",
                    ));
                }
                let area = std::f64::consts::PI * value * value;
                if !area.is_finite() || area == 0.0 {
                    return Err(error(
                        "non_finite_area",
                        "radius",
                        "circle area is outside the supported numeric range",
                    ));
                }
                (
                    Shape::Circle(Circle {
                        radius: radius.raw,
                        radius_mm: value,
                    }),
                    area,
                )
            }
            _ => {
                return Err(error(
                    "invalid_shape",
                    "vertices/radius",
                    "expected exactly one of vertices or radius",
                ));
            }
        };
        set_area_mm2 += piece_area * f64::from(piece.quantity);
        if !set_area_mm2.is_finite() {
            return Err(error(
                "non_finite_area",
                "vertices/radius",
                "set area is outside the supported numeric range",
            ));
        }
        pieces.push(PieceType {
            id: piece.id,
            quantity: piece.quantity,
            shape,
        });
    }

    Ok(Instance {
        profile,
        length_mm: raw.length_mm.value,
        width_mm: raw.width_mm.value,
        allowed_angles: raw.allowed_angles,
        defects: raw.defects,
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

fn normalize_polygon(vertices: &[Point], contest: bool) -> Result<(Vec<Point>, f64), &'static str> {
    let vertices = if vertices.len() > 1 && vertices.first() == vertices.last() {
        if contest {
            return Err("contest polygon repeats its first vertex at the end");
        }
        &vertices[..vertices.len() - 1]
    } else {
        vertices
    };
    if vertices.len() < contest_rules::MIN_POLYGON_VERTICES {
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
    let piece_area = signed_area(&local);
    if !piece_area.is_finite() || piece_area == 0.0 {
        return Err("expected a positive finite polygon area");
    }
    if contest && piece_area < 0.0 {
        return Err("contest polygon vertices must be counterclockwise");
    }
    Ok((local, piece_area.abs()))
}
