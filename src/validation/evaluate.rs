use std::cmp::Ordering;
use std::error::Error;
use std::fmt;

use serde::Serialize;

use super::validate::{ValidatedLayout, ValidationReport};
use crate::contest::rules::{ScoringMode, WA_TIE_MM2};
use crate::layout::model::Instance;

#[derive(Clone, Debug, Serialize)]
pub struct Metrics {
    pub complete_sets: usize,
    pub set_area_mm2: f64,
    pub waste_area_mm2: f64,
    pub utilization_ratio: f64,
    pub utilization_pct: f64,
    pub used_length_mm: f64,
    pub end_remnant_area_mm2: f64,
}

#[derive(Debug)]
pub struct EvaluationError;

impl fmt::Display for EvaluationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .write_str("layout area is non-finite or exceeds the sheet area beyond rounding error")
    }
}

impl Error for EvaluationError {}

pub fn evaluate(layout: &ValidatedLayout<'_>) -> Result<Metrics, EvaluationError> {
    let instance = layout.instance();
    let sheet_area = instance.length_mm() * instance.width_mm();
    let complete_sets = layout.complete_sets();
    let occupied_area = complete_sets as f64 * instance.set_area_mm2();
    if !occupied_area.is_finite() || occupied_area - sheet_area > 16.0 * f64::EPSILON * sheet_area {
        return Err(EvaluationError);
    }
    let occupied_area = occupied_area.min(sheet_area);
    let utilization_ratio = occupied_area / sheet_area;
    Ok(Metrics {
        complete_sets,
        set_area_mm2: instance.set_area_mm2(),
        waste_area_mm2: sheet_area - occupied_area,
        utilization_ratio,
        utilization_pct: utilization_ratio * 100.0,
        used_length_mm: layout.used_length_mm(),
        end_remnant_area_mm2: (instance.length_mm() - layout.used_length_mm())
            * instance.width_mm(),
    })
}

pub const SCORE_POLICY: &str = "conservative_whole_test";

#[derive(Debug, Serialize)]
pub struct PenaltyScore {
    pub policy: &'static str,
    pub complete_sets: usize,
    pub waste_area_mm2: f64,
}

pub fn penalty_score(instance: &Instance) -> PenaltyScore {
    PenaltyScore {
        policy: SCORE_POLICY,
        complete_sets: 0,
        waste_area_mm2: instance.length_mm() * instance.width_mm(),
    }
}

#[derive(Debug, Serialize)]
pub struct ScoreOutcome {
    pub mode: ScoringMode,
    pub complete_sets: usize,
    pub waste_area_mm2: f64,
    pub implicated_sets: usize,
    /// Always false: parity with the organizers' checker has not been verified.
    pub parity_verified: bool,
}

/// Scores a validation report under the chosen mode.
///
/// `StrictAllOrNothing`: any violation scores as an invalid test (WA = L x W).
/// `DropInvalidSets`: only sets without a detected violation count (diagnostic).
pub fn score_report(
    instance: &Instance,
    report: &ValidationReport<'_>,
    mode: ScoringMode,
) -> Result<ScoreOutcome, EvaluationError> {
    let implicated_sets = report.diagnostics.implicated_sets.len();
    let sheet_area = instance.length_mm() * instance.width_mm();
    let (complete_sets, waste_area_mm2) = match (&report.result, mode) {
        (Ok(layout), _) => {
            let metrics = evaluate(layout)?;
            (metrics.complete_sets, metrics.waste_area_mm2)
        }
        (Err(_), ScoringMode::StrictAllOrNothing) => (0, sheet_area),
        (Err(_), ScoringMode::DropInvalidSets) => {
            let sets = report.diagnostics.valid_sets.len();
            let occupied = sets as f64 * instance.set_area_mm2();
            if !occupied.is_finite() || occupied - sheet_area > 16.0 * f64::EPSILON * sheet_area {
                return Err(EvaluationError);
            }
            (sets, sheet_area - occupied.min(sheet_area))
        }
    };
    Ok(ScoreOutcome {
        mode,
        complete_sets,
        waste_area_mm2,
        implicated_sets,
        parity_verified: false,
    })
}

#[derive(Debug, Default)]
pub(crate) struct WasteTotal {
    sum: f64,
    correction: f64,
}

impl WasteTotal {
    pub(crate) fn add(&mut self, waste_area_mm2: f64) {
        let term = waste_area_mm2 - self.correction;
        let sum = self.sum + term;
        self.correction = (sum - self.sum) - term;
        self.sum = sum;
    }

    pub(crate) fn total(&self) -> f64 {
        self.sum
    }
}

/// Compare finite totals by WA alone. The strict threshold is applied after aggregation.
pub fn compare_waste_totals(left: f64, right: f64) -> Ordering {
    if (left - right).abs() < WA_TIE_MM2 {
        Ordering::Equal
    } else {
        left.total_cmp(&right)
    }
}
