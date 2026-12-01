use serde::{Deserialize, Serialize};

use crate::config::ProfilerTarget;
use crate::data::ProfilerFrame;

/// Lightweight summary of a single captured frame for timeline scrubbers and
/// frame bars.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilerFrameSummary {
    pub frame_number: u64,
    pub total_us: f64,
}

/// Inclusive frame number range used to filter Chrome trace exports and views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilerFrameRange {
    pub start_frame: u64,
    pub end_frame: u64,
}

/// Self-contained snapshot pushed to the editor UI (and over IPC).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilerSnapshot {
    #[serde(default)]
    pub target: ProfilerTarget,
    pub summaries: Vec<ProfilerFrameSummary>,
    pub selected_frame: Option<ProfilerFrame>,
}

#[cfg(test)]
#[path = "tests/snapshot/mod.rs"]
mod tests;
