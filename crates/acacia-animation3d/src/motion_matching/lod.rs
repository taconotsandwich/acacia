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
#[path = "../tests/motion_matching/lod/mod.rs"]
mod tests;
