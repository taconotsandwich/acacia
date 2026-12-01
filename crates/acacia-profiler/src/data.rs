use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Serialize a `Duration` as microseconds (f64) for JSON compatibility.
mod duration_us_serde {
    use std::time::Duration;

    use serde::{self, Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_f64(duration.as_secs_f64() * 1_000_000.0)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Duration, D::Error>
    where
        D: Deserializer<'de>,
    {
        let us = f64::deserialize(deserializer)?;
        Ok(Duration::from_secs_f64(us / 1_000_000.0))
    }
}

/// Breakdown of frame time across the 7 ECS phases.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PhaseTimings {
    #[serde(rename = "earlyUpdateUs", with = "duration_us_serde")]
    pub early_update: Duration,
    #[serde(rename = "fixedUpdateUs", with = "duration_us_serde")]
    pub fixed_update: Duration,
    #[serde(rename = "updateUs", with = "duration_us_serde")]
    pub update: Duration,
    #[serde(rename = "lateUpdateUs", with = "duration_us_serde")]
    pub late_update: Duration,
    #[serde(rename = "preRenderUs", with = "duration_us_serde")]
    pub pre_render: Duration,
    #[serde(rename = "renderUs", with = "duration_us_serde")]
    pub render: Duration,
    #[serde(rename = "postRenderUs", with = "duration_us_serde")]
    pub post_render: Duration,
    /// Number of fixed-update iterations that ran this frame.
    #[serde(default, rename = "fixedUpdateIterations")]
    pub fixed_update_iterations: u32,
}

impl PhaseTimings {
    /// Total time across all phases in microseconds.
    pub fn total_us(&self) -> f64 {
        self.total().as_secs_f64() * 1_000_000.0
    }

    /// Total time across all phases.
    pub fn total(&self) -> Duration {
        self.early_update
            + self.fixed_update
            + self.update
            + self.late_update
            + self.pre_render
            + self.render
            + self.post_render
    }

    /// Iterate over `(phase_name, duration_us)` pairs in execution order.
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, f64)> + use<> {
        [
            ("EarlyUpdate", self.early_update.as_secs_f64() * 1_000_000.0),
            ("FixedUpdate", self.fixed_update.as_secs_f64() * 1_000_000.0),
            ("Update", self.update.as_secs_f64() * 1_000_000.0),
            ("LateUpdate", self.late_update.as_secs_f64() * 1_000_000.0),
            ("PreRender", self.pre_render.as_secs_f64() * 1_000_000.0),
            ("Render", self.render.as_secs_f64() * 1_000_000.0),
            ("PostRender", self.post_render.as_secs_f64() * 1_000_000.0),
        ]
        .into_iter()
    }
}

/// Timing for a single ECS system within a frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemTiming {
    pub name: String,
    pub phase: String,
    /// Frame-relative start offset in microseconds.
    #[serde(default)]
    pub start_us: f64,
    pub duration_us: f64,
    /// Index of the thread this system ran on.
    #[serde(default)]
    pub thread_index: usize,
    /// Whether this system ran exclusively with mutable world access.
    #[serde(default)]
    pub exclusive: bool,
}

/// A custom profiling span (from `ScopeGuard` or `begin()`/`end()`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpanRecord {
    pub name: String,
    pub start_us: f64,
    pub duration_us: f64,
    pub depth: u32,
    pub thread_id: u64,
}

/// Aggregated signed delta counter emitted within a frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CounterRecord {
    pub name: String,
    pub value: i64,
}

/// Last-write-wins finite floating-point gauge sample within a frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GaugeRecord {
    pub name: String,
    pub value: f64,
}

/// GPU render pass timing from timestamp queries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuPassTiming {
    pub name: String,
    pub duration_us: f64,
}

/// Complete profiling data for a single frame.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilerFrame {
    pub frame_number: u64,
    pub total_us: f64,
    #[serde(default)]
    pub dropped_spans: u32,
    pub phases: PhaseTimings,
    pub systems: Vec<SystemTiming>,
    pub spans: Vec<SpanRecord>,
    #[serde(default)]
    pub counters: Vec<CounterRecord>,
    #[serde(default)]
    pub gauges: Vec<GaugeRecord>,
    pub gpu_passes: Vec<GpuPassTiming>,
}

#[cfg(test)]
#[path = "tests/data/mod.rs"]
mod tests;
