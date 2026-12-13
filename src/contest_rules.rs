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

/// Side of a broad-phase grid cell. Affects validator speed only, never its verdict.
pub const GRID_CELL_MM: f64 = 100.0;
/// Each bounding box grows by half the gap on every side in the broad phase.
pub const BROAD_PHASE_HALF_INFLATE_MM: f64 = GAP_MM / 2.0;
/// Pieces covering more grid cells than this are compared with every other piece.
pub const MAX_CELLS_PER_PIECE: usize = 4096;

/// How a submission with violations is scored.
///
/// `StrictAllOrNothing` is the default and the only mode used for totals.
/// `DropInvalidSets` is diagnostic: parity with the organizers' checker is unverified.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoringMode {
    #[default]
    StrictAllOrNothing,
    DropInvalidSets,
}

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

    /// Smallest accepted pairwise distance.
    pub fn clearance_mm(self) -> f64 {
        GAP_MM - self.epsilon_mm()
    }

    /// Per-side bounding-box inflation used by the conservative broad phase.
    pub fn broad_phase_inflate_mm(self) -> f64 {
        BROAD_PHASE_HALF_INFLATE_MM + self.epsilon_mm()
    }
}
