use std::cmp::Ordering;
use std::error::Error;
use std::fmt;

use serde::Serialize;

use crate::contest_rules::WA_TIE_MM2;
use crate::model::Instance;
use crate::validate::ValidatedLayout;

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
