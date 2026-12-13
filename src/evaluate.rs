use std::error::Error;
use std::fmt;

use serde::Serialize;

use crate::validate::ValidatedLayout;

#[derive(Debug, Serialize)]
pub struct Metrics {
    pub complete_sets: usize,
    pub waste_area_mm2: f64,
    pub utilization_pct: f64,
    pub used_length_mm: f64,
}

#[derive(Debug)]
pub struct EvaluationError;

impl fmt::Display for EvaluationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("layout metrics are outside the supported numeric range")
    }
}

impl Error for EvaluationError {}

pub fn evaluate(layout: &ValidatedLayout<'_>) -> Result<Metrics, EvaluationError> {
    let instance = layout.instance();
    let sheet_area = instance.length_mm() * instance.width_mm();
    let complete_sets = layout.complete_sets();
    let occupied_area = complete_sets as f64 * instance.set_area_mm2();
    let utilization_pct = occupied_area / sheet_area * 100.0;
    if !occupied_area.is_finite() || !utilization_pct.is_finite() {
        return Err(EvaluationError);
    }
    Ok(Metrics {
        complete_sets,
        waste_area_mm2: sheet_area - occupied_area,
        utilization_pct,
        used_length_mm: layout.used_length_mm(),
    })
}
