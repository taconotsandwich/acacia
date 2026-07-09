use serde::{Deserialize, Serialize};

/// How much detail to collect.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DetailLevel {
    /// Phase totals only (< 0.1 ms overhead).
    Minimal,
    /// Phase totals + top-level system timing (< 0.3 ms overhead).
    #[default]
    Standard,
    /// Full per-system timing + custom span hierarchy + GPU resource events (< 0.5 ms overhead).
    Detailed,
}

/// Profiler configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilerConfig {
    pub enabled: bool,
    pub detail_level: DetailLevel,
    pub gpu_profiling: bool,
    pub ring_buffer_capacity: usize,
}

impl Default for ProfilerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            detail_level: DetailLevel::Standard,
            gpu_profiling: false,
            ring_buffer_capacity: 600,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiler_is_opt_in_by_default() {
        assert!(!ProfilerConfig::default().enabled);
    }
}
