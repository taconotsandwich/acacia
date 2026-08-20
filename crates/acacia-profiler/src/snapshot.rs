use serde::{Deserialize, Serialize};

use crate::data::{GpuPassTiming, PhaseTimings, SpanRecord, SystemTiming};

#[cfg(test)]
fn dur_us(us: f64) -> std::time::Duration {
    std::time::Duration::from_secs_f64(us / 1_000_000.0)
}

/// Summary of a single frame (for timeline bar chart).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameSummary {
    pub frame_number: u64,
    pub total_us: f64,
}

/// Detailed data for a selected frame.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameDetail {
    pub frame_number: u64,
    pub total_us: f64,
    pub phases: PhaseTimings,
    pub systems: Vec<SystemTiming>,
    /// Custom profiling spans recorded this frame (from `scope!()` / `begin`/`end`).
    pub spans: Vec<SpanRecord>,
    pub gpu_passes: Vec<GpuPassTiming>,
}

/// Response payload for profiler snapshot requests.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilerSnapshot {
    pub summaries: Vec<FrameSummary>,
    pub selected_detail: Option<FrameDetail>,
}

#[cfg(test)]
#[path = "tests/snapshot/mod.rs"]
mod tests;
