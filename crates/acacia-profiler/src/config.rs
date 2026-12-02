use serde::{Deserialize, Serialize};

/// Profiling detail granularity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfilerDetailLevel {
    /// Phase totals only (< 0.1 ms overhead).
    Minimal,
    /// Phase totals + top-level system timing (< 0.3 ms overhead).
    #[default]
    Standard,
    /// Full per-system timing + custom span hierarchy + GPU resource events (< 0.5 ms overhead).
    Detailed,
}

/// Which runtime target profiler captures and configuration apply to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProfilerTarget {
    /// In-process editor viewport world.
    #[default]
    EditorViewport,
    /// Local play-mode child runtime.
    PlayMode,
    /// Remote runtime connected over diagnostics transport.
    Remote,
}

/// Profiler configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilerConfig {
    pub enabled: bool,
    pub detail_level: ProfilerDetailLevel,
    pub gpu_profiling: bool,
    pub ring_buffer_capacity: usize,
}

impl Default for ProfilerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            detail_level: ProfilerDetailLevel::Standard,
            gpu_profiling: true,
            ring_buffer_capacity: 300,
        }
    }
}

#[cfg(test)]
#[path = "tests/config/mod.rs"]
mod tests;
