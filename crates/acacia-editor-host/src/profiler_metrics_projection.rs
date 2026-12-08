//! Counter and gauge row projections plus bridge extractors for the Profiler UI.
//!
//! Kept in a sibling module to `profiler_projection.rs` so Lane 1 owns
//! `profiler_projection.rs` cleanly without merge conflicts.

use acacia_profiler::{CounterRecord, GaugeRecord, ProfilerFrame};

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

pub fn format_counter_value(value: i64) -> String {
    value.to_string()
}

pub fn format_gauge_value(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e9 {
        format!("{value:.0}")
    } else {
        format!("{value:.2}")
    }
}

pub fn counter_rows(counters: &[CounterRecord]) -> Vec<CounterRow> {
    counters
        .iter()
        .map(|counter| CounterRow {
            name: counter.name.clone(),
            value_text: format_counter_value(counter.value),
        })
        .collect()
}

pub fn gauge_rows(gauges: &[GaugeRecord]) -> Vec<GaugeRow> {
    gauges
        .iter()
        .map(|gauge| GaugeRow {
            name: gauge.name.clone(),
            value: gauge.value,
            value_text: format_gauge_value(gauge.value),
        })
        .collect()
}

/// Extract counter and gauge UI rows from a selected [`ProfilerFrame`].
pub fn extract_counters_and_gauges(detail: Option<&ProfilerFrame>) -> (Vec<CounterRow>, Vec<GaugeRow>) {
    let Some(frame) = detail else {
        return (Vec::new(), Vec::new());
    };
    (counter_rows(&frame.counters), gauge_rows(&frame.gauges))
}

#[cfg(test)]
#[path = "tests/profiler_metrics_projection.rs"]
mod tests;
