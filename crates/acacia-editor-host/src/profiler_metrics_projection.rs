//! Counter and gauge row projections plus bridge extractors for the Profiler UI.
//!
//! Kept in a sibling module to `profiler_projection.rs` so Lane 1 owns
//! `profiler_projection.rs` cleanly without merge conflicts.

use acacia_profiler::FrameDetail;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CounterRow {
    pub name: String,
    pub value_text: String,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GaugeRow {
    pub name: String,
    pub value: f64,
    pub value_text: String,
}

pub fn format_counter_value(value: u64) -> String {
    value.to_string()
}

pub fn format_gauge_value(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e9 {
        format!("{value:.0}")
    } else {
        format!("{value:.2}")
    }
}

pub fn counter_rows(counters: &[(String, u64)]) -> Vec<CounterRow> {
    counters
        .iter()
        .map(|(name, value)| CounterRow {
            name: name.clone(),
            value_text: format_counter_value(*value),
        })
        .collect()
}

pub fn gauge_rows(gauges: &[(String, f64)]) -> Vec<GaugeRow> {
    gauges
        .iter()
        .map(|(name, value)| GaugeRow {
            name: name.clone(),
            value: *value,
            value_text: format_gauge_value(*value),
        })
        .collect()
}

/// Extract counter and gauge UI rows from a selected [`FrameDetail`].
// WAVE-MERGE(lane-1): swap to `detail.counters` and `detail.gauges` once Lane 1 adds them to `FrameDetail`.
pub fn extract_counters_and_gauges(_detail: Option<&FrameDetail>) -> (Vec<CounterRow>, Vec<GaugeRow>) {
    (Vec::new(), Vec::new())
}
