//! Constants transcribed from the contest statement in the compliance review.

pub const LENGTH_MM: f64 = 6_000.0;
pub const WIDTH_MM: f64 = 1_500.0;
pub const SHEET_AREA_MM2: f64 = LENGTH_MM * WIDTH_MM;
pub const GAP_MM: f64 = 1.0;
pub const EPSILON_MM: f64 = 1e-6;
pub const MAX_TYPES: usize = 30;
pub const MAX_PIECES_PER_SET: u64 = 40;
pub const MIN_POLYGON_VERTICES: usize = 3;
pub const MAX_POLYGON_VERTICES: usize = 256;
pub const MAX_COORDINATE_DECIMALS: i64 = 6;
pub const MIN_CIRCLE_RADIUS_MM: f64 = 1.0;
pub const MAX_WALL_TIME_MS: u64 = 120_000;
pub const WA_TIE_MM2: f64 = 0.01;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    #[default]
    Generic,
    Contest,
}

impl Profile {
    pub fn epsilon_mm(self) -> f64 {
        match self {
            Self::Generic => 1e-9,
            Self::Contest => EPSILON_MM,
        }
    }
}
