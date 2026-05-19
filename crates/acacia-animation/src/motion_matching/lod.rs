use serde::{Deserialize, Serialize};

/// Configuration for motion matching LOD behavior.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionMatchLodConfig {
    /// Query rate at LOD 0 (every N frames, 1 = every frame).
    pub lod0_query_rate: u8,
    /// Query rate at LOD 1.
    pub lod1_query_rate: u8,
    /// At LOD 2+, fall back to simple blend space (no motion matching).
    pub lod2_fallback: bool,
}

impl acacia_core::Resource for MotionMatchLodConfig {}

impl Default for MotionMatchLodConfig {
    fn default() -> Self {
        Self {
            lod0_query_rate: 1,
            lod1_query_rate: 4,
            lod2_fallback: true,
        }
    }
}

/// Determine the effective query rate for a given LOD level.
///
/// Returns `None` when motion matching should be skipped entirely (LOD 2+ with fallback enabled).
pub fn effective_query_rate(config: &MotionMatchLodConfig, lod_level: u8) -> Option<u8> {
    match lod_level {
        0 => Some(config.lod0_query_rate),
        1 => Some(config.lod1_query_rate),
        _ => {
            if config.lod2_fallback {
                None
            } else {
                Some(config.lod1_query_rate.saturating_mul(2))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lod_query_rates() {
        let config = MotionMatchLodConfig::default();
        assert_eq!(effective_query_rate(&config, 0), Some(1));
        assert_eq!(effective_query_rate(&config, 1), Some(4));
    }

    #[test]
    fn test_lod2_fallback() {
        let config = MotionMatchLodConfig::default();
        // With fallback enabled (default), LOD 2+ returns None.
        assert_eq!(effective_query_rate(&config, 2), None);
        assert_eq!(effective_query_rate(&config, 5), None);

        // With fallback disabled, LOD 2+ doubles the LOD 1 rate.
        let no_fallback = MotionMatchLodConfig {
            lod2_fallback: false,
            ..Default::default()
        };
        assert_eq!(effective_query_rate(&no_fallback, 2), Some(8));
        assert_eq!(effective_query_rate(&no_fallback, 3), Some(8));
    }
}
