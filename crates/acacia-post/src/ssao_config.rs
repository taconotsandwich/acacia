//! Configuration resource for the SSAO effect.

use acacia_core::Resource;

/// Configuration for the SSAO effect.
#[derive(Debug, Clone)]
pub struct SsaoConfig {
    /// World-space radius for occlusion sampling.
    pub radius: f32,
    /// Bias to prevent self-occlusion.
    pub bias: f32,
    /// Number of samples per pixel.
    pub sample_count: u32,
    /// Whether SSAO is enabled.
    pub enabled: bool,
    /// Blend weight applied to reprojected history during temporal
    /// accumulation: `out = mix(current_ao, history_ao, history_weight)`.
    /// Clamped to `[0, 1)` (1.0 would freeze on stale history). Only used when
    /// a valid prior-frame history exists; the first frame and single-frame
    /// runs are unaffected.
    pub history_weight: f32,
}

impl Resource for SsaoConfig {}

impl Default for SsaoConfig {
    fn default() -> Self {
        Self {
            radius: 0.5,
            bias: 0.025,
            sample_count: 32,
            enabled: true,
            history_weight: 0.9,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_values() {
        let config = SsaoConfig::default();
        assert!((config.radius - 0.5).abs() < f32::EPSILON);
        assert!((config.bias - 0.025).abs() < f32::EPSILON);
        assert_eq!(config.sample_count, 32);
        assert!(config.enabled);
        assert!((config.history_weight - 0.9).abs() < f32::EPSILON);
    }
}
